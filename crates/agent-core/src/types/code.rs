use std::path::PathBuf;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::ids::EntityId;
use super::macros::str_enum;
use super::primitives::{EdgeType, EntityType, Language};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeEntity {
    pub entity_id: EntityId,
    pub name: String,
    pub qualified_name: String,
    pub entity_type: EntityType,
    pub file_path: PathBuf,
    pub line_start: u32,
    pub line_end: u32,
    pub language: Language,
    pub signature: String,
    pub body: Option<String>,
    pub body_hash: String,
    pub community_id: Option<u32>,
    pub is_test: bool,
    pub is_derived: bool,
    pub is_public: bool,
    pub doc_comment: Option<String>,
    pub indexed_at: DateTime<Utc>,
    pub git_commit: String,
}

/// Edge between two code entities in the knowledge graph.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EntityEdge {
    pub edge_id: Uuid,
    pub from_entity_id: EntityId,
    pub to_entity_id: EntityId,
    pub edge_type: EdgeType,
    pub weight: f32,
    pub git_commit: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SearchResult {
    pub entity: CodeEntity,
    pub bm25_score: f32,
    pub semantic_score: f32,
    pub rrf_score: f32,
    /// 1-based final rank.
    pub rank: u32,
    pub match_reason: MatchReason,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum MatchReason {
    Bm25Only,
    SemanticOnly,
    Hybrid,
    ExactNameMatch,
}

str_enum!(MatchReason {
    Bm25Only => "BM25_ONLY",
    SemanticOnly => "SEMANTIC_ONLY",
    Hybrid => "HYBRID",
    ExactNameMatch => "EXACT_NAME_MATCH",
});

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Community {
    pub community_id: u32,
    pub member_entity_ids: Vec<EntityId>,
    pub name: String,
    pub dominant_language: Language,
    pub internal_edge_weight: f32,
    pub external_edge_weight: f32,
}
