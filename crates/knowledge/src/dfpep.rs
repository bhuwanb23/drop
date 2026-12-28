//! DFPEP (Dependency-First Pre-Edit Protocol) graph walk
//! (sub-phase 1.11): given primary entities + change intents,
//! computes the ordered, tier-classified set of entities that must
//! also change, with parallel groups and schema impact. Consumed
//! by the Phase-3 PLAN phase; TDG construction lives there.

use agent_core::types::{EdgeType, Language, TaskComplexity};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

mod cache;
mod neighbors;
mod order;
mod schema;
mod traverse;

/// What kind of change is being made to a primary entity.
/// Determines which traversal directions are activated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ChangeIntent {
    SignatureChange,
    BehaviorChange,
    DeleteEntity,
    AddEntity,
    TypeChange,
    SchemaChange,
}

impl ChangeIntent {
    pub fn as_str(&self) -> &'static str {
        match self {
            ChangeIntent::SignatureChange => "SignatureChange",
            ChangeIntent::BehaviorChange => "BehaviorChange",
            ChangeIntent::DeleteEntity => "DeleteEntity",
            ChangeIntent::AddEntity => "AddEntity",
            ChangeIntent::TypeChange => "TypeChange",
            ChangeIntent::SchemaChange => "SchemaChange",
        }
    }

    /// (Callers, Implementors, TypeUsers, Dependencies, Tests)
    /// activation per the guide's intent-to-traversal matrix.
    pub fn directions(&self) -> [bool; 5] {
        match self {
            ChangeIntent::SignatureChange => [true, true, true, false, true],
            ChangeIntent::BehaviorChange => [false, false, false, false, true],
            ChangeIntent::DeleteEntity => [true, true, true, true, true],
            ChangeIntent::AddEntity => [false, false, false, false, false],
            ChangeIntent::TypeChange => [false, true, true, false, true],
            ChangeIntent::SchemaChange => [false, false, true, false, true],
        }
    }
}

/// Classify a natural-language change description into a
/// `ChangeIntent`. Conservative fallback: `SignatureChange`.
pub fn classify_intent(description: &str) -> ChangeIntent {
    let d = description.to_lowercase();
    if d.contains("field") {
        return ChangeIntent::TypeChange;
    }
    if d.contains("migration")
        || d.contains("schema")
        || d.contains("table")
        || d.contains("column")
    {
        return ChangeIntent::SchemaChange;
    }
    if d.contains("delete") || d.contains("remove") || d.contains("deprecate") {
        return ChangeIntent::DeleteEntity;
    }
    if d.contains("rename")
        || d.contains("move ")
        || d.contains("parameter")
        || d.contains("param ")
        || d.contains("return type")
        || d.contains("signature")
    {
        return ChangeIntent::SignatureChange;
    }
    if d.contains("add")
        && (d.contains("function")
            || d.contains("struct")
            || d.contains("class")
            || d.contains("method")
            || d.contains("enum")
            || d.contains("trait")
            || d.contains("interface")
            || d.contains("new "))
    {
        return ChangeIntent::AddEntity;
    }
    if d.contains("fix") || d.contains("optimize") || d.contains("refactor") {
        return ChangeIntent::BehaviorChange;
    }
    ChangeIntent::SignatureChange
}

/// Edit-obligation tier: A must edit, B should edit, C may be affected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum DependencyTier {
    A,
    B,
    C,
}

impl DependencyTier {
    pub fn as_str(&self) -> &'static str {
        match self {
            DependencyTier::A => "A",
            DependencyTier::B => "B",
            DependencyTier::C => "C",
        }
    }
}

/// Which traversal direction discovered an entity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TraversalDirection {
    Callers,
    Implementors,
    TypeUsers,
    Dependencies,
    Tests,
}

/// Why an entity must change.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ChangeReason {
    /// The user's explicit target (deviation: the guide's enum
    /// omits the primary case, but primaries are in the result set).
    PrimaryTarget,
    DirectCallerUpdate,
    IndirectCallerUpdate(u32),
    ImplementorUpdate,
    TypeUserUpdate,
    TestUpdate,
    SchemaOrmUpdate,
    MigrationRequired,
    /// Forward dependency of a deleted/replaced primary — may be orphaned.
    DependencyReview,
    /// Raw-SQL/query code that may reference an affected table.
    QueryReviewUpdate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SchemaItemType {
    MigrationRequired,
    TableAffected,
    OrmModelUpdate,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SchemaItem {
    pub item_type: SchemaItemType,
    pub description: String,
    pub table_name: Option<String>,
    pub migration_description: Option<String>,
}

/// One entity in the DFPEP result set.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DFPEPEntity {
    pub entity_id: String,
    pub qualified_name: String,
    /// DB `entity_type` text ("Function", "Struct", …); "Migration"
    /// for the synthetic migration-required entry.
    pub entity_type: String,
    pub file_path: PathBuf,
    pub language: Language,
    pub community_id: u32,
    pub community_name: String,
    pub dependency_tier: DependencyTier,
    pub must_edit: bool,
    pub change_reason: ChangeReason,
    pub change_reason_description: String,
    pub topological_position: u32,
    pub parallel_group_id: u32,
    pub depth_from_primary: u32,
    pub leading_edge_type: EdgeType,
    pub leading_edge_confidence: f32,
    pub signature: String,
    /// Carried for the tests-last ordering heuristic (deviation:
    /// the guide's field list omits it).
    pub is_test: bool,
}

/// Complete DFPEP analysis result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DFPEPResult {
    pub primary_entities: Vec<String>,
    /// Ordered by `topological_position`.
    pub dependency_set: Vec<DFPEPEntity>,
    /// Indices into `dependency_set` that can be edited in parallel.
    pub parallel_groups: Vec<Vec<u32>>,
    pub topological_order: Vec<u32>,
    pub cyclic_groups: Vec<Vec<u32>>,
    pub schema_items: Vec<SchemaItem>,
    pub has_cross_community_deps: bool,
    pub community_summary: HashMap<u32, u32>,
    pub estimated_complexity: TaskComplexity,
    pub estimated_token_budget: u32,
    pub dfpep_warnings: Vec<String>,
}

/// Traversal limits, built from `KnowledgeConfig`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DFPEPConfig {
    pub within_community_depth: u32,
    pub across_community_depth: u32,
    pub hub_threshold: u32,
}

impl DFPEPConfig {
    pub fn from_knowledge(k: &agent_core::config::KnowledgeConfig) -> Self {
        Self {
            within_community_depth: k.dfpep_within_community_depth,
            across_community_depth: k.dfpep_across_community_depth,
            hub_threshold: k.dfpep_hub_threshold,
        }
    }
}

impl Default for DFPEPConfig {
    fn default() -> Self {
        Self {
            within_community_depth: 5,
            across_community_depth: 2,
            hub_threshold: 10,
        }
    }
}

/// One primary entity + its resolved intent.
#[derive(Debug, Clone)]
struct Seed {
    entity_id: String,
    intent: ChangeIntent,
}

/// Resolve caller-supplied intents: empty → all `SignatureChange`
/// (conservative), one → broadcast, otherwise zipped with
/// `SignatureChange` fallback for missing entries.
fn resolve_seeds(primary_entity_ids: &[String], intents: &[ChangeIntent]) -> Vec<Seed> {
    primary_entity_ids
        .iter()
        .enumerate()
        .map(|(i, id)| Seed {
            entity_id: id.clone(),
            intent: if intents.is_empty() {
                ChangeIntent::SignatureChange
            } else if intents.len() == 1 {
                intents[0]
            } else {
                intents
                    .get(i)
                    .copied()
                    .unwrap_or(ChangeIntent::SignatureChange)
            },
        })
        .collect()
}

/// Map a DB language string to the `Language` enum (fallback Unknown).
fn language_of(db_value: &str) -> Language {
    match db_value.to_lowercase().as_str() {
        "rust" => Language::Rust,
        "python" => Language::Python,
        "typescript" => Language::TypeScript,
        "javascript" => Language::JavaScript,
        "go" => Language::Go,
        "java" => Language::Java,
        "c" => Language::C,
        "cpp" | "c++" => Language::Cpp,
        "ruby" => Language::Ruby,
        "toml" => Language::Toml,
        "json" => Language::Json,
        "yaml" | "yml" => Language::Yaml,
        "sql" => Language::Sql,
        "html" => Language::Html,
        "css" => Language::Css,
        _ => Language::Unknown,
    }
}

/// Fallback community display name when Louvain naming is absent.
fn community_name_for(conn: &rusqlite::Connection, community_id: u32) -> String {
    if community_id == 0 {
        return "isolated".to_string();
    }
    conn.query_row(
        "SELECT name FROM communities WHERE community_id = ?1",
        [i64::from(community_id)],
        |r| r.get::<_, String>(0),
    )
    .unwrap_or_else(|_| format!("community-{community_id}"))
}

/// Run the DFPEP walk. Serves from `dfpep_cache` when the sorted
/// primary set + intents + `git_commit` match a previous result.
pub fn dfpep_walk(
    conn: &rusqlite::Connection,
    primary_entity_ids: &[String],
    intents: &[ChangeIntent],
    git_commit: &str,
    config: &DFPEPConfig,
) -> Result<DFPEPResult, rusqlite::Error> {
    let seeds = resolve_seeds(primary_entity_ids, intents);
    let (ids_json, intents_json) = cache::cache_key(&seeds);
    if let Some(hit) = cache::get(conn, &ids_json, &intents_json, git_commit)? {
        return Ok(hit);
    }
    let mut warnings: Vec<String> = Vec::new();
    let mut entities = traverse::bfs(conn, &seeds, config, &mut warnings)?;
    let schema_items = schema::integrate(conn, &seeds, &mut entities, &mut warnings)?;
    let primary_community = entities
        .iter()
        .find(|e| e.change_reason == ChangeReason::PrimaryTarget)
        .map_or(0, |e| e.community_id);
    let ord = order::apply_order(conn, &mut entities, primary_community, &mut warnings)?;
    let mut community_summary: HashMap<u32, u32> = HashMap::new();
    for e in &entities {
        *community_summary.entry(e.community_id).or_insert(0) += 1;
    }
    let has_cross_community_deps = entities
        .iter()
        .any(|e| e.community_id != 0 && e.community_id != primary_community);
    let communities: std::collections::HashSet<u32> = entities
        .iter()
        .filter(|e| e.community_id != 0)
        .map(|e| e.community_id)
        .collect();
    let (estimated_complexity, estimated_token_budget) =
        order::complexity_for(entities.len(), communities.len());
    let result = DFPEPResult {
        primary_entities: primary_entity_ids.to_vec(),
        parallel_groups: ord.parallel_groups,
        topological_order: ord.topological_order,
        cyclic_groups: ord.cyclic_groups,
        schema_items,
        has_cross_community_deps,
        community_summary,
        estimated_complexity,
        estimated_token_budget,
        dfpep_warnings: warnings,
        dependency_set: entities,
    };
    cache::put(conn, &ids_json, &intents_json, git_commit, &result)?;
    Ok(result)
}
