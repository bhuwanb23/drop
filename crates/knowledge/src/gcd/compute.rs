//! GCD tier computation and session delivery (sub-phase 1.8): DB
//! fetch, body/file materialization, access-log suppression and
//! differential upgrades for [`super::GcdLayer`]. Child module so
//! the impl blocks can touch the layer's private fields.

use super::*;
use crate::gcd_truncate::{
    approx_tokens, context_start, is_bodyless_go_interface, truncate_body, truncate_signature,
};

impl GcdLayer {
    /// File lines via ReadCache when attached, else straight disk.
    pub(super) fn file_lines(
        &self,
        conn: &rusqlite::Connection,
        rel: &str,
    ) -> Result<Vec<String>, GcdError> {
        match &self.cache {
            Some(cache) => Ok(cache.lines(conn, rel)?),
            None => Ok(crate::read_tools::read_source_lines(&self.root, rel)?),
        }
    }

    /// (content, sha256 hex) of a file as it exists now.
    pub(super) fn file_text(
        &self,
        conn: &rusqlite::Connection,
        rel: &str,
    ) -> Result<(String, String), GcdError> {
        if let Some(cache) = &self.cache {
            let text = cache.read_text(conn, rel)?;
            return Ok(((*text.content).clone(), text.hash));
        }
        let bytes = std::fs::read(self.root.join(rel))?;
        let hash = crate::detector::file_hash(&bytes);
        Ok((String::from_utf8_lossy(&bytes).into_owned(), hash))
    }

    pub(super) fn sig_fields(
        &self,
        conn: &rusqlite::Connection,
        e: &EntityFull,
    ) -> Result<SigFields, GcdError> {
        let file_hash = self.file_text(conn, &e.file_path).ok().map(|(_, h)| h);
        let indexed_hash: Option<String> = conn
            .query_row(
                "SELECT file_hash FROM file_index_cache WHERE file_path = ?1",
                [&e.file_path],
                |r| r.get(0),
            )
            .ok();
        let is_stale = match (&indexed_hash, &file_hash) {
            (Some(a), Some(b)) => a != b,
            _ => false,
        };
        Ok(SigFields {
            name: e.name.clone(),
            qualified_name: e.qualified_name.clone(),
            entity_type: e.entity_type.clone(),
            file_path: e.file_path.clone(),
            line_start: e.line_start,
            line_end: e.line_end,
            language: e.language.clone(),
            signature: truncate_signature(&e.signature, self.budgets.signature),
            is_test: e.is_test,
            is_public: e.is_public,
            community_id: e.community_id,
            community_name: e.community_name.clone(),
            file_hash,
            content_hash: e.body_hash.clone(),
            indexed_at: e.indexed_at,
            is_stale,
        })
    }

    pub(super) fn compute_signature(
        &self,
        conn: &rusqlite::Connection,
        e: &EntityFull,
    ) -> Result<SignatureEntity, GcdError> {
        Ok(SignatureEntity {
            tier: 1,
            entity_id: e.entity_id.clone(),
            fields: self.sig_fields(conn, e)?,
        })
    }

    pub(super) fn compute_body(
        &self,
        conn: &rusqlite::Connection,
        e: &EntityFull,
    ) -> Result<BodyEntity, GcdError> {
        let fields = self.sig_fields(conn, e)?;
        if is_bodyless_go_interface(&e.entity_type, &e.language) {
            return Ok(BodyEntity {
                tier: 2,
                entity_id: e.entity_id.clone(),
                fields: Some(fields),
                body: None,
                doc_comment: e.doc_comment.clone(),
                body_note: Some("Interface definitions have no body in Go".to_string()),
                content_hash: e.body_hash.clone(),
                body_stale: false,
                body_hash_mismatch: false,
            });
        }
        let lines = self.file_lines(conn, &e.file_path)?;
        if lines.is_empty() {
            return Ok(BodyEntity {
                tier: 2,
                entity_id: e.entity_id.clone(),
                fields: Some(fields),
                body: None,
                doc_comment: e.doc_comment.clone(),
                body_note: Some("Source file is empty or unreadable".to_string()),
                content_hash: e.body_hash.clone(),
                body_stale: false,
                body_hash_mismatch: false,
            });
        }
        let start = context_start(&lines, e.line_start, &e.language);
        let clamp = |line: i64| -> usize { line.clamp(1, lines.len() as i64) as usize };
        let slice: Vec<String> = lines[(clamp(start) - 1)..clamp(e.line_end)].to_vec();
        // Hash validation over the entity's own lines (extractor
        // normalization: LF-normalize, trim, sha256 hex).
        let own: Vec<String> = lines[(clamp(e.line_start) - 1)..clamp(e.line_end)].to_vec();
        let computed = crate::extract::body_hash(&own.join("\n"));
        let mismatch = e
            .body_hash
            .as_deref()
            .is_some_and(|stored| stored != computed);
        let body = truncate_body(&slice, start, self.budgets.body, &e.language);
        let content_hash = Some(crate::extract::body_hash(&body));
        Ok(BodyEntity {
            tier: 2,
            entity_id: e.entity_id.clone(),
            body_stale: mismatch,
            body_hash_mismatch: mismatch,
            content_hash,
            body: Some(body),
            doc_comment: e.doc_comment.clone(),
            body_note: None,
            fields: Some(fields),
        })
    }

    pub(super) fn file_entities(
        &self,
        conn: &rusqlite::Connection,
        rel: &str,
    ) -> Result<Vec<FileEntitySig>, GcdError> {
        let mut stmt = conn.prepare(
            "SELECT name, line_start, entity_type, signature FROM code_entities \
             WHERE file_path = ?1 ORDER BY line_start, entity_id",
        )?;
        let rows = stmt.query_map([rel], |r| {
            Ok(FileEntitySig {
                tier: 1,
                name: r.get(0)?,
                line_start: r.get(1)?,
                entity_type: r.get(2)?,
                signature: truncate_signature(&r.get::<_, String>(3)?, self.budgets.signature),
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub(super) fn compute_file(
        &self,
        conn: &rusqlite::Connection,
        path: &str,
        full: bool,
        lines: Option<(u32, u32)>,
    ) -> Result<FileContent, GcdError> {
        let rel = path.replace('\\', "/");
        let rel = rel.trim_start_matches("./").to_string();
        let (content, hash) = self.file_text(conn, &rel).map_err(|e| match e {
            GcdError::Io(inner) if inner.kind() == std::io::ErrorKind::NotFound => {
                GcdError::NotFound(format!("file {rel}"))
            }
            other => other,
        })?;
        let all_lines: Vec<String> = content.lines().map(str::to_string).collect();
        let total_lines = all_lines.len();
        let entities = self.file_entities(conn, &rel)?;
        let language = crate::read_tools::language_for_path(&rel);
        let (content_type, body, size_note) = if let Some((s, e)) = lines {
            let text = crate::read_tools::extract_lines(&all_lines, i64::from(s), i64::from(e));
            (format!("lines:{s}-{e}"), text, None)
        } else if !full && approx_tokens(&content) > self.budgets.file {
            let mut summary = all_lines
                .iter()
                .take(50)
                .cloned()
                .collect::<Vec<_>>()
                .join("\n");
            if !entities.is_empty() {
                let sigs: Vec<String> = entities.iter().map(|en| en.signature.clone()).collect();
                let joined = sigs.join("\n");
                summary.push_str(&format!("\n\n// Entity signatures in this file:\n{joined}"));
            }
            summary.push_str(&format!(
                "\n// File has {total_lines} lines and {} entities. \
                 Use line ranges to read specific sections.",
                entities.len()
            ));
            (
                "summary".to_string(),
                summary,
                Some("Structured summary: file exceeds the GCD file token budget.".to_string()),
            )
        } else {
            ("full".to_string(), content.clone(), None)
        };
        Ok(FileContent {
            tier: 3,
            path: rel,
            language,
            total_lines,
            hash,
            content_type,
            content: body,
            entities,
            size_note,
        })
    }
}

impl GcdLayer {
    /// Highest tier delivered for an entity this session, if tracked.
    pub fn tracked_tier(&self, entity_id: &str) -> Option<u8> {
        self.access
            .lock()
            .ok()
            .and_then(|m| m.get(entity_id).map(|r| r.tier))
    }

    /// Last access timestamp (unix seconds) for an entity, if tracked
    /// (Phase-7 LRU consumers).
    pub fn last_accessed(&self, entity_id: &str) -> Option<i64> {
        self.access
            .lock()
            .ok()
            .and_then(|m| m.get(entity_id).map(|r| r.at))
    }

    fn lookup(&self, entity_id: &str) -> Option<CachedTier> {
        self.access
            .lock()
            .ok()
            .and_then(|m| m.get(entity_id).map(|r| r.cached.clone()))
    }

    /// Tier 1 delivery with same-tier suppression: a repeat Tier-1
    /// request returns the cached payload (`cache_hit`); if Tier 2 is
    /// already cached it is served instead (no downgrade).
    pub fn tier1(
        &self,
        conn: &rusqlite::Connection,
        entity_id: &str,
    ) -> Result<Delivery, GcdError> {
        match self.lookup(entity_id) {
            Some(CachedTier::Sig(s)) => {
                return Ok(Delivery {
                    payload: GcdResult::Signature(s),
                    cache_hit: true,
                });
            }
            Some(CachedTier::Body(b)) => {
                return Ok(Delivery {
                    payload: GcdResult::Body(b),
                    cache_hit: true,
                });
            }
            None => {}
        }
        let entity = self.fetch_entity(conn, entity_id)?;
        let sig = self.compute_signature(conn, &entity)?;
        self.record(entity_id, 1, CachedTier::Sig(sig.clone()));
        Ok(Delivery {
            payload: GcdResult::Signature(sig),
            cache_hit: false,
        })
    }

    /// Tier 2 delivery: repeat Tier-2 requests are suppressed
    /// (`cache_hit`); a Tier-1→Tier-2 upgrade delivers a
    /// differential payload (signature fields omitted) while the
    /// cache stores the full body entity.
    pub fn tier2(
        &self,
        conn: &rusqlite::Connection,
        entity_id: &str,
    ) -> Result<Delivery, GcdError> {
        let mut differential = false;
        match self.lookup(entity_id) {
            Some(CachedTier::Body(b)) => {
                return Ok(Delivery {
                    payload: GcdResult::Body(b),
                    cache_hit: true,
                });
            }
            Some(CachedTier::Sig(_)) => differential = true,
            None => {}
        }
        let entity = self.fetch_entity(conn, entity_id)?;
        let full = self.compute_body(conn, &entity)?;
        self.record(entity_id, 2, CachedTier::Body(full.clone()));
        let delivered = if differential {
            BodyEntity {
                fields: None,
                ..full
            }
        } else {
            full
        };
        Ok(Delivery {
            payload: GcdResult::Body(delivered),
            cache_hit: false,
        })
    }

    /// Explicit-tier entry point mirroring the guide interface.
    pub fn get(
        &self,
        conn: &rusqlite::Connection,
        tier: GcdTier,
        entity_id: Option<&str>,
        file_path: Option<&str>,
    ) -> Result<Delivery, GcdError> {
        match tier {
            GcdTier::Signature => {
                let id = entity_id
                    .ok_or_else(|| GcdError::NotFound("entity_id required for Tier 1".into()))?;
                self.tier1(conn, id)
            }
            GcdTier::Body => {
                let id = entity_id
                    .ok_or_else(|| GcdError::NotFound("entity_id required for Tier 2".into()))?;
                self.tier2(conn, id)
            }
            GcdTier::File => {
                let path = file_path
                    .ok_or_else(|| GcdError::NotFound("file_path required for Tier 3".into()))?;
                self.tier3(conn, path, false, None)
            }
        }
    }
}

/// Aggregate-budget outcome metadata (guide negotiation fields).
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct SlotNote {
    pub truncated: bool,
    pub results_returned: usize,
    pub results_requested: usize,
    pub reason: Option<String>,
}

/// Keep the highest-ranked prefix of `items` fitting `slot_tokens`
/// (per-item cost via `token_of`); the top item is always kept.
/// Dropped tail is reported in the returned [`SlotNote`].
pub fn fit_slot<T>(
    items: Vec<T>,
    token_of: impl Fn(&T) -> u32,
    slot_tokens: u32,
) -> (Vec<T>, SlotNote) {
    let requested = items.len();
    let mut kept: Vec<T> = Vec::new();
    let mut used = 0u32;
    let mut dropped = 0usize;
    for (idx, item) in items.into_iter().enumerate() {
        let cost = token_of(&item);
        if idx > 0 && used + cost > slot_tokens {
            dropped = requested - idx;
            break;
        }
        used += cost;
        kept.push(item);
    }
    let note = SlotNote {
        truncated: dropped > 0,
        results_returned: kept.len(),
        results_requested: requested,
        reason: (dropped > 0).then(|| "aggregate_token_budget".to_string()),
    };
    (kept, note)
}
