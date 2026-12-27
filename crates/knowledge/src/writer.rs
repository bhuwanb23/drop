//! Batch database writer (sub-phase 1.2).
//!
//! The collector thread owns the single `Connection` and flushes batches:
//! up to [`ENTITY_BATCH`] entities per transaction. Each file is replaced
//! atomically inside the batch transaction — old rows deleted, new rows
//! inserted, `file_index_cache` updated — so a rolled-back batch leaves the
//! previous index state for those files fully intact. FTS5 sync triggers
//! maintain the search index automatically.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use agent_core::types::Language;
use rusqlite::{params, Connection};

use crate::detector::CachedIndex;
use crate::extract::{EdgeSource, ExtractionOutcome};

pub const ENTITY_BATCH: usize = 500;
pub const EDGE_BATCH: usize = 1000;

/// One file's extraction awaiting write.
#[derive(Debug, Clone)]
pub struct FileWrite {
    pub rel_path: PathBuf,
    pub language: Language,
    pub file_hash: String,
    pub git_commit: String,
    pub indexed_at: i64,
    pub outcome: ExtractionOutcome,
}

pub struct BatchWriter {
    conn: Connection,
}

fn rel_string(rel: &std::path::Path) -> String {
    rel.to_string_lossy().replace('\\', "/")
}

impl BatchWriter {
    pub fn new(conn: Connection) -> Self {
        Self { conn }
    }

    /// Hand the underlying connection back (ownership transfer for
    /// `coordinator::maybe_reindex`).
    pub fn into_connection(self) -> Connection {
        self.conn
    }

    /// Mutable access for the coordinator's post-write resolution step
    /// (sub-phase 1.3: stub resolution runs on the same connection).
    pub fn connection_mut(&mut self) -> &mut Connection {
        &mut self.conn
    }

    /// Cached index entry for one file (relative path, forward slashes).
    pub fn load_cache(&self, rel: &str) -> Result<Option<CachedIndex>, rusqlite::Error> {
        let mut stmt = self
            .conn
            .prepare("SELECT file_hash, git_commit FROM file_index_cache WHERE file_path = ?1")?;
        let mut rows = stmt.query(params![rel])?;
        match rows.next()? {
            Some(row) => Ok(Some(CachedIndex {
                file_hash: row.get(0)?,
                git_commit: row.get(1)?,
            })),
            None => Ok(None),
        }
    }

    /// All cached entries keyed by relative path (one query per run).
    pub fn load_all_cache(&self) -> Result<HashMap<String, CachedIndex>, rusqlite::Error> {
        let mut stmt = self
            .conn
            .prepare("SELECT file_path, file_hash, git_commit FROM file_index_cache")?;
        let mut rows = stmt.query([])?;
        let mut out = HashMap::new();
        while let Some(row) = rows.next()? {
            let path: String = row.get(0)?;
            out.insert(
                path,
                CachedIndex {
                    file_hash: row.get(1)?,
                    git_commit: row.get(2)?,
                },
            );
        }
        Ok(out)
    }

    /// Full-mode wipe of all index data in a single transaction.
    pub fn clear_all(&mut self) -> Result<(), rusqlite::Error> {
        let tx = self.conn.transaction()?;
        tx.execute_batch(
            "DELETE FROM entity_edges;
             DELETE FROM unresolved_edges;
             DELETE FROM entity_embeddings;
             DELETE FROM code_entities;
             DELETE FROM file_index_cache;",
        )?;
        tx.commit()
    }

    /// Flush one batch atomically. Returns per-file (entities, unresolved
    /// edges) written, aligned with `files`.
    pub fn flush(&mut self, files: &[FileWrite]) -> Result<Vec<(u32, u32)>, rusqlite::Error> {
        let tx = self.conn.transaction()?;
        let mut counts = Vec::with_capacity(files.len());
        for file in files {
            counts.push(replace_file(&tx, file)?);
        }
        tx.commit()?;
        Ok(counts)
    }
}

fn replace_file(
    tx: &rusqlite::Transaction<'_>,
    file: &FileWrite,
) -> Result<(u32, u32), rusqlite::Error> {
    let rel = rel_string(&file.rel_path);
    // Stale cleanup (children before parents for FK order). Outgoing
    // edges of this file's entities are deleted (re-resolved from the
    // fresh stubs); incoming edges from other files keep their row with
    // a NULL target (schema v5 qnames retained) so the resolver's
    // retarget sweep can repoint them at the replacement entities.
    tx.execute(
        "DELETE FROM entity_edges WHERE from_entity_id IN \
             (SELECT entity_id FROM code_entities WHERE file_path = ?1)",
        params![rel],
    )?;
    tx.execute(
        "UPDATE entity_edges SET to_entity_id = NULL WHERE to_entity_id IN \
             (SELECT entity_id FROM code_entities WHERE file_path = ?1)",
        params![rel],
    )?;
    tx.execute(
        "DELETE FROM entity_embeddings WHERE entity_id IN \
             (SELECT entity_id FROM code_entities WHERE file_path = ?1)",
        params![rel],
    )?;
    tx.execute(
        "DELETE FROM unresolved_edges WHERE file_path = ?1",
        params![rel],
    )?;
    tx.execute(
        "DELETE FROM code_entities WHERE file_path = ?1",
        params![rel],
    )?;

    // Within-file dedup on (name, line_start).
    let mut seen: HashSet<(String, u32)> = HashSet::new();
    let mut inserted_ids: HashSet<String> = HashSet::new();
    let mut entities_written = 0u32;
    for entity in &file.outcome.entities {
        if !seen.insert((entity.name.clone(), entity.line_start)) {
            continue;
        }
        // qualified_name is UNIQUE per (name, git_commit) in the schema:
        // cross-file duplicates (another crate's `main`, a second
        // `tests::helper`) keep the first row written and skip the rest.
        let inserted = tx.execute(
            "INSERT INTO code_entities (
                entity_id, name, qualified_name, entity_type, file_path, line_start,
                line_end, language, signature, body_hash, community_id, is_test,
                is_derived, is_public, doc_comment, indexed_at, git_commit)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)
             ON CONFLICT(qualified_name, git_commit) DO NOTHING",
            params![
                entity.entity_id.to_string(),
                entity.name,
                entity.qualified_name,
                entity.entity_type.to_string(),
                rel,
                i64::from(entity.line_start),
                i64::from(entity.line_end),
                entity.language.to_string(),
                entity.signature,
                entity.body_hash,
                entity.community_id.map(i64::from),
                i64::from(entity.is_test),
                i64::from(entity.is_derived),
                i64::from(entity.is_public),
                entity.doc_comment,
                entity.indexed_at.timestamp(),
                file.git_commit,
            ],
        )?;
        if inserted == 0 {
            log::debug!(
                "indexer: skipping duplicate qualified_name {} in {}",
                entity.qualified_name,
                rel
            );
        } else {
            inserted_ids.insert(entity.entity_id.to_string());
            entities_written += 1;
        }
    }

    let mut edges_written = 0u32;
    for edge in &file.outcome.edges {
        let (from_entity, source_module) = match &edge.source {
            EdgeSource::Entity(id) if inserted_ids.contains(&id.to_string()) => {
                (Some(id.to_string()), None)
            }
            // Source entity was skipped as a cross-file duplicate: keep the
            // edge resolvable by qualified name instead of violating the FK.
            EdgeSource::Entity(id) => {
                let qualified = file
                    .outcome
                    .entities
                    .iter()
                    .find(|e| &e.entity_id == id)
                    .map_or_else(|| "unknown".to_string(), |e| e.qualified_name.clone());
                (None, Some(qualified))
            }
            EdgeSource::FileModule(m) => (None, Some(m.clone())),
        };
        tx.execute(
            "INSERT INTO unresolved_edges (
                edge_id, from_entity_id, source_module, target_name, edge_type, weight, git_commit, file_path)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                uuid::Uuid::new_v4().to_string(),
                from_entity,
                source_module,
                edge.target_name,
                edge.edge_type.to_string(),
                f64::from(edge.weight),
                file.git_commit,
                rel,
            ],
        )?;
        edges_written += 1;
    }

    tx.execute(
        "INSERT INTO file_index_cache (file_path, file_hash, git_commit, entity_count, edge_count, language, indexed_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT(file_path) DO UPDATE SET
            file_hash = excluded.file_hash,
            git_commit = excluded.git_commit,
            entity_count = excluded.entity_count,
            edge_count = excluded.edge_count,
            language = excluded.language,
            indexed_at = excluded.indexed_at",
        params![
            rel,
            file.file_hash,
            file.git_commit,
            entities_written,
            edges_written,
            file.language.to_string(),
            file.indexed_at,
        ],
    )?;
    Ok((entities_written, edges_written))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extract::ParseContext;
    use chrono::DateTime;
    use std::path::Path;

    fn outcome_with(source: &str, _name: &str) -> ExtractionOutcome {
        let registry = crate::parser::ParserRegistry::new();
        let ctx = ParseContext {
            git_commit: "test".to_string(),
            indexed_at: DateTime::from_timestamp(1_700_000_000, 0).unwrap(),
        };
        registry.parse_file(
            Path::new("src/lib.rs"),
            Language::Rust,
            source.as_bytes(),
            &ctx,
        )
    }

    fn file_write(rel: &str, hash: &str, outcome: ExtractionOutcome) -> FileWrite {
        FileWrite {
            rel_path: PathBuf::from(rel),
            language: Language::Rust,
            file_hash: hash.to_string(),
            git_commit: "test".to_string(),
            indexed_at: 1_700_000_000,
            outcome,
        }
    }

    #[test]
    fn flush_writes_entities_edges_and_cache_then_replaces() {
        let conn = agent_core::db::open_in_memory().unwrap();
        let mut writer = BatchWriter::new(conn);
        let first = outcome_with("pub fn a() { b(); }\nfn b() {}\nuse std::fmt;\n", "a");
        let counts = writer
            .flush(&[file_write("src/lib.rs", "h1", first)])
            .unwrap();
        let (entities, edges) = counts[0];
        assert_eq!(entities, 2);
        assert!(edges >= 1, "call/import edges recorded: {edges}");
        let cached = writer.load_cache("src/lib.rs").unwrap().unwrap();
        assert_eq!(cached.file_hash, "h1");

        // Re-index same file with one entity: stale rows must be gone.
        let second = outcome_with("pub fn c() {}\n", "c");
        let counts = writer
            .flush(&[file_write("src/lib.rs", "h2", second)])
            .unwrap();
        let (entities, _) = counts[0];
        assert_eq!(entities, 1);
        let cached = writer.load_cache("src/lib.rs").unwrap().unwrap();
        assert_eq!(cached.file_hash, "h2");
        assert_eq!(cached.git_commit, "test");
    }

    #[test]
    fn failed_batch_rolls_back_whole_file() {
        let conn = agent_core::db::open_in_memory().unwrap();
        let mut writer = BatchWriter::new(conn);
        let good = outcome_with("pub fn a() {}\n", "a");
        let good_id = good.entities[0].entity_id;
        writer
            .flush(&[file_write("src/lib.rs", "h1", good)])
            .unwrap();

        // Second file reuses the first file's fresh entity UUID -> PK
        // conflict mid-batch must roll back the whole transaction,
        // including the first file's cache update.
        let fresh = outcome_with("pub fn a() {}\n", "a");
        let mut bad = outcome_with("pub fn z() {}\n", "z");
        bad.entities[0].entity_id = fresh.entities[0].entity_id;
        let _ = good_id;
        let result = writer.flush(&[
            file_write("src/lib.rs", "h2", fresh),
            file_write("src/other.rs", "h3", bad),
        ]);
        assert!(result.is_err(), "PK conflict must fail the batch");
        // Cache still shows the pre-batch state.
        let cached = writer.load_cache("src/lib.rs").unwrap().unwrap();
        assert_eq!(cached.file_hash, "h1");
    }

    #[test]
    fn load_all_cache_roundtrip() {
        let conn = agent_core::db::open_in_memory().unwrap();
        let mut writer = BatchWriter::new(conn);
        let out = outcome_with("pub fn a() {}\n", "a");
        writer
            .flush(&[file_write("src/lib.rs", "hx", out)])
            .unwrap();
        let all = writer.load_all_cache().unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(all["src/lib.rs"].file_hash, "hx");
    }
}
