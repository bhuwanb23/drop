//! Graduated Context Delivery layer (sub-phase 1.8): the single
//! component every entity read passes through. Tier 1 = signature,
//! Tier 2 = signature + body, Tier 3 = full file (or structured
//! summary over budget). Enforces per-entity token budgets,
//! language-aware body extraction, body-hash freshness validation,
//! and session access-log semantics: same-tier suppression and
//! differential Tier-1→Tier-2 upgrades (service-level analog of TRL
//! Stage 3 / EntityCache; real integration is Phases 7/9).

mod compute;

pub use compute::{fit_slot, SlotNote};

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use agent_core::config::KnowledgeConfig;
use serde::Serialize;

use crate::gcd_truncate::truncate_signature;
use crate::readcache::ReadCache;

/// Requested disclosure tier (explicit, never inferred).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GcdTier {
    Signature,
    Body,
    File,
}

/// Fields shared by Tier 1 and (full) Tier 2 responses.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SigFields {
    pub name: String,
    pub qualified_name: String,
    pub entity_type: String,
    pub file_path: String,
    pub line_start: i64,
    pub line_end: i64,
    pub language: String,
    /// Declaration, truncated to the signature budget.
    pub signature: String,
    pub is_test: bool,
    pub is_public: bool,
    pub community_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub community_name: Option<String>,
    /// SHA-256 of the file as it exists now.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_hash: Option<String>,
    /// Indexed body hash (Tier 1 anchor).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content_hash: Option<String>,
    pub indexed_at: i64,
    pub is_stale: bool,
}

/// Tier 1 response: signature only, no body.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SignatureEntity {
    pub tier: u8,
    pub entity_id: String,
    #[serde(flatten)]
    pub fields: SigFields,
}

/// Tier 2 response. When `fields` is `None` this is a differential
/// upgrade (Tier 1 already delivered this session): only `entity_id`,
/// body/doc and freshness fields are serialized.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BodyEntity {
    pub tier: u8,
    pub entity_id: String,
    #[serde(flatten, skip_serializing_if = "Option::is_none")]
    pub fields: Option<SigFields>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub doc_comment: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body_note: Option<String>,
    /// SHA-256 of the delivered body text (or indexed body hash for
    /// the bodyless Go-interface case).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content_hash: Option<String>,
    pub body_stale: bool,
    pub body_hash_mismatch: bool,
}

/// Tier-1-lite entity reference inside a Tier 3 file response.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FileEntitySig {
    pub tier: u8,
    pub name: String,
    pub line_start: i64,
    pub entity_type: String,
    pub signature: String,
}

/// Tier 3 response: full file, structured summary, or line range.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FileContent {
    pub tier: u8,
    pub path: String,
    pub language: String,
    pub total_lines: usize,
    pub hash: String,
    /// `"full"`, `"summary"`, or `"lines:{start}-{end}"`.
    pub content_type: String,
    pub content: String,
    pub entities: Vec<FileEntitySig>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size_note: Option<String>,
}

/// One delivered GCD payload.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum GcdResult {
    Signature(SignatureEntity),
    Body(BodyEntity),
    File(FileContent),
}

/// Delivery wrapper: payload plus suppression flag (same-tier repeat
/// served from the access log without re-evaluation).
#[derive(Debug, Clone, PartialEq)]
pub struct Delivery {
    pub payload: GcdResult,
    pub cache_hit: bool,
}

/// GCD failure modes.
#[derive(Debug)]
pub enum GcdError {
    Db(rusqlite::Error),
    Io(std::io::Error),
    NotFound(String),
    ReadCache(crate::readcache::ReadCacheError),
}

impl std::fmt::Display for GcdError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GcdError::Db(e) => write!(f, "gcd db error: {e}"),
            GcdError::Io(e) => write!(f, "gcd io error: {e}"),
            GcdError::NotFound(what) => write!(f, "gcd not found: {what}"),
            GcdError::ReadCache(e) => write!(f, "gcd read-cache error: {e}"),
        }
    }
}

impl std::error::Error for GcdError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            GcdError::Db(e) => Some(e),
            GcdError::Io(e) => Some(e),
            GcdError::NotFound(_) => None,
            GcdError::ReadCache(e) => Some(e),
        }
    }
}

impl From<rusqlite::Error> for GcdError {
    fn from(e: rusqlite::Error) -> Self {
        GcdError::Db(e)
    }
}
impl From<std::io::Error> for GcdError {
    fn from(e: std::io::Error) -> Self {
        GcdError::Io(e)
    }
}
impl From<crate::readcache::ReadCacheError> for GcdError {
    fn from(e: crate::readcache::ReadCacheError) -> Self {
        GcdError::ReadCache(e)
    }
}

/// Token budgets enforced by the layer (from `KnowledgeConfig`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GcdBudgets {
    pub signature: u32,
    pub body: u32,
    pub file: u32,
    pub slot: u32,
}

impl GcdBudgets {
    pub fn from_config(cfg: &KnowledgeConfig) -> Self {
        Self {
            signature: cfg.gcd_signature_max_tokens,
            body: cfg.gcd_body_max_tokens,
            file: cfg.gcd_file_max_tokens,
            slot: cfg.tool_results_slot_tokens,
        }
    }
}

#[derive(Debug, Clone)]
enum CachedTier {
    Sig(SignatureEntity),
    Body(BodyEntity),
}

#[derive(Debug, Clone)]
struct AccessRecord {
    tier: u8,
    at: i64,
    cached: CachedTier,
}

/// Full DB row for one entity (GCD-local fetch).
struct EntityFull {
    entity_id: String,
    name: String,
    qualified_name: String,
    entity_type: String,
    file_path: String,
    line_start: i64,
    line_end: i64,
    language: String,
    signature: String,
    is_test: bool,
    is_public: bool,
    community_id: Option<i64>,
    community_name: Option<String>,
    doc_comment: Option<String>,
    body_hash: Option<String>,
    indexed_at: i64,
}

/// The GCD layer: pure content shaping over DB + ReadCache + disk.
pub struct GcdLayer {
    root: PathBuf,
    cache: Option<Arc<ReadCache>>,
    budgets: GcdBudgets,
    access: Mutex<HashMap<String, AccessRecord>>,
}

impl GcdLayer {
    pub fn new(root: PathBuf, cache: Option<Arc<ReadCache>>, budgets: GcdBudgets) -> Self {
        Self {
            root,
            cache,
            budgets,
            access: Mutex::new(HashMap::new()),
        }
    }

    pub fn budgets(&self) -> GcdBudgets {
        self.budgets
    }

    /// Root path accessor for wiring code.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Number of entities in the session access log.
    pub fn tracked(&self) -> usize {
        self.access.lock().map_or(0, |m| m.len())
    }

    fn fetch_entity(
        &self,
        conn: &rusqlite::Connection,
        entity_id: &str,
    ) -> Result<EntityFull, GcdError> {
        conn.query_row(
            "SELECT e.entity_id, e.name, e.qualified_name, e.entity_type, e.file_path, \
             e.line_start, e.line_end, e.language, e.signature, e.is_test, e.is_public, \
             e.community_id, c.name, e.doc_comment, e.body_hash, e.indexed_at \
             FROM code_entities e \
             LEFT JOIN communities c ON c.community_id = e.community_id \
             WHERE e.entity_id = ?1",
            [entity_id],
            |r| {
                Ok(EntityFull {
                    entity_id: r.get(0)?,
                    name: r.get(1)?,
                    qualified_name: r.get(2)?,
                    entity_type: r.get(3)?,
                    file_path: r.get(4)?,
                    line_start: r.get(5)?,
                    line_end: r.get(6)?,
                    language: r.get(7)?,
                    signature: truncate_signature(&r.get::<_, String>(8)?, self.budgets.signature),
                    is_test: r.get::<_, i64>(9)? != 0,
                    is_public: r.get::<_, i64>(10)? != 0,
                    community_id: r.get(11)?,
                    community_name: r.get(12)?,
                    doc_comment: r.get(13)?,
                    body_hash: r.get(14)?,
                    indexed_at: r.get(15)?,
                })
            },
        )
        .map_err(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => {
                GcdError::NotFound(format!("entity {entity_id}"))
            }
            other => GcdError::Db(other),
        })
    }

    fn record(&self, entity_id: &str, tier: u8, cached: CachedTier) {
        if let Ok(mut map) = self.access.lock() {
            map.insert(
                entity_id.to_string(),
                AccessRecord {
                    tier,
                    at: chrono::Utc::now().timestamp(),
                    cached,
                },
            );
        }
    }

    /// Tier 3 delivery (file content).
    pub fn tier3(
        &self,
        conn: &rusqlite::Connection,
        path: &str,
        full: bool,
        lines: Option<(u32, u32)>,
    ) -> Result<Delivery, GcdError> {
        let file = self.compute_file(conn, path, full, lines)?;
        Ok(Delivery {
            payload: GcdResult::File(file),
            cache_hit: false,
        })
    }
}
