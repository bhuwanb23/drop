//! RRF hybrid search (sub-phase 1.6): fuses 1.4 BM25 and 1.5 semantic
//! rankings with Reciprocal Rank Fusion, plus the exact-name shortcut,
//! fallback modes, community coherence bonus, and service-level query
//! suppression. Tool registration/TRL defer to Phase 3; results are
//! serde structs shaped like the `search_code` guide JSON.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde::Serialize;

use crate::embed::{EmbedError, SemanticSearcher};
use crate::read_tools::hydrate_l1;
use crate::readcache::ReadCache;
use crate::search::{SearchError, SearchOptions, SearchService};

/// Which systems contributed to a hybrid response.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SearchMode {
    HybridRrf,
    Bm25Only,
    SemanticOnly,
    ExactName,
}

/// Why an entity was returned (guide JSON values).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum MatchReason {
    Hybrid,
    Bm25Only,
    SemanticOnly,
    ExactNameMatch,
}

/// GCD scope requested for a search.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum GcdScope {
    #[default]
    Signatures,
    Bodies,
    Files,
}

impl GcdScope {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Signatures => "signatures",
            Self::Bodies => "bodies",
            Self::Files => "files",
        }
    }
}

/// One hydrated search result (GCD Level 1 by default).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HybridResult {
    pub rank: usize,
    pub entity_id: String,
    pub name: String,
    pub qualified_name: String,
    pub entity_type: String,
    pub file_path: String,
    pub line_start: i64,
    pub line_end: i64,
    pub language: String,
    pub signature: String,
    pub is_test: bool,
    pub is_public: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bm25_score: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub semantic_score: Option<f32>,
    pub rrf_score: f32,
    pub match_reason: MatchReason,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_content: Option<String>,
}

/// The `search_code` response shape.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HybridResponse {
    pub query: String,
    pub total_pool_size: usize,
    pub results_returned: usize,
    pub search_mode: SearchMode,
    pub bm25_available: bool,
    pub semantic_available: bool,
    pub cache_hit: bool,
    pub results: Vec<HybridResult>,
    /// Aggregate slot-budget outcome when a GCD layer is attached
    /// (sub-phase 1.8); `None` otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slot_note: Option<crate::gcd::SlotNote>,
}

/// Search parameters (guide: limit/scope + practical filters).
#[derive(Debug, Clone, PartialEq)]
pub struct HybridOptions {
    /// Final results (clamped to 1..=30; default 10).
    pub limit: u32,
    pub scope: GcdScope,
    pub entity_type_filter: Option<Vec<String>>,
    pub language_filter: Option<Vec<String>>,
    pub community_id_filter: Option<u32>,
    pub exclude_tests: bool,
    /// Community of the current working context (EXECUTE phase only;
    /// `None` during ORIENT). Enables the coherence bonus.
    pub context_community: Option<i64>,
}

impl Default for HybridOptions {
    fn default() -> Self {
        Self {
            limit: 10,
            scope: GcdScope::Signatures,
            entity_type_filter: None,
            language_filter: None,
            community_id_filter: None,
            exclude_tests: true,
            context_community: None,
        }
    }
}

#[derive(Debug)]
pub enum HybridError {
    IndexNotBuilt(String),
    Search(SearchError),
    Embed(EmbedError),
    Db(rusqlite::Error),
}

impl fmt::Display for HybridError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::IndexNotBuilt(msg) => write!(f, "{msg}"),
            Self::Search(e) => write!(f, "hybrid BM25 search error: {e}"),
            Self::Embed(e) => write!(f, "hybrid semantic search error: {e}"),
            Self::Db(e) => write!(f, "hybrid database error: {e}"),
        }
    }
}

impl std::error::Error for HybridError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::IndexNotBuilt(_) => None,
            Self::Search(e) => Some(e),
            Self::Embed(e) => Some(e),
            Self::Db(e) => Some(e),
        }
    }
}

impl From<rusqlite::Error> for HybridError {
    fn from(e: rusqlite::Error) -> Self {
        Self::Db(e)
    }
}

impl From<SearchError> for HybridError {
    fn from(e: SearchError) -> Self {
        Self::Search(e)
    }
}

impl From<EmbedError> for HybridError {
    fn from(e: EmbedError) -> Self {
        Self::Embed(e)
    }
}

/// One fused candidate (pre-hydration).
#[derive(Debug, Clone, PartialEq)]
pub struct RrfCandidate {
    pub entity_id: String,
    pub rrf_score: f32,
    pub bm25_score: Option<f32>,
    pub semantic_score: Option<f32>,
    pub bm25_rank: Option<usize>,
    pub semantic_rank: Option<usize>,
}

fn sort_candidates(candidates: &mut [RrfCandidate]) {
    candidates.sort_by(|a, b| {
        b.rrf_score
            .total_cmp(&a.rrf_score)
            .then_with(|| {
                a.bm25_rank
                    .unwrap_or(usize::MAX)
                    .cmp(&b.bm25_rank.unwrap_or(usize::MAX))
            })
            .then_with(|| a.entity_id.cmp(&b.entity_id))
    });
}

/// Reciprocal Rank Fusion over two ranked lists (id, score), 1-based
/// ranks after list order. Duplicate ids keep their first rank.
pub fn rrf_combine(
    bm25: &[(String, f32)],
    semantic: &[(String, f32)],
    k: u32,
) -> Vec<RrfCandidate> {
    let kf = k.max(1) as f32;
    let mut map: HashMap<String, RrfCandidate> = HashMap::new();
    for (i, (id, score)) in bm25.iter().enumerate() {
        let rank = i + 1;
        let cand = map.entry(id.clone()).or_insert(RrfCandidate {
            entity_id: id.clone(),
            rrf_score: 0.0,
            bm25_score: None,
            semantic_score: None,
            bm25_rank: None,
            semantic_rank: None,
        });
        if cand.bm25_rank.is_none() {
            cand.bm25_rank = Some(rank);
            cand.bm25_score = Some(*score);
            cand.rrf_score += 1.0 / (kf + rank as f32);
        }
    }
    for (i, (id, score)) in semantic.iter().enumerate() {
        let rank = i + 1;
        let cand = map.entry(id.clone()).or_insert(RrfCandidate {
            entity_id: id.clone(),
            rrf_score: 0.0,
            bm25_score: None,
            semantic_score: None,
            bm25_rank: None,
            semantic_rank: None,
        });
        if cand.semantic_rank.is_none() {
            cand.semantic_rank = Some(rank);
            cand.semantic_score = Some(*score);
            cand.rrf_score += 1.0 / (kf + rank as f32);
        }
    }
    let mut out: Vec<RrfCandidate> = map.into_values().collect();
    sort_candidates(&mut out);
    out
}

/// Community coherence bonus: `+0.1/(K+1)` for candidates whose
/// community equals the context community (guide magnitude).
pub fn apply_coherence_bonus(
    candidates: &mut [RrfCandidate],
    communities: &HashMap<String, Option<i64>>,
    context_community: Option<i64>,
    k: u32,
    enabled: bool,
) {
    if !enabled {
        return;
    }
    let Some(ctx) = context_community else {
        return;
    };
    let bonus = 0.1 / (k.max(1) as f32 + 1.0);
    for cand in candidates.iter_mut() {
        if communities.get(&cand.entity_id).copied().flatten() == Some(ctx) {
            cand.rrf_score += bonus;
        }
    }
}

const QUESTION_WORDS: [&str; 5] = ["what", "how", "find", "show", "list"];

/// Exact-name detection (guide rules): no whitespace, 2–100 chars, not a
/// question word, and qualified (`::`/`.`) or a valid identifier.
pub fn is_exact_name_query(query: &str) -> bool {
    let q = query.trim();
    if q.chars().any(char::is_whitespace) {
        return false;
    }
    let len = q.chars().count();
    if !(2..=100).contains(&len) {
        return false;
    }
    if QUESTION_WORDS.contains(&q.to_lowercase().as_str()) {
        return false;
    }
    if q.contains("::") || q.contains('.') {
        return true;
    }
    let mut chars = q.chars();
    match chars.next() {
        Some(first) if first.is_ascii_alphabetic() || first == '_' => {
            chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        }
        _ => false,
    }
}

/// Fused search service over the BM25 index and (optionally) the
/// semantic cache, with service-level query suppression.
pub struct HybridSearcher {
    bm25: Option<SearchService>,
    semantic: Option<Arc<SemanticSearcher>>,
    rrf_k: u32,
    coherence_enabled: bool,
    query_cache: Mutex<HashMap<String, HybridResponse>>,
    /// Project root for GCD L2/L3 file reads (None = L1 only).
    root: Option<PathBuf>,
    /// Optional ReadCache for body/file reads (direct fs when absent).
    read_cache: Option<Arc<ReadCache>>,
    /// Optional GCD layer (sub-phase 1.8): budget enforcement,
    /// access-log suppression/differential, aggregate slot fit.
    gcd: Option<Arc<crate::gcd::GcdLayer>>,
}

impl HybridSearcher {
    pub fn new(
        bm25: Option<SearchService>,
        semantic: Option<Arc<SemanticSearcher>>,
        rrf_k: u32,
        coherence_enabled: bool,
    ) -> Self {
        Self {
            bm25,
            semantic,
            rrf_k: rrf_k.max(1),
            coherence_enabled,
            query_cache: Mutex::new(HashMap::new()),
            root: None,
            read_cache: None,
            gcd: None,
        }
    }

    /// Set the ReadCache used for GCD body/file reads.
    pub fn with_read_cache(mut self, cache: Arc<ReadCache>) -> Self {
        self.read_cache = Some(cache);
        self
    }

    /// Set the project root used for GCD body/file reads.
    pub fn with_root(mut self, root: PathBuf) -> Self {
        self.root = Some(root);
        self
    }

    /// Attach the GCD layer (sub-phase 1.8): scope fills delegate to
    /// it (truncated signatures, Tier-2 bodies, Tier-3 contents) and
    /// final results pass the aggregate slot budget.
    pub fn with_gcd(mut self, gcd: Arc<crate::gcd::GcdLayer>) -> Self {
        self.gcd = Some(gcd);
        self
    }

    /// Fill `body` (L2) or `file_content` (L3) per the requested scope,
    /// through the ReadCache when configured.
    fn apply_scope(
        &self,
        conn: &rusqlite::Connection,
        scope: GcdScope,
        results: &mut [HybridResult],
    ) {
        // Sub-phase 1.8: GCD-attached fills delegate to the layer
        // (budget enforcement + access-log semantics).
        match scope {
            GcdScope::Signatures => {
                if let Some(gcd) = &self.gcd {
                    for r in results.iter_mut() {
                        let fallback = crate::gcd_truncate::truncate_signature(
                            &r.signature,
                            gcd.budgets().signature,
                        );
                        r.signature = match gcd.tier1(conn, &r.entity_id) {
                            Ok(d) => match &d.payload {
                                crate::gcd::GcdResult::Signature(s) => s.fields.signature.clone(),
                                _ => fallback,
                            },
                            Err(_) => fallback,
                        };
                    }
                }
                return;
            }
            GcdScope::Bodies => {
                if let Some(gcd) = &self.gcd {
                    for r in results.iter_mut() {
                        if let Ok(d) = gcd.tier2(conn, &r.entity_id) {
                            if let crate::gcd::GcdResult::Body(b) = &d.payload {
                                r.body = b.body.clone();
                                if let Some(f) = &b.fields {
                                    r.signature = f.signature.clone();
                                }
                            }
                        }
                    }
                    return;
                }
            }
            GcdScope::Files => {
                if let Some(gcd) = &self.gcd {
                    let mut files: HashMap<String, Option<String>> = HashMap::new();
                    for r in results.iter_mut() {
                        let content = files
                            .entry(r.file_path.clone())
                            .or_insert_with(|| {
                                gcd.tier3(conn, &r.file_path, false, None).ok().and_then(
                                    |d| match d.payload {
                                        crate::gcd::GcdResult::File(f) => Some(f.content),
                                        _ => None,
                                    },
                                )
                            })
                            .clone();
                        r.file_content = content;
                    }
                    return;
                }
            }
        }
        let Some(root) = &self.root else {
            return;
        };
        match scope {
            GcdScope::Signatures => {}
            GcdScope::Bodies => {
                for r in results.iter_mut() {
                    r.body = match &self.read_cache {
                        Some(cache) => cache.lines(conn, &r.file_path).ok().map(|lines| {
                            crate::read_tools::extract_lines(&lines, r.line_start, r.line_end)
                        }),
                        None => crate::read_tools::entity_body(
                            root,
                            &r.file_path,
                            r.line_start,
                            r.line_end,
                        ),
                    };
                }
            }
            GcdScope::Files => {
                let mut files: HashMap<String, Option<String>> = HashMap::new();
                for r in results.iter_mut() {
                    let content = files
                        .entry(r.file_path.clone())
                        .or_insert_with(|| match &self.read_cache {
                            Some(cache) => cache
                                .read_text(conn, &r.file_path)
                                .ok()
                                .map(|t| (*t.content).clone()),
                            None => crate::read_tools::read_file_text(root, &r.file_path),
                        })
                        .clone();
                    r.file_content = content;
                }
            }
        }
    }

    fn cache_key(query: &str, opts: &HybridOptions) -> String {
        format!(
            "{query}|{}|{}|{:?}|{:?}|{:?}|{}|{:?}",
            opts.limit,
            opts.scope.as_str(),
            opts.entity_type_filter,
            opts.language_filter,
            opts.community_id_filter,
            opts.exclude_tests,
            opts.context_community,
        )
    }

    fn cache_get(&self, key: &str) -> Option<HybridResponse> {
        let cache = self.query_cache.lock().ok()?;
        let mut hit = cache.get(key)?.clone();
        hit.cache_hit = true;
        Some(hit)
    }

    fn cache_put(&self, key: String, response: &HybridResponse) {
        if let Ok(mut cache) = self.query_cache.lock() {
            cache.insert(key, response.clone());
        }
    }

    fn exact_name_lookup(
        conn: &rusqlite::Connection,
        query: &str,
        exclude_tests: bool,
    ) -> Result<Vec<String>, HybridError> {
        let sql = if exclude_tests {
            "SELECT entity_id FROM code_entities
             WHERE (name = ?1 OR qualified_name = ?1) AND is_test = 0
             ORDER BY entity_id"
        } else {
            "SELECT entity_id FROM code_entities
             WHERE name = ?1 OR qualified_name = ?1
             ORDER BY entity_id"
        };
        let mut stmt = conn.prepare(sql)?;
        let rows = stmt.query_map(rusqlite::params![query], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    fn communities_for(
        conn: &rusqlite::Connection,
        ids: &[String],
    ) -> Result<HashMap<String, Option<i64>>, HybridError> {
        let mut out = HashMap::new();
        if ids.is_empty() {
            return Ok(out);
        }
        let placeholders = vec!["?"; ids.len()].join(",");
        let sql = format!(
            "SELECT entity_id, community_id FROM code_entities WHERE entity_id IN ({placeholders})"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(ids.iter()), |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, Option<i64>>(1)?))
        })?;
        for row in rows {
            let (id, comm) = row?;
            out.insert(id, comm);
        }
        Ok(out)
    }

    /// Run a hybrid search (exact-name shortcut → pool → RRF → bonus →
    /// post-filters → GCD L1 hydration).
    pub fn search(
        &self,
        conn: &rusqlite::Connection,
        query: &str,
        opts: &HybridOptions,
    ) -> Result<HybridResponse, HybridError> {
        let limit = (opts.limit.clamp(1, 30)) as usize;
        let key = Self::cache_key(query, opts);
        if let Some(hit) = self.cache_get(&key) {
            return Ok(hit);
        }

        // Exact-name shortcut (guide): unique SQL hit returns immediately.
        let mut name_boost: HashSet<String> = HashSet::new();
        if is_exact_name_query(query) {
            let ids = Self::exact_name_lookup(conn, query, opts.exclude_tests)?;
            if ids.len() == 1 {
                let rows = hydrate_l1(conn, &ids)?;
                if let Some(row) = rows.get(&ids[0]) {
                    let mut shortcut_results = vec![HybridResult {
                        rank: 1,
                        entity_id: row.entity_id.clone(),
                        name: row.name.clone(),
                        qualified_name: row.qualified_name.clone(),
                        entity_type: row.entity_type.clone(),
                        file_path: row.file_path.clone(),
                        line_start: row.line_start,
                        line_end: row.line_end,
                        language: row.language.clone(),
                        signature: row.signature.clone(),
                        is_test: row.is_test,
                        is_public: row.is_public,
                        bm25_score: Some(1.0),
                        semantic_score: Some(1.0),
                        rrf_score: 1.0,
                        match_reason: MatchReason::ExactNameMatch,
                        body: None,
                        file_content: None,
                    }];
                    self.apply_scope(conn, opts.scope, &mut shortcut_results);
                    let response = HybridResponse {
                        query: query.to_string(),
                        total_pool_size: 1,
                        results_returned: 1,
                        search_mode: SearchMode::ExactName,
                        bm25_available: self.bm25.is_some(),
                        semantic_available: self.semantic.is_some(),
                        cache_hit: false,
                        results: shortcut_results,
                        slot_note: None,
                    };
                    self.cache_put(key, &response);
                    return Ok(response);
                }
            } else if ids.len() > 1 {
                name_boost = ids.into_iter().collect();
            }
        }

        let internal = (limit * 5).max(50);
        let (bm25_available, bm25_hits) = match &self.bm25 {
            Some(svc) => {
                let search_opts = SearchOptions {
                    limit: internal as u32,
                    internal_limit: Some(internal as u32),
                    exclude_tests: opts.exclude_tests,
                    ..SearchOptions::default()
                };
                match svc.search(conn, query, &search_opts) {
                    Ok(hits) => (
                        true,
                        hits.iter()
                            .map(|h| (h.entity_id.clone(), h.bm25_score))
                            .collect::<Vec<_>>(),
                    ),
                    Err(e) => {
                        log::warn!("hybrid: BM25 search failed ({e}); treating as unavailable");
                        (false, Vec::new())
                    }
                }
            }
            None => (false, Vec::new()),
        };
        let (semantic_available, semantic_hits) = match &self.semantic {
            Some(sem) if sem.valid_count() > 0 => {
                match sem.search(query, internal, Some(internal)) {
                    Ok(hits) => (
                        true,
                        hits.iter()
                            .map(|h| (h.entity_id.clone(), h.semantic_score))
                            .collect::<Vec<_>>(),
                    ),
                    Err(e) => {
                        log::warn!("hybrid: semantic search failed ({e}); treating as unavailable");
                        (false, Vec::new())
                    }
                }
            }
            _ => (false, Vec::new()),
        };

        if !bm25_available && !semantic_available {
            return Err(HybridError::IndexNotBuilt(
                "Knowledge index not built. Run 'agent index rebuild' to build the search index."
                    .to_string(),
            ));
        }
        let search_mode = match (bm25_available, semantic_available) {
            (true, true) => SearchMode::HybridRrf,
            (true, false) => SearchMode::Bm25Only,
            (false, true) => SearchMode::SemanticOnly,
            (false, false) => unreachable!("both-unavailable handled above"),
        };

        let mut candidates = rrf_combine(&bm25_hits, &semantic_hits, self.rrf_k);
        let pool_size = candidates.len();
        if !name_boost.is_empty() {
            let boost = 1.0 / (self.rrf_k as f32 + 1.0);
            for cand in candidates.iter_mut() {
                if name_boost.contains(&cand.entity_id) {
                    cand.rrf_score += boost;
                }
            }
        }
        if opts.context_community.is_some() && self.coherence_enabled {
            let ids: Vec<String> = candidates.iter().map(|c| c.entity_id.clone()).collect();
            let communities = Self::communities_for(conn, &ids)?;
            apply_coherence_bonus(
                &mut candidates,
                &communities,
                opts.context_community,
                self.rrf_k,
                true,
            );
        }
        sort_candidates(&mut candidates);

        let pool_ids: Vec<String> = candidates.iter().map(|c| c.entity_id.clone()).collect();
        let rows = hydrate_l1(conn, &pool_ids)?;

        let type_filter: Option<HashSet<String>> = opts
            .entity_type_filter
            .as_ref()
            .map(|v| v.iter().map(|s| s.to_lowercase()).collect());
        let lang_filter: Option<HashSet<String>> = opts
            .language_filter
            .as_ref()
            .map(|v| v.iter().map(|s| s.to_lowercase()).collect());

        let mut results: Vec<HybridResult> = Vec::new();
        for cand in &candidates {
            if results.len() >= limit {
                break;
            }
            let Some(row) = rows.get(&cand.entity_id) else {
                continue;
            };
            if let Some(types) = &type_filter {
                if !types.contains(&row.entity_type.to_lowercase()) {
                    continue;
                }
            }
            if let Some(langs) = &lang_filter {
                if !langs.contains(&row.language.to_lowercase()) {
                    continue;
                }
            }
            if let Some(want) = opts.community_id_filter {
                if row.community_id != Some(i64::from(want)) {
                    continue;
                }
            }
            if opts.exclude_tests && row.is_test {
                continue;
            }
            let match_reason = match (cand.bm25_rank.is_some(), cand.semantic_rank.is_some()) {
                (true, true) => MatchReason::Hybrid,
                (true, false) => MatchReason::Bm25Only,
                (false, true) => MatchReason::SemanticOnly,
                (false, false) => MatchReason::Bm25Only,
            };
            results.push(HybridResult {
                rank: results.len() + 1,
                entity_id: row.entity_id.clone(),
                name: row.name.clone(),
                qualified_name: row.qualified_name.clone(),
                entity_type: row.entity_type.clone(),
                file_path: row.file_path.clone(),
                line_start: row.line_start,
                line_end: row.line_end,
                language: row.language.clone(),
                signature: row.signature.clone(),
                is_test: row.is_test,
                is_public: row.is_public,
                bm25_score: cand.bm25_score,
                semantic_score: cand.semantic_score,
                rrf_score: cand.rrf_score,
                match_reason,
                body: None,
                file_content: None,
            });
        }

        self.apply_scope(conn, opts.scope, &mut results);

        // Sub-phase 1.8: aggregate slot budget over the ranked prefix.
        let slot_note = match &self.gcd {
            Some(gcd) => {
                let (kept, note) = crate::gcd::fit_slot(
                    results,
                    |r| {
                        crate::gcd_truncate::approx_tokens(
                            &serde_json::to_string(r).unwrap_or_default(),
                        )
                    },
                    gcd.budgets().slot,
                );
                results = kept;
                Some(note)
            }
            None => None,
        };

        let response = HybridResponse {
            query: query.to_string(),
            total_pool_size: pool_size,
            results_returned: results.len(),
            search_mode,
            bm25_available,
            semantic_available,
            cache_hit: false,
            results,
            slot_note,
        };
        self.cache_put(key, &response);
        Ok(response)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::embed::{EmbeddingCache, FakeEmbedder};

    fn pairs(items: &[(&str, f32)]) -> Vec<(String, f32)> {
        items.iter().map(|(id, s)| (id.to_string(), *s)).collect()
    }

    /// Guide test 1 — exact RRF scores and ranking.
    #[test]
    fn rrf_scores_and_ranking_match_guide() {
        let bm25 = pairs(&[("A", 0.9), ("B", 0.8), ("C", 0.7)]);
        let semantic = pairs(&[("C", 0.95), ("A", 0.9), ("D", 0.8)]);
        let out = rrf_combine(&bm25, &semantic, 60);
        let by_id: HashMap<&str, f32> = out
            .iter()
            .map(|c| (c.entity_id.as_str(), c.rrf_score))
            .collect();
        assert!(
            (by_id["A"] - (1.0 / 61.0 + 1.0 / 62.0)).abs() < 1e-5,
            "A={}",
            by_id["A"]
        );
        assert!((by_id["B"] - 1.0 / 62.0).abs() < 1e-5);
        assert!((by_id["C"] - (1.0 / 63.0 + 1.0 / 61.0)).abs() < 1e-5);
        assert!((by_id["D"] - 1.0 / 63.0).abs() < 1e-5);
        let order: Vec<&str> = out.iter().map(|c| c.entity_id.as_str()).collect();
        assert_eq!(order, ["A", "C", "B", "D"]);
    }

    /// Guide test 2 — K parameter effect.
    #[test]
    fn k_parameter_dampens_top_ranks() {
        let bm25 = pairs(&[("A", 0.9), ("B", 0.8)]);
        let semantic = pairs(&[("A", 0.9), ("B", 0.8)]);
        let at = |k: u32| rrf_combine(&bm25, &semantic, k)[0].rrf_score;
        assert!(at(10) > at(60), "small K weights rank 1 much higher");
        assert!(at(60) > at(100), "large K flattens ranks");
        assert!((at(10) - 2.0 / 11.0).abs() < 1e-6);
        assert!((at(100) - 2.0 / 101.0).abs() < 1e-6);
        for k in [10u32, 60, 100] {
            let out = rrf_combine(&bm25, &semantic, k);
            assert_eq!(out.len(), 2);
            assert!(out[0].rrf_score >= out[1].rrf_score);
        }
    }

    /// Guide test 13 — all scores positive; both-systems candidates
    /// outscore single-system ones.
    #[test]
    fn rrf_scores_positive_and_favor_consistency() {
        let bm25 = pairs(&[("A", 0.9), ("B", 0.8), ("C", 0.7)]);
        let semantic = pairs(&[("C", 0.95), ("A", 0.9), ("D", 0.8)]);
        let out = rrf_combine(&bm25, &semantic, 60);
        assert!(out.iter().all(|c| c.rrf_score > 0.0));
        let both: Vec<f32> = out
            .iter()
            .filter(|c| c.bm25_rank.is_some() && c.semantic_rank.is_some())
            .map(|c| c.rrf_score)
            .collect();
        let single: Vec<f32> = out
            .iter()
            .filter(|c| c.bm25_rank.is_none() || c.semantic_rank.is_none())
            .map(|c| c.rrf_score)
            .collect();
        assert!(both.iter().all(|s| *s > 0.03));
        assert!(single.iter().all(|s| *s < 0.02));
        assert!(out[0].rrf_score >= out[out.len() - 1].rrf_score);
    }

    /// Guide test 5 — coherence bonus breaks ties, never overrides gaps.
    #[test]
    fn coherence_bonus_tips_ties_only() {
        let mk = |id: &str, score: f32| RrfCandidate {
            entity_id: id.to_string(),
            rrf_score: score,
            bm25_score: None,
            semantic_score: None,
            bm25_rank: None,
            semantic_rank: None,
        };
        let communities: HashMap<String, Option<i64>> =
            [("X".to_string(), Some(1)), ("Y".to_string(), Some(2))]
                .into_iter()
                .collect();
        // Equal scores: community-1 X wins with the bonus at context 1.
        let mut tied = vec![mk("Y", 0.02), mk("X", 0.02)];
        apply_coherence_bonus(&mut tied, &communities, Some(1), 60, true);
        let x = tied.iter().find(|c| c.entity_id == "X").unwrap();
        let y = tied.iter().find(|c| c.entity_id == "Y").unwrap();
        assert!(x.rrf_score > y.rrf_score, "bonus must tip the tie");
        // Real gap: bonus (~0.0016) cannot overcome 0.01.
        let mut gapped = vec![mk("Y", 0.03), mk("X", 0.02)];
        apply_coherence_bonus(&mut gapped, &communities, Some(1), 60, true);
        let x = gapped.iter().find(|c| c.entity_id == "X").unwrap();
        let y = gapped.iter().find(|c| c.entity_id == "Y").unwrap();
        assert!(y.rrf_score > x.rrf_score, "bonus must not override gaps");
        // Disabled flag / no context: no-op.
        let mut plain = vec![mk("X", 0.02)];
        apply_coherence_bonus(&mut plain, &communities, Some(1), 60, false);
        assert_eq!(plain[0].rrf_score, 0.02);
        apply_coherence_bonus(&mut plain, &communities, None, 60, true);
        assert_eq!(plain[0].rrf_score, 0.02);
    }

    fn temp_db_path(tag: &str) -> std::path::PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "agent-hybrid-{tag}-{}-{nanos}.db",
            std::process::id()
        ))
    }

    fn insert_named(conn: &rusqlite::Connection, entity_id: &str, name: &str, qname: &str) {
        conn.execute(
            "INSERT INTO code_entities (entity_id, name, qualified_name, entity_type,
                 file_path, line_start, line_end, language, signature, body_hash,
                 doc_comment, indexed_at, git_commit)
             VALUES (?1, ?2, ?3, 'Function', 'src/lib.rs', 1, 9, 'rust',
                     'pub fn x()', 'h', 'alpha tokens here', 0, 'test')",
            rusqlite::params![entity_id, name, qname],
        )
        .unwrap();
    }

    fn fake_searcher(rows: Vec<(String, Vec<f32>)>) -> Arc<SemanticSearcher> {
        Arc::new(SemanticSearcher::new(
            Arc::new(FakeEmbedder::new("fake", 8, false)),
            EmbeddingCache::from_rows("fake", 8, rows),
        ))
    }

    /// Guide test 3 — exact-name shortcut fires on a unique name;
    /// ambiguous names fall through to RRF.
    #[test]
    fn exact_name_shortcut_and_ambiguity() {
        // Detection table.
        assert!(is_exact_name_query("validate"));
        assert!(is_exact_name_query("auth::token::validate"));
        assert!(is_exact_name_query("mod.func"));
        assert!(!is_exact_name_query("validate token"));
        assert!(!is_exact_name_query("how"));
        assert!(!is_exact_name_query("find"));
        assert!(!is_exact_name_query("a"));
        assert!(!is_exact_name_query("123abc"));

        let path = temp_db_path("exact");
        let conn = agent_core::db::open(&path).unwrap();
        insert_named(&conn, "v1", "validate", "crate::auth::validate");
        insert_named(&conn, "p1", "process", "crate::a::process");
        insert_named(&conn, "p2", "process", "crate::b::process");
        let unit = vec![1.0f32, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        let searcher = HybridSearcher::new(
            None,
            Some(fake_searcher(vec![
                ("p1".to_string(), unit.clone()),
                ("p2".to_string(), unit),
            ])),
            60,
            true,
        );

        let started = std::time::Instant::now();
        let resp = searcher
            .search(&conn, "validate", &HybridOptions::default())
            .unwrap();
        let elapsed = started.elapsed();
        eprintln!("guide3 shortcut elapsed: {elapsed:?}");
        assert_eq!(resp.search_mode, SearchMode::ExactName);
        assert_eq!(resp.results.len(), 1);
        assert_eq!(resp.results[0].entity_id, "v1");
        assert_eq!(resp.results[0].match_reason, MatchReason::ExactNameMatch);
        assert_eq!(resp.results[0].bm25_score, Some(1.0));
        assert_eq!(resp.results[0].semantic_score, Some(1.0));
        assert_eq!(resp.results[0].rrf_score, 1.0);
        assert!(
            elapsed.as_millis() < 1000,
            "shortcut must skip both searches"
        );

        // Ambiguous: two "process" entities → no shortcut.
        let resp = searcher
            .search(&conn, "process", &HybridOptions::default())
            .unwrap();
        assert_ne!(resp.search_mode, SearchMode::ExactName);
        let _ = std::fs::remove_file(&path);
    }

    /// Guide test 10 — semantic unavailable → bm25_only, no error.
    #[test]
    fn bm25_only_fallback_when_semantic_unavailable() {
        let path = temp_db_path("bm25only");
        let conn = agent_core::db::open(&path).unwrap();
        insert_named(&conn, "v1", "alpha_handler", "crate::alpha_handler");
        let index_dir =
            std::env::temp_dir().join(format!("agent-hybrid-idx10-{}", std::process::id()));
        let (svc, _rebuilt) = SearchService::open_or_create(&index_dir, &conn).unwrap();
        svc.populate_full(&conn).unwrap();
        let searcher = HybridSearcher::new(Some(svc), None, 60, true);
        let resp = searcher
            .search(&conn, "alpha tokens", &HybridOptions::default())
            .unwrap();
        assert_eq!(resp.search_mode, SearchMode::Bm25Only);
        assert!(resp.bm25_available);
        assert!(!resp.semantic_available);
        assert_eq!(resp.results.len(), 1);
        assert_eq!(resp.results[0].entity_id, "v1");
        assert_eq!(resp.results[0].match_reason, MatchReason::Bm25Only);
        drop(conn);
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_dir_all(&index_dir);
    }
}
