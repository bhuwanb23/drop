//! Stub resolution (sub-phase 1.3): turns `unresolved_edges` rows into
//! `entity_edges` via deterministic passes. Principle: resolve what can be
//! resolved unambiguously, skip what needs type inference, never guess.
//!
//! Passes: 1 import context → 2 Implements/Extends (derived) → 3 Imports →
//! 4 Calls → 5 Tests → 6 References (signature scan). Stubs are a permanent
//! store (not cleared), so incremental re-runs re-resolve only changed
//! files plus a retarget sweep for previously-external edges.

use std::collections::{HashMap, HashSet};
use std::str::FromStr;

use agent_core::types::{EdgeType, EntityType, Language};
use rusqlite::{params, Connection};

/// Base weights per edge type (guide table).
pub fn base_weight(edge_type: EdgeType) -> f32 {
    match edge_type {
        EdgeType::Implements | EdgeType::Extends => 2.0,
        EdgeType::Calls => 1.0,
        EdgeType::Imports => 0.8,
        EdgeType::Tests => 0.6,
        EdgeType::References => 0.5,
        EdgeType::Uses | EdgeType::Migrates => 0.5,
    }
}

/// Confidence multipliers by resolution method.
pub mod confidence {
    pub const EXACT_QNAME: f32 = 1.0;
    pub const IMPORT_CONTEXT: f32 = 0.9;
    pub const UNIQUE_UNQUALIFIED: f32 = 0.7;
    pub const WILDCARD: f32 = 0.6;
    pub const NAME_HEURISTIC: f32 = 0.5;
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ResolutionStats {
    pub stubs_processed: u32,
    pub resolved: u32,
    pub external: u32,
    pub ambiguous: u32,
    pub not_found: u32,
    pub edges_by_type: HashMap<EdgeType, u32>,
    pub weight_sum: f64,
}

impl ResolutionStats {
    pub fn avg_weight(&self) -> f64 {
        let total: u32 = self.edges_by_type.values().sum();
        if total == 0 {
            0.0
        } else {
            self.weight_sum / f64::from(total)
        }
    }

    fn record_edge(&mut self, edge_type: EdgeType, weight: f32) {
        *self.edges_by_type.entry(edge_type).or_default() += 1;
        self.weight_sum += f64::from(weight);
    }

    fn merge(&mut self, other: &ResolutionStats) {
        self.stubs_processed += other.stubs_processed;
        self.resolved += other.resolved;
        self.external += other.external;
        self.ambiguous += other.ambiguous;
        self.not_found += other.not_found;
        self.weight_sum += other.weight_sum;
        for (k, v) in &other.edges_by_type {
            *self.edges_by_type.entry(*k).or_default() += v;
        }
    }
}

#[derive(Debug, Clone)]
pub struct EntityRow {
    pub entity_id: String,
    pub name: String,
    pub qualified_name: String,
    pub entity_type: EntityType,
    pub file_path: String,
    pub language: Language,
    pub is_test: bool,
    pub signature: String,
    pub line_start: i64,
    pub git_commit: String,
}

#[derive(Debug, Clone)]
pub struct StubRow {
    pub from_entity_id: Option<String>,
    pub source_module: Option<String>,
    pub target_name: String,
    pub edge_type: EdgeType,
    pub weight: f32,
    pub git_commit: String,
    pub file_path: String,
}

#[derive(Debug, Clone)]
pub struct ResolvedEdge {
    pub from_id: String,
    pub from_qname: String,
    pub to_id: Option<String>,
    pub to_qname: String,
    pub edge_type: EdgeType,
    pub weight: f32,
    pub confidence: f32,
    pub git_commit: String,
}

/// In-memory indexes over `code_entities` for one resolution run.
pub struct EntityIndex {
    pub by_id: HashMap<String, usize>,
    pub by_qname: HashMap<String, usize>,
    pub by_name: HashMap<String, Vec<usize>>,
    pub by_file_name: HashMap<(String, String), Vec<usize>>,
    pub rows: Vec<EntityRow>,
}

impl EntityIndex {
    pub fn load(conn: &Connection) -> Result<Self, rusqlite::Error> {
        let mut stmt = conn.prepare(
            "SELECT entity_id, name, qualified_name, entity_type, file_path, language, is_test, signature, line_start, git_commit \
             FROM code_entities",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, String>(7)?,
                r.get::<_, i64>(8)?,
                r.get::<_, String>(9)?,
            ))
        })?;
        let mut index = Self {
            by_id: HashMap::new(),
            by_qname: HashMap::new(),
            by_name: HashMap::new(),
            by_file_name: HashMap::new(),
            rows: Vec::new(),
        };
        for row in rows {
            let (
                entity_id,
                name,
                qualified_name,
                type_s,
                file_path,
                lang_s,
                is_test,
                signature,
                line_start,
                git_commit,
            ) = row?;
            let Ok(entity_type) = EntityType::from_str(&type_s) else {
                continue;
            };
            let Ok(language) = Language::from_str(&lang_s) else {
                continue;
            };
            let idx = index.rows.len();
            index.by_id.insert(entity_id.clone(), idx);
            index.by_qname.insert(qualified_name.clone(), idx);
            index.by_name.entry(name.clone()).or_default().push(idx);
            index
                .by_file_name
                .entry((file_path.clone(), name.clone()))
                .or_default()
                .push(idx);
            index.rows.push(EntityRow {
                entity_id,
                name,
                qualified_name,
                entity_type,
                file_path,
                language,
                is_test: is_test != 0,
                signature,
                line_start,
                git_commit,
            });
        }
        Ok(index)
    }

    pub fn get(&self, idx: usize) -> &EntityRow {
        &self.rows[idx]
    }
}

pub fn load_stubs(
    conn: &Connection,
    only_files: Option<&[String]>,
) -> Result<Vec<StubRow>, rusqlite::Error> {
    let sql = "SELECT from_entity_id, source_module, target_name, edge_type, weight, git_commit, file_path \
               FROM unresolved_edges";
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, Option<String>>(0)?,
            r.get::<_, Option<String>>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, f64>(4)?,
            r.get::<_, String>(5)?,
            r.get::<_, String>(6)?,
        ))
    })?;
    let mut stubs = Vec::new();
    let file_filter: Option<HashSet<&str>> =
        only_files.map(|fs| fs.iter().map(String::as_str).collect());
    for row in rows {
        let (from_entity_id, source_module, target_name, type_s, weight, git_commit, file_path) =
            row?;
        if let Some(filter) = &file_filter {
            if !filter.contains(file_path.as_str()) {
                continue;
            }
        }
        let Ok(edge_type) = EdgeType::from_str(&type_s) else {
            continue;
        };
        stubs.push(StubRow {
            from_entity_id,
            source_module,
            target_name,
            edge_type,
            weight: weight as f32,
            git_commit,
            file_path,
        });
    }
    Ok(stubs)
}

/// Last path segment of a qualified/Rust/Python/TS name.
pub fn last_segment(name: &str) -> &str {
    let trimmed = name.trim_end_matches(['/', '\\']);
    trimmed
        .rsplit([':', '.', '/'])
        .next()
        .unwrap_or(trimmed)
        .trim_matches(|c: char| !c.is_alphanumeric() && c != '_')
}

/// Rust prelude names: known-external, never resolvable by name alone.
pub const RUST_PRELUDE: &[&str] = &[
    "Option",
    "Result",
    "Vec",
    "String",
    "Box",
    "Rc",
    "Arc",
    "Iterator",
    "IntoIterator",
    "From",
    "Into",
    "ToOwned",
    "Clone",
    "Copy",
    "Send",
    "Sync",
    "Sized",
    "Fn",
    "FnMut",
    "FnOnce",
    "Drop",
    "PartialEq",
    "Eq",
    "PartialOrd",
    "Ord",
    "Hash",
    "Debug",
    "Default",
];

/// External roots that must never match a local entity by suffix alone.
pub fn is_external_root(target: &str) -> bool {
    let first = target.split([':', '.', '/']).next().unwrap_or(target);
    matches!(
        first,
        "std" | "core" | "alloc" | "github" | "com" | "org" | "io" | "net"
    )
}

/// Candidate matches for a raw target name, ordered by confidence tier.
/// Each entry: (entity index, confidence, normalized qname for the edge).
pub fn find_candidates(
    index: &EntityIndex,
    target: &str,
    context_qname: Option<&str>,
    crate_names: &[String],
) -> Vec<(usize, f32)> {
    let mut out: Vec<(usize, f32)> = Vec::new();
    let push = |idx: usize, conf: f32, out: &mut Vec<(usize, f32)>| {
        if !out.iter().any(|(i, _)| *i == idx) {
            out.push((idx, conf));
        }
    };

    // 1. Import-context qualified name (exact).
    if let Some(qname) = context_qname {
        if let Some(&idx) = index.by_qname.get(qname) {
            push(idx, confidence::IMPORT_CONTEXT, &mut out);
        }
    }

    // 2. Exact qualified match, plus crate-prefixed variants.
    let mut variants: Vec<String> = vec![target.to_string()];
    let stripped = target.strip_prefix("crate::").map(str::to_string);
    if let Some(s) = &stripped {
        variants.push(s.clone());
    }
    for crate_name in crate_names {
        let prefix = format!("{crate_name}::");
        if let Some(rest) = target.strip_prefix(&prefix) {
            variants.push(rest.to_string());
        }
        if let Some(s) = &stripped {
            variants.push(format!("{crate_name}::{s}"));
        }
    }
    for variant in &variants {
        if let Some(&idx) = index.by_qname.get(variant) {
            push(idx, confidence::EXACT_QNAME, &mut out);
        }
    }

    // 3. Suffix match on qualified name (unique-ish tiers handled by caller).
    if out.is_empty() {
        let separators = ['.', ':'];
        let trimmed = target.trim_start_matches("crate::");
        for (qname, &idx) in &index.by_qname {
            if separators.iter().any(|sep| {
                qname.ends_with(&format!("{sep}{trimmed}"))
                    || qname.ends_with(&format!("{sep}{target}"))
            }) {
                push(idx, confidence::IMPORT_CONTEXT, &mut out);
            }
        }
    }

    // 4. Bare-name match.
    if out.is_empty() {
        let bare = last_segment(target);
        if let Some(idxs) = index.by_name.get(bare) {
            for &idx in idxs {
                push(idx, confidence::UNIQUE_UNQUALIFIED, &mut out);
            }
        }
    }
    out
}

/// Crate names from `Cargo.toml` `[package] name = "..."` lines under root
/// (best-effort; used only for Rust normalization).
pub fn crate_names(root: &std::path::Path) -> Vec<String> {
    let mut names = Vec::new();
    let (items, _) = crate::walker::walk(root);
    for item in items {
        if item.rel_path.file_name().is_some_and(|n| n == "Cargo.toml") {
            if let Ok(text) = std::fs::read_to_string(root.join(&item.rel_path)) {
                for line in text.lines() {
                    // Stop at the next section header after [package].
                    let t = line.trim();
                    if let Some(rest) = t.strip_prefix("name") {
                        if let Some((_, value)) = rest.split_once('=') {
                            let name = value.trim().trim_matches('"').trim().to_string();
                            if !name.is_empty() {
                                names.push(name);
                            }
                            break;
                        }
                    }
                }
            }
        }
    }
    names.dedup();
    names
}

/// Per-file import context: local name → qualified target (raw), plus
/// Go same-package visibility handled in call scope directly.
pub type ImportContext = HashMap<String, HashMap<String, String>>;

pub fn build_import_context(stubs: &[StubRow]) -> ImportContext {
    let mut ctx: ImportContext = HashMap::new();
    for stub in stubs.iter().filter(|s| s.edge_type == EdgeType::Imports) {
        let local = last_segment(&stub.target_name).to_string();
        if local.is_empty() {
            continue;
        }
        ctx.entry(stub.file_path.clone())
            .or_default()
            .entry(local)
            .or_insert_with(|| stub.target_name.clone());
    }
    ctx
}

/// Write resolved edges in one transaction per chunk, upserting by the
/// UNIQUE(from, to_qname, type) key keeping the maximum weight/confidence.
pub fn write_edges(conn: &mut Connection, edges: &[ResolvedEdge]) -> Result<(), rusqlite::Error> {
    for chunk in edges.chunks(1000) {
        let tx = conn.transaction()?;
        for edge in chunk {
            // Self-edges are only meaningful for recursion (Calls);
            // other types resolving to their own source are
            // bare-name ambiguity artifacts (Phase 1 checklist §3.4).
            if edge.edge_type != EdgeType::Calls
                && edge.to_id.as_deref() == Some(edge.from_id.as_str())
            {
                continue;
            }
            tx.execute(
                "INSERT INTO entity_edges (
                    edge_id, from_entity_id, to_entity_id, from_qualified_name,
                    to_qualified_name, edge_type, weight, confidence, git_commit)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                 ON CONFLICT(from_entity_id, to_qualified_name, edge_type) DO UPDATE SET
                    weight = MAX(weight, excluded.weight),
                    confidence = MAX(confidence, excluded.confidence),
                    to_entity_id = COALESCE(excluded.to_entity_id, entity_edges.to_entity_id)",
                params![
                    uuid::Uuid::new_v4().to_string(),
                    edge.from_id,
                    edge.to_id,
                    edge.from_qname,
                    edge.to_qname,
                    edge.edge_type.to_string(),
                    f64::from(edge.weight),
                    f64::from(edge.confidence),
                    edge.git_commit,
                ],
            )?;
        }
        tx.commit()?;
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn last_segment_parses_all_separators() {
        assert_eq!(last_segment("crate::auth::token::validate"), "validate");
        assert_eq!(last_segment("auth.token.validate"), "validate");
        assert_eq!(last_segment("./auth/token"), "token");
        assert_eq!(last_segment("validate"), "validate");
    }

    #[test]
    fn external_roots_detected() {
        assert!(is_external_root("std::collections::HashMap"));
        assert!(is_external_root("github.com/user/repo/auth"));
        assert!(!is_external_root("crate::auth::token"));
        assert!(!is_external_root("auth.token.validate"));
    }

    #[test]
    fn import_context_maps_local_names() {
        let stubs = vec![
            StubRow {
                from_entity_id: None,
                source_module: Some("src.main".into()),
                target_name: "auth.token.validate".into(),
                edge_type: EdgeType::Imports,
                weight: 1.0,
                git_commit: "c".into(),
                file_path: "main.py".into(),
            },
            StubRow {
                from_entity_id: None,
                source_module: Some("src.main".into()),
                target_name: "validate".into(),
                edge_type: EdgeType::Calls,
                weight: 1.0,
                git_commit: "c".into(),
                file_path: "main.py".into(),
            },
        ];
        let ctx = build_import_context(&stubs);
        assert_eq!(
            ctx["main.py"].get("validate").map(String::as_str),
            Some("auth.token.validate")
        );
    }

    // --- DB-backed pass tests (guide tests 1-6, 10) ---

    #[allow(clippy::too_many_arguments)]
    fn add_entity(
        conn: &Connection,
        id: &str,
        name: &str,
        qname: &str,
        ty: EntityType,
        file: &str,
        lang: Language,
        is_test: bool,
        sig: &str,
    ) {
        conn.execute(
            "INSERT INTO code_entities (entity_id, name, qualified_name, entity_type, file_path, \
             line_start, line_end, language, signature, is_test, indexed_at, git_commit) \
             VALUES (?1, ?2, ?3, ?4, ?5, 1, 2, ?6, ?7, ?8, 0, 'c1')",
            params![
                id,
                name,
                qname,
                ty.to_string(),
                file,
                lang.to_string(),
                sig,
                i64::from(is_test)
            ],
        )
        .unwrap();
    }

    fn add_stub(
        conn: &Connection,
        from: Option<&str>,
        source_module: Option<&str>,
        target: &str,
        ty: EdgeType,
        file: &str,
    ) {
        conn.execute(
            "INSERT INTO unresolved_edges (edge_id, from_entity_id, source_module, target_name, \
             edge_type, weight, git_commit, file_path) VALUES (?1, ?2, ?3, ?4, ?5, 1.0, 'c1', ?6)",
            params![
                uuid::Uuid::new_v4().to_string(),
                from,
                source_module,
                target,
                ty.to_string(),
                file
            ],
        )
        .unwrap();
    }

    fn run(conn: &mut Connection) -> ResolutionStats {
        let index = EntityIndex::load(conn).unwrap();
        let stubs = load_stubs(conn, None).unwrap();
        let ctx = build_import_context(&stubs);
        let (edges, stats) = run_passes(&index, &stubs, &ctx, &[], None);
        write_edges(conn, &edges).unwrap();
        stats
    }

    fn edge_info(
        conn: &Connection,
        from_id: &str,
        to_qname: &str,
        ty: &str,
    ) -> Option<(Option<String>, f64, f64)> {
        conn.query_row(
            "SELECT to_entity_id, weight, confidence FROM entity_edges \
             WHERE from_entity_id = ?1 AND to_qualified_name = ?2 AND edge_type = ?3",
            params![from_id, to_qname, ty],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .ok()
    }

    #[test]
    fn guide1_trait_impl_weight_and_external_trait() {
        let mut conn = agent_core::db::open_in_memory().unwrap();
        add_entity(
            &conn,
            "e-greeter",
            "Greeter",
            "Greeter",
            EntityType::Trait,
            "animals.rs",
            Language::Rust,
            false,
            "trait Greeter",
        );
        add_entity(
            &conn,
            "e-dog",
            "Dog",
            "Dog",
            EntityType::Struct,
            "animals.rs",
            Language::Rust,
            false,
            "struct Dog",
        );
        add_entity(
            &conn,
            "e-dogimpl",
            "Greeter::Dog_impl",
            "Greeter::Dog_impl",
            EntityType::Impl,
            "animals.rs",
            Language::Rust,
            false,
            "impl Greeter for Dog",
        );
        add_entity(
            &conn,
            "e-wallet",
            "Wallet",
            "Wallet",
            EntityType::Struct,
            "animals.rs",
            Language::Rust,
            false,
            "struct Wallet",
        );
        add_entity(
            &conn,
            "e-walletimpl",
            "Display::Wallet_impl",
            "Display::Wallet_impl",
            EntityType::Impl,
            "animals.rs",
            Language::Rust,
            false,
            "impl Display for Wallet",
        );
        run(&mut conn);
        let (to, weight, conf) = edge_info(&conn, "e-dog", "Greeter", "Implements").unwrap();
        assert_eq!(to.as_deref(), Some("e-greeter"));
        assert!((weight - 2.0).abs() < 1e-6, "weight {weight}");
        assert!((conf - 1.0).abs() < 1e-6, "conf {conf}");
        // External trait: NULL edge retained with the raw trait name.
        let (to, _, _) = edge_info(&conn, "e-wallet", "Display", "Implements").unwrap();
        assert_eq!(to, None);
    }

    #[test]
    fn guide1_subclass_extends_signature_scan() {
        let mut conn = agent_core::db::open_in_memory().unwrap();
        add_entity(
            &conn,
            "e-animal",
            "Animal",
            "animals.Animal",
            EntityType::Class,
            "animals.ts",
            Language::TypeScript,
            false,
            "class Animal {",
        );
        add_entity(
            &conn,
            "e-dog",
            "Dog",
            "animals.Dog",
            EntityType::Class,
            "animals.ts",
            Language::TypeScript,
            false,
            "class Dog extends Animal {",
        );
        run(&mut conn);
        let (to, weight, _) = edge_info(&conn, "e-dog", "animals.Animal", "Extends").unwrap();
        assert_eq!(to.as_deref(), Some("e-animal"));
        assert!(weight >= 1.7, "weight {weight}");
    }

    #[test]
    fn scan_inheritance_units() {
        assert_eq!(
            scan_inheritance("class Dog(Animal, Mixin):", Language::Python),
            vec![
                ("Animal".to_string(), EdgeType::Extends),
                ("Mixin".to_string(), EdgeType::Extends),
            ]
        );
        assert_eq!(
            scan_inheritance(
                "class Foo extends Bar implements Baz, Qux {",
                Language::Java
            ),
            vec![
                ("Bar".to_string(), EdgeType::Extends),
                ("Baz".to_string(), EdgeType::Implements),
                ("Qux".to_string(), EdgeType::Implements),
            ]
        );
        assert!(scan_inheritance("struct Foo;", Language::Rust).is_empty());
    }

    #[test]
    fn guide2_cross_file_call_via_use() {
        let mut conn = agent_core::db::open_in_memory().unwrap();
        add_entity(
            &conn,
            "e-validate",
            "validate",
            "token::validate",
            EntityType::Function,
            "src/token.rs",
            Language::Rust,
            false,
            "fn validate(t: &str) -> bool",
        );
        add_entity(
            &conn,
            "e-check",
            "check",
            "auth::check",
            EntityType::Function,
            "src/auth.rs",
            Language::Rust,
            false,
            "fn check()",
        );
        add_stub(
            &conn,
            None,
            Some("auth"),
            "crate::token::validate",
            EdgeType::Imports,
            "src/auth.rs",
        );
        add_stub(
            &conn,
            Some("e-check"),
            None,
            "validate",
            EdgeType::Calls,
            "src/auth.rs",
        );
        run(&mut conn);
        let (to, weight, conf) = edge_info(&conn, "e-check", "token::validate", "Calls").unwrap();
        assert_eq!(to.as_deref(), Some("e-validate"));
        assert!((weight - 0.9).abs() < 1e-6, "weight {weight}");
        assert!((conf - 0.9).abs() < 1e-6, "conf {conf}");
    }

    #[test]
    fn guide3_python_wildcard_and_reexport() {
        let mut conn = agent_core::db::open_in_memory().unwrap();
        add_entity(
            &conn,
            "e-validate",
            "validate",
            "auth.token.validate",
            EntityType::Function,
            "auth/token.py",
            Language::Python,
            false,
            "def validate(token):",
        );
        add_entity(
            &conn,
            "e-main",
            "main",
            "app.main.main",
            EntityType::Function,
            "app/main.py",
            Language::Python,
            false,
            "def main():",
        );
        // Wildcard import stub (from auth.token import *) + bare call.
        add_stub(
            &conn,
            None,
            Some("app.main"),
            "auth.token",
            EdgeType::Imports,
            "app/main.py",
        );
        add_stub(
            &conn,
            Some("e-main"),
            None,
            "validate",
            EdgeType::Calls,
            "app/main.py",
        );
        // Re-export shape (from auth import validate): module.name target.
        add_stub(
            &conn,
            Some("e-main"),
            None,
            "auth.validate",
            EdgeType::Calls,
            "app/main.py",
        );
        let stats = run(&mut conn);
        assert!(edge_info(&conn, "e-main", "auth.token.validate", "Calls").is_some());
        assert_eq!(stats.resolved, 2, "both call shapes resolve: {stats:?}");
    }

    #[test]
    fn guide4_external_hashmap_new_null_edge() {
        let mut conn = agent_core::db::open_in_memory().unwrap();
        add_entity(
            &conn,
            "e-run",
            "run",
            "run",
            EntityType::Function,
            "src/main.rs",
            Language::Rust,
            false,
            "fn run()",
        );
        add_stub(
            &conn,
            Some("e-run"),
            None,
            "HashMap::new",
            EdgeType::Calls,
            "src/main.rs",
        );
        let stats = run(&mut conn);
        let (to, _, conf) = edge_info(&conn, "e-run", "HashMap::new", "Calls").unwrap();
        assert_eq!(to, None);
        assert!((conf - 1.0).abs() < 1e-6);
        assert_eq!(stats.external, 1);
    }

    #[test]
    fn guide5_ambiguous_process_skipped() {
        let mut conn = agent_core::db::open_in_memory().unwrap();
        add_entity(
            &conn,
            "e-pa",
            "process",
            "a::process",
            EntityType::Function,
            "src/a.rs",
            Language::Rust,
            false,
            "fn process()",
        );
        add_entity(
            &conn,
            "e-pb",
            "process",
            "b::process",
            EntityType::Function,
            "src/b.rs",
            Language::Rust,
            false,
            "fn process()",
        );
        add_entity(
            &conn,
            "e-caller",
            "caller",
            "c::caller",
            EntityType::Function,
            "src/c.rs",
            Language::Rust,
            false,
            "fn caller()",
        );
        add_stub(
            &conn,
            Some("e-caller"),
            None,
            "process",
            EdgeType::Calls,
            "src/c.rs",
        );
        let stats = run(&mut conn);
        assert_eq!(stats.ambiguous, 1);
        assert!(edge_info(&conn, "e-caller", "a::process", "Calls").is_none());
        assert!(edge_info(&conn, "e-caller", "b::process", "Calls").is_none());
    }

    #[test]
    fn guide6_test_function_gets_calls_and_tests_edges() {
        let mut conn = agent_core::db::open_in_memory().unwrap();
        add_entity(
            &conn,
            "e-validate",
            "validate",
            "token::validate",
            EntityType::Function,
            "src/token.rs",
            Language::Rust,
            false,
            "fn validate(t: &str) -> bool",
        );
        add_entity(
            &conn,
            "e-test",
            "test_validate_token",
            "tests::test_validate_token",
            EntityType::Function,
            "src/token_tests.rs",
            Language::Rust,
            true,
            "fn test_validate_token()",
        );
        add_stub(
            &conn,
            None,
            Some("tests"),
            "crate::token::validate",
            EdgeType::Imports,
            "src/token_tests.rs",
        );
        add_stub(
            &conn,
            Some("e-test"),
            None,
            "validate",
            EdgeType::Calls,
            "src/token_tests.rs",
        );
        run(&mut conn);
        assert!(edge_info(&conn, "e-test", "token::validate", "Calls").is_some());
        let (_, weight, _) = edge_info(&conn, "e-test", "token::validate", "Tests").unwrap();
        assert!((weight - 0.54).abs() < 1e-6, "tests weight {weight}");
    }

    #[test]
    fn guide10_self_recursive_call_self_edge() {
        let mut conn = agent_core::db::open_in_memory().unwrap();
        add_entity(
            &conn,
            "e-fact",
            "factorial",
            "math::factorial",
            EntityType::Function,
            "src/math.rs",
            Language::Rust,
            false,
            "fn factorial(n: u64) -> u64",
        );
        add_stub(
            &conn,
            Some("e-fact"),
            None,
            "factorial",
            EdgeType::Calls,
            "src/math.rs",
        );
        run(&mut conn);
        let (to, _, _) = edge_info(&conn, "e-fact", "math::factorial", "Calls").unwrap();
        assert_eq!(to.as_deref(), Some("e-fact"));
    }

    /// Guide test 11: exact ResolutionStats counts on a crafted fixture
    /// (2 resolved, 2 external, 1 ambiguous, 1 not-found across 6 stubs).
    #[test]
    fn guide11_exact_stats_counts() {
        let mut conn = agent_core::db::open_in_memory().unwrap();
        add_entity(
            &conn,
            "e1",
            "validate",
            "token::validate",
            EntityType::Function,
            "src/token.rs",
            Language::Rust,
            false,
            "fn validate()",
        );
        add_entity(
            &conn,
            "e2",
            "check",
            "auth::check",
            EntityType::Function,
            "src/auth.rs",
            Language::Rust,
            false,
            "fn check()",
        );
        add_entity(
            &conn,
            "e3",
            "process",
            "a::process",
            EntityType::Function,
            "src/a.rs",
            Language::Rust,
            false,
            "fn process()",
        );
        add_entity(
            &conn,
            "e4",
            "process",
            "b::process",
            EntityType::Function,
            "src/b.rs",
            Language::Rust,
            false,
            "fn process()",
        );
        add_entity(
            &conn,
            "e5",
            "run",
            "main::run",
            EntityType::Function,
            "src/main.rs",
            Language::Rust,
            false,
            "fn run()",
        );
        // 1. Imports resolved via crate:: strip (exact).
        add_stub(
            &conn,
            None,
            Some("auth"),
            "crate::token::validate",
            EdgeType::Imports,
            "src/auth.rs",
        );
        // 2. Calls resolved via import context suffix tier.
        add_stub(
            &conn,
            Some("e2"),
            None,
            "validate",
            EdgeType::Calls,
            "src/auth.rs",
        );
        // 3. Ambiguous bare name (two `process` functions, no import).
        add_stub(
            &conn,
            Some("e5"),
            None,
            "process",
            EdgeType::Calls,
            "src/main.rs",
        );
        // 4. Qualified external call -> NULL edge.
        add_stub(
            &conn,
            Some("e5"),
            None,
            "HashMap::new",
            EdgeType::Calls,
            "src/main.rs",
        );
        // 5. Bare unknown name -> not found, no edge.
        add_stub(
            &conn,
            Some("e5"),
            None,
            "nonexistent_fn",
            EdgeType::Calls,
            "src/main.rs",
        );
        // 6. External import -> NULL edge.
        add_stub(
            &conn,
            None,
            Some("main"),
            "std::collections::HashMap",
            EdgeType::Imports,
            "src/main.rs",
        );

        let stats = run(&mut conn);
        assert_eq!(stats.stubs_processed, 6, "{stats:?}");
        assert_eq!(stats.resolved, 2, "{stats:?}");
        assert_eq!(stats.external, 2, "{stats:?}");
        assert_eq!(stats.ambiguous, 1, "{stats:?}");
        assert_eq!(stats.not_found, 1, "{stats:?}");
        assert_eq!(stats.edges_by_type.get(&EdgeType::Imports), Some(&2));
        assert_eq!(stats.edges_by_type.get(&EdgeType::Calls), Some(&2));
        assert_eq!(stats.edges_by_type.len(), 2, "{stats:?}");
        // weights: 0.8*1.0 + 0.8*1.0 + 1.0*0.9 + 1.0*1.0 = 3.5 over 4 edges.
        assert!((stats.avg_weight() - 0.875).abs() < 1e-6, "{stats:?}");
    }
}

fn source_entity(index: &EntityIndex, stub: &StubRow) -> Option<usize> {
    if let Some(id) = &stub.from_entity_id {
        if let Some(&idx) = index.by_id.get(id) {
            return Some(idx);
        }
    }
    if let Some(module) = &stub.source_module {
        if let Some(&idx) = index.by_qname.get(module.as_str()) {
            return Some(idx);
        }
    }
    // File-scope stub with no Module entity (common for Python/Go/Java):
    // attach to the file's first entity (Module preferred).
    index
        .rows
        .iter()
        .enumerate()
        .filter(|(_, r)| r.file_path == stub.file_path)
        .min_by_key(|(_, r)| (r.entity_type != EntityType::Module, r.line_start))
        .map(|(i, _)| i)
}

#[allow(clippy::too_many_arguments)]
fn make_edge(
    index: &EntityIndex,
    from_idx: usize,
    to: Option<usize>,
    to_qname: String,
    edge_type: EdgeType,
    base: f32,
    conf: f32,
    git_commit: &str,
) -> ResolvedEdge {
    let from = index.get(from_idx).clone();
    ResolvedEdge {
        from_id: from.entity_id.clone(),
        from_qname: from.qualified_name.clone(),
        to_id: to.map(|i| index.get(i).entity_id.clone()),
        to_qname,
        edge_type,
        weight: base * conf,
        confidence: conf,
        git_commit: git_commit.to_string(),
    }
}

/// TS/JS relative specifier -> entities in the target file with the
/// imported name. `target` like `./auth/token` or `../lib/util`.
fn ts_relative_candidates(index: &EntityIndex, stub_file: &str, target: &str) -> Vec<usize> {
    let imported = last_segment(target);
    let base_dir = std::path::Path::new(stub_file)
        .parent()
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .unwrap_or_default();
    let mut parts: Vec<&str> = base_dir
        .split('/')
        .filter(|s| !s.is_empty() && *s != ".")
        .collect();
    for seg in target.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    let joined = parts.join("/");
    let strip_ext = |p: &str| -> String {
        let no_index = p.strip_suffix("/index").unwrap_or(p);
        match no_index.rsplit_once('.') {
            Some((stem, ext)) if ["ts", "tsx", "js", "jsx", "mts", "cts", "mjs"].contains(&ext) => {
                stem.to_string()
            }
            _ => no_index.to_string(),
        }
    };
    let want = strip_ext(&joined);
    index
        .rows
        .iter()
        .enumerate()
        .filter(|(_, r)| strip_ext(&r.file_path) == want && r.name == imported)
        .map(|(i, _)| i)
        .collect()
}

fn normalize_external_qname(target: &str) -> String {
    target.strip_prefix("crate::").unwrap_or(target).to_string()
}

fn pass_imports(
    index: &EntityIndex,
    stubs: &[StubRow],
    ctx: &ImportContext,
    crate_names: &[String],
) -> (Vec<ResolvedEdge>, ResolutionStats) {
    let mut edges = Vec::new();
    let mut stats = ResolutionStats::default();
    for stub in stubs.iter().filter(|s| s.edge_type == EdgeType::Imports) {
        stats.stubs_processed += 1;
        let Some(from_idx) = source_entity(index, stub) else {
            stats.not_found += 1;
            continue;
        };
        let mut cands = find_candidates(index, &stub.target_name, None, crate_names);
        if cands.is_empty()
            && (stub.target_name.starts_with("./") || stub.target_name.starts_with("../"))
        {
            for idx in ts_relative_candidates(index, &stub.file_path, &stub.target_name) {
                cands.push((idx, confidence::IMPORT_CONTEXT));
            }
        }
        let _ = ctx; // import-context form already covered by suffix tiers
        if cands.is_empty() {
            stats.external += 1;
            edges.push(make_edge(
                index,
                from_idx,
                None,
                normalize_external_qname(&stub.target_name),
                EdgeType::Imports,
                base_weight(EdgeType::Imports),
                confidence::EXACT_QNAME,
                &stub.git_commit,
            ));
            continue;
        }
        stats.resolved += 1;
        let split = if cands.len() > 1 { 0.5 } else { 1.0 };
        for (to_idx, conf) in cands {
            let to_qname = index.get(to_idx).qualified_name.clone();
            edges.push(make_edge(
                index,
                from_idx,
                Some(to_idx),
                to_qname,
                EdgeType::Imports,
                base_weight(EdgeType::Imports) * split,
                conf,
                &stub.git_commit,
            ));
        }
    }
    (edges, stats)
}

fn module_prefix(qname: &str) -> &str {
    match qname.rfind([':', '.']) {
        Some(pos) => &qname[..pos],
        None => "",
    }
}

fn pass_calls(
    index: &EntityIndex,
    stubs: &[StubRow],
    ctx: &ImportContext,
    crate_names: &[String],
) -> (Vec<ResolvedEdge>, ResolutionStats) {
    let mut edges = Vec::new();
    let mut stats = ResolutionStats::default();
    for stub in stubs.iter().filter(|s| s.edge_type == EdgeType::Calls) {
        stats.stubs_processed += 1;
        let Some(from_idx) = source_entity(index, stub) else {
            stats.not_found += 1;
            continue;
        };
        let from_row = index.get(from_idx).clone();
        let target = stub.target_name.as_str();
        let bare = last_segment(target);

        // 1. Same-file unique.
        let same_file: Vec<usize> = index
            .by_file_name
            .get(&(stub.file_path.clone(), bare.to_string()))
            .cloned()
            .unwrap_or_default();
        if same_file.len() == 1 {
            stats.resolved += 1;
            edges.push(make_edge(
                index,
                from_idx,
                Some(same_file[0]),
                index.get(same_file[0]).qualified_name.clone(),
                EdgeType::Calls,
                base_weight(EdgeType::Calls),
                confidence::EXACT_QNAME,
                &stub.git_commit,
            ));
            continue;
        }

        // 2. Import context by local name.
        let context_qname = ctx
            .get(&stub.file_path)
            .and_then(|m| m.get(bare))
            .map(String::as_str);
        let mut cands = find_candidates(index, target, context_qname, crate_names);

        // 3. Same-module unique.
        if cands.is_empty() {
            let prefix = module_prefix(&from_row.qualified_name).to_string();
            let same_mod: Vec<usize> = index
                .by_name
                .get(bare)
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .filter(|&i| module_prefix(&index.get(i).qualified_name) == prefix)
                .collect();
            for &i in &same_mod {
                cands.push((i, confidence::UNIQUE_UNQUALIFIED));
            }
        }

        if cands.len() == 1 {
            let (to_idx, conf) = cands[0];
            stats.resolved += 1;
            edges.push(make_edge(
                index,
                from_idx,
                Some(to_idx),
                index.get(to_idx).qualified_name.clone(),
                EdgeType::Calls,
                base_weight(EdgeType::Calls),
                conf,
                &stub.git_commit,
            ));
            continue;
        }
        if cands.len() > 1 {
            // Highest-confidence tier wins only if it is a singleton.
            let best = cands.iter().map(|c| c.1).fold(0.0f32, f32::max);
            let tier: Vec<&(usize, f32)> = cands.iter().filter(|c| c.1 == best).collect();
            if tier.len() == 1 {
                let (to_idx, conf) = *tier[0];
                stats.resolved += 1;
                edges.push(make_edge(
                    index,
                    from_idx,
                    Some(to_idx),
                    index.get(to_idx).qualified_name.clone(),
                    EdgeType::Calls,
                    base_weight(EdgeType::Calls),
                    conf,
                    &stub.git_commit,
                ));
                continue;
            }
            stats.ambiguous += 1;
            continue;
        }

        // No candidates: qualified-looking targets are external; bare
        // unknown names are not found (likely locals/closures - skip).
        if target.contains("::") || target.contains('.') || target.contains('/') {
            stats.external += 1;
            edges.push(make_edge(
                index,
                from_idx,
                None,
                normalize_external_qname(target),
                EdgeType::Calls,
                base_weight(EdgeType::Calls),
                confidence::EXACT_QNAME,
                &stub.git_commit,
            ));
        } else {
            stats.not_found += 1;
        }
    }
    (edges, stats)
}

/// First identifier (allowing `.`/`::` path separators) in `s`.
fn first_ident(s: &str) -> Option<String> {
    let mut out = String::new();
    for c in s.chars() {
        if c.is_alphanumeric() || c == '_' || ((c == '.' || c == ':') && !out.is_empty()) {
            out.push(c);
        } else if out.is_empty() {
            continue;
        } else {
            break;
        }
    }
    let out = out.trim_matches(':').to_string();
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

/// Inheritance targets named in a class/interface signature header:
/// TS/Java `extends X` / `implements A, B`, Python `class X(Base1, Base2)`.
fn scan_inheritance(sig: &str, language: Language) -> Vec<(String, EdgeType)> {
    let mut out = Vec::new();
    if language == Language::Python {
        if let (Some(a), Some(b)) = (sig.find('('), sig.find(')')) {
            if b > a {
                for part in sig[a + 1..b].split(',') {
                    if let Some(name) = first_ident(part) {
                        if name != "object" {
                            out.push((name, EdgeType::Extends));
                        }
                    }
                }
            }
        }
        return out;
    }
    if !matches!(
        language,
        Language::TypeScript | Language::JavaScript | Language::Java
    ) {
        return out;
    }
    if let Some(pos) = sig.find(" extends ") {
        if let Some(name) = first_ident(&sig[pos + 9..]) {
            out.push((name, EdgeType::Extends));
        }
    }
    if let Some(pos) = sig.find(" implements ") {
        let rest = &sig[pos + 12..];
        let rest = rest.split('{').next().unwrap_or(rest);
        for part in rest.split(',') {
            if let Some(name) = first_ident(part) {
                out.push((name, EdgeType::Implements));
            }
        }
    }
    out
}

/// Emit a single inheritance edge: resolve the named target through the
/// import context / qualified / suffix / unique-name tiers. Ambiguous
/// targets are skipped (never write a wrong edge); unresolved targets
/// become external NULL edges retaining the normalized raw name.
#[allow(clippy::too_many_arguments)]
fn push_named_edge(
    edges: &mut Vec<ResolvedEdge>,
    index: &EntityIndex,
    from_idx: usize,
    raw_name: &str,
    edge_type: EdgeType,
    ctx: &ImportContext,
    crate_names: &[String],
) {
    let from_row = index.get(from_idx).clone();
    let context_qname = ctx
        .get(&from_row.file_path)
        .and_then(|m| m.get(last_segment(raw_name)))
        .cloned();
    let cands = find_candidates(index, raw_name, context_qname.as_deref(), crate_names);
    if !cands.is_empty() {
        let best = cands.iter().map(|c| c.1).fold(0.0f32, f32::max);
        let tier: Vec<&(usize, f32)> = cands.iter().filter(|c| c.1 == best).collect();
        if tier.len() == 1 {
            let (to_idx, conf) = *tier[0];
            edges.push(make_edge(
                index,
                from_idx,
                Some(to_idx),
                index.get(to_idx).qualified_name.clone(),
                edge_type,
                base_weight(edge_type),
                conf,
                &from_row.git_commit,
            ));
        }
        return;
    }
    let conf = if raw_name.contains("::") || raw_name.contains('.') {
        confidence::EXACT_QNAME
    } else if context_qname.is_some() {
        confidence::IMPORT_CONTEXT
    } else {
        confidence::UNIQUE_UNQUALIFIED
    };
    edges.push(make_edge(
        index,
        from_idx,
        None,
        normalize_external_qname(raw_name),
        edge_type,
        base_weight(edge_type),
        conf,
        &from_row.git_commit,
    ));
}

/// Pass 2: Implements/Extends, derived resolver-side (no 1.1 extractor
/// edges exist for these types). Sources:
/// - Rust `Impl` entities named `Trait::Type_impl` (1.1 naming): the
///   source is the implemented type entity, the target is the trait.
/// - TS/Java/Python Class/Interface signature headers (`extends`,
///   `implements`, Python bases).
fn pass_implements(
    index: &EntityIndex,
    ctx: &ImportContext,
    crate_names: &[String],
    only_files: Option<&HashSet<String>>,
) -> Vec<ResolvedEdge> {
    let mut edges = Vec::new();
    for (idx, row) in index.rows.iter().enumerate() {
        if only_files.is_some_and(|f| !f.contains(&row.file_path)) {
            continue;
        }
        if row.entity_type == EntityType::Impl {
            let Some((trait_part, impl_part)) = row.name.rsplit_once("::") else {
                continue;
            };
            let Some(type_name) = impl_part.strip_suffix("_impl") else {
                continue;
            };
            let in_file = index
                .by_file_name
                .get(&(row.file_path.clone(), type_name.to_string()));
            let source = in_file
                .and_then(|v| {
                    v.iter().copied().find(|&i| {
                        matches!(
                            index.get(i).entity_type,
                            EntityType::Struct
                                | EntityType::Class
                                | EntityType::Enum
                                | EntityType::Interface
                                | EntityType::Trait
                                | EntityType::TypeAlias
                        )
                    })
                })
                .or_else(|| in_file.and_then(|v| v.first().copied()))
                .or_else(|| {
                    index
                        .by_name
                        .get(type_name)
                        .filter(|v| v.len() == 1)
                        .map(|v| v[0])
                });
            if let Some(src) = source {
                push_named_edge(
                    &mut edges,
                    index,
                    src,
                    trait_part,
                    EdgeType::Implements,
                    ctx,
                    crate_names,
                );
            }
            continue;
        }
        if matches!(row.entity_type, EntityType::Class | EntityType::Interface) {
            for (name, edge_type) in scan_inheritance(&row.signature, row.language) {
                push_named_edge(&mut edges, index, idx, &name, edge_type, ctx, crate_names);
            }
        }
    }
    edges
}

/// Pass 5: Tests edges. (i) Every entity a test resolved a Calls edge to
/// (stubs carry no line order, so no first-call-only restriction).
/// (ii) Name heuristic: the longest non-test entity name appearing as a
/// substring of the test name (`test_validate_token` -> `validate`).
fn pass_tests(
    index: &EntityIndex,
    call_edges: &[ResolvedEdge],
    only_files: Option<&HashSet<String>>,
) -> Vec<ResolvedEdge> {
    let mut edges = Vec::new();
    for edge in call_edges.iter().filter(|e| e.edge_type == EdgeType::Calls) {
        let Some(&from_idx) = index.by_id.get(&edge.from_id) else {
            continue;
        };
        let from = index.get(from_idx);
        if !from.is_test {
            continue;
        }
        if only_files.is_some_and(|f| !f.contains(&from.file_path)) {
            continue;
        }
        edges.push(ResolvedEdge {
            from_id: edge.from_id.clone(),
            from_qname: edge.from_qname.clone(),
            to_id: edge.to_id.clone(),
            to_qname: edge.to_qname.clone(),
            edge_type: EdgeType::Tests,
            weight: base_weight(EdgeType::Tests) * edge.confidence,
            confidence: edge.confidence,
            git_commit: edge.git_commit.clone(),
        });
    }
    for (idx, row) in index.rows.iter().enumerate() {
        if !row.is_test {
            continue;
        }
        if only_files.is_some_and(|f| !f.contains(&row.file_path)) {
            continue;
        }
        let test_lower = row.name.to_lowercase();
        let mut best: Option<(usize, usize)> = None; // (entity idx, name len)
        let mut tied = false;
        for (cand_idx, cand) in index.rows.iter().enumerate() {
            if cand_idx == idx || cand.is_test || cand.name.len() < 3 {
                continue;
            }
            let cand_lower = cand.name.to_lowercase();
            if test_lower.contains(&cand_lower) {
                let len = cand.name.len();
                match best {
                    Some((_, best_len)) if len < best_len => {}
                    Some((_, best_len)) if len == best_len => tied = true,
                    _ => {
                        best = Some((cand_idx, len));
                        tied = false;
                    }
                }
            }
        }
        if tied {
            continue;
        }
        if let Some((cand_idx, _)) = best {
            let to_qname = index.get(cand_idx).qualified_name.clone();
            edges.push(make_edge(
                index,
                idx,
                Some(cand_idx),
                to_qname,
                EdgeType::Tests,
                base_weight(EdgeType::Tests),
                confidence::NAME_HEURISTIC,
                &row.git_commit,
            ));
        }
    }
    edges
}

/// Builtin/prelude type names that must never produce References edges.
const BUILTIN_TYPES: &[&str] = &[
    "String", "Option", "Vec", "Result", "Some", "None", "Ok", "Err", "Box", "Rc", "Arc", "bool",
    "char", "str",
];

/// Pass 6: References edges from Capitalized identifiers in entity
/// signatures (type positions), skipping prelude/builtins and the
/// entity's own name. Unresolved or ambiguous names are skipped (no
/// external NULL rows for references — too noisy). Capped at 32 per entity.
fn pass_references(
    index: &EntityIndex,
    ctx: &ImportContext,
    crate_names: &[String],
    only_files: Option<&HashSet<String>>,
) -> Vec<ResolvedEdge> {
    let mut edges = Vec::new();
    for (idx, row) in index.rows.iter().enumerate() {
        if only_files.is_some_and(|f| !f.contains(&row.file_path)) {
            continue;
        }
        let mut seen: HashSet<String> = HashSet::new();
        let mut names: Vec<String> = Vec::new();
        for token in row
            .signature
            .split(|c: char| !(c.is_alphanumeric() || c == '_'))
        {
            if token.len() < 2 {
                continue;
            }
            let first = token.as_bytes().first().copied().unwrap_or(0);
            if !first.is_ascii_uppercase() {
                continue;
            }
            if token == row.name || RUST_PRELUDE.contains(&token) || BUILTIN_TYPES.contains(&token)
            {
                continue;
            }
            if seen.insert(token.to_string()) {
                names.push(token.to_string());
                if names.len() >= 32 {
                    break;
                }
            }
        }
        for name in &names {
            let same_file: Vec<usize> = index
                .by_file_name
                .get(&(row.file_path.clone(), name.clone()))
                .cloned()
                .unwrap_or_default();
            if same_file.len() == 1 {
                edges.push(make_edge(
                    index,
                    idx,
                    Some(same_file[0]),
                    index.get(same_file[0]).qualified_name.clone(),
                    EdgeType::References,
                    base_weight(EdgeType::References),
                    confidence::EXACT_QNAME,
                    &row.git_commit,
                ));
                continue;
            }
            let context_qname = ctx
                .get(&row.file_path)
                .and_then(|m| m.get(name.as_str()))
                .cloned();
            let cands = find_candidates(index, name, context_qname.as_deref(), crate_names);
            if cands.is_empty() {
                continue;
            }
            let best = cands.iter().map(|c| c.1).fold(0.0f32, f32::max);
            let tier: Vec<&(usize, f32)> = cands.iter().filter(|c| c.1 == best).collect();
            if tier.len() == 1 {
                let (to_idx, conf) = *tier[0];
                edges.push(make_edge(
                    index,
                    idx,
                    Some(to_idx),
                    index.get(to_idx).qualified_name.clone(),
                    EdgeType::References,
                    base_weight(EdgeType::References),
                    conf,
                    &row.git_commit,
                ));
            }
        }
    }
    edges
}

fn run_passes(
    index: &EntityIndex,
    stubs: &[StubRow],
    ctx: &ImportContext,
    crate_names: &[String],
    only_files: Option<&HashSet<String>>,
) -> (Vec<ResolvedEdge>, ResolutionStats) {
    let mut all: Vec<ResolvedEdge> = Vec::new();
    let mut stats = ResolutionStats::default();
    let scoped: Vec<StubRow> = match only_files {
        Some(files) => stubs
            .iter()
            .filter(|s| files.contains(&s.file_path))
            .cloned()
            .collect(),
        None => stubs.to_vec(),
    };
    let (mut edges, s) = pass_imports(index, &scoped, ctx, crate_names);
    stats.merge(&s);
    all.append(&mut edges);
    let (mut edges, s) = pass_calls(index, &scoped, ctx, crate_names);
    stats.merge(&s);
    all.append(&mut edges);

    let call_edges = all.clone();
    all.extend(pass_implements(index, ctx, crate_names, only_files));
    all.extend(pass_tests(index, &call_edges, only_files));
    all.extend(pass_references(index, ctx, crate_names, only_files));
    // Derived passes can re-derive the same edge; keep the strongest copy
    // so stats count each UNIQUE(from, to_qname, type) once.
    let mut deduped: Vec<ResolvedEdge> = Vec::with_capacity(all.len());
    let mut positions: HashMap<(String, String, EdgeType), usize> = HashMap::new();
    for edge in all {
        let key = (edge.from_id.clone(), edge.to_qname.clone(), edge.edge_type);
        match positions.get(&key) {
            Some(&pos) => {
                if edge.weight > deduped[pos].weight {
                    deduped[pos] = edge;
                }
            }
            None => {
                positions.insert(key, deduped.len());
                deduped.push(edge);
            }
        }
    }
    let all = deduped;
    for edge in &all {
        stats.record_edge(edge.edge_type, edge.weight);
    }
    (all, stats)
}

/// Resolve every stub in the database (full reindex path).
pub fn resolve_all(
    conn: &mut Connection,
    root: &std::path::Path,
) -> Result<ResolutionStats, rusqlite::Error> {
    let index = EntityIndex::load(conn)?;
    let stubs = load_stubs(conn, None)?;
    let ctx = build_import_context(&stubs);
    let crates = crate_names(root);
    let (edges, stats) = run_passes(&index, &stubs, &ctx, &crates, None);
    write_edges(conn, &edges)?;
    Ok(stats)
}

/// Resolve stubs for `files` only (incremental path), then retarget
/// previously-external edges whose target now exists.
pub fn resolve_files(
    conn: &mut Connection,
    root: &std::path::Path,
    files: &[String],
) -> Result<ResolutionStats, rusqlite::Error> {
    let index = EntityIndex::load(conn)?;
    let all_stubs = load_stubs(conn, None)?;
    let ctx = build_import_context(&all_stubs);
    let crates = crate_names(root);
    let only: HashSet<String> = files.iter().cloned().collect();
    let (edges, stats) = run_passes(&index, &all_stubs, &ctx, &crates, Some(&only));
    write_edges(conn, &edges)?;
    let qnames: Vec<String> = index
        .rows
        .iter()
        .filter(|r| only.contains(&r.file_path))
        .map(|r| r.qualified_name.clone())
        .collect();
    retarget_external(conn, &qnames)?;
    Ok(stats)
}

/// Point NULL-target edges at entities that now exist (by qualified name).
pub fn retarget_external(
    conn: &Connection,
    qualified_names: &[String],
) -> Result<usize, rusqlite::Error> {
    if qualified_names.is_empty() {
        return Ok(0);
    }
    let placeholders = vec!["?"; qualified_names.len()].join(",");
    let sql = format!(
        "UPDATE entity_edges SET to_entity_id = (
            SELECT entity_id FROM code_entities
            WHERE qualified_name = entity_edges.to_qualified_name LIMIT 1)
         WHERE to_entity_id IS NULL AND to_qualified_name IN ({placeholders})"
    );
    let mut params: Vec<&dyn rusqlite::ToSql> = Vec::with_capacity(qualified_names.len());
    for q in qualified_names {
        params.push(q);
    }
    conn.execute(&sql, params.as_slice())
}

#[derive(Debug, Clone, PartialEq)]
pub struct Coverage {
    pub total_entities: usize,
    pub outgoing_fraction: f64,
    pub incoming_fraction: f64,
    pub largest_component: usize,
}

pub fn compute_coverage(conn: &Connection) -> Result<Coverage, rusqlite::Error> {
    let total: i64 = conn.query_row("SELECT COUNT(*) FROM code_entities", [], |r| r.get(0))?;
    let mut stmt = conn.prepare(
        "SELECT from_entity_id, to_entity_id FROM entity_edges WHERE to_entity_id IS NOT NULL",
    )?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    let mut outgoing: HashSet<String> = HashSet::new();
    let mut incoming: HashSet<String> = HashSet::new();
    let mut adjacency: HashMap<String, Vec<String>> = HashMap::new();
    for row in rows {
        let (from, to) = row?;
        outgoing.insert(from.clone());
        incoming.insert(to.clone());
        adjacency.entry(from.clone()).or_default().push(to.clone());
        adjacency.entry(to).or_default().push(from);
    }
    let total_f = total.max(0) as f64;
    let frac = |set: &HashSet<String>| {
        if total_f == 0.0 {
            0.0
        } else {
            set.len() as f64 / total_f
        }
    };
    // Largest connected component (undirected BFS).
    let mut visited: HashSet<String> = HashSet::new();
    let mut largest = 0usize;
    for start in adjacency.keys() {
        if visited.contains(start) {
            continue;
        }
        let mut stack = vec![start.clone()];
        let mut size = 0usize;
        while let Some(node) = stack.pop() {
            if !visited.insert(node.clone()) {
                continue;
            }
            size += 1;
            if let Some(neighbors) = adjacency.get(&node) {
                for n in neighbors {
                    if !visited.contains(n) {
                        stack.push(n.clone());
                    }
                }
            }
        }
        largest = largest.max(size);
    }
    Ok(Coverage {
        total_entities: total.max(0) as usize,
        outgoing_fraction: frac(&outgoing),
        incoming_fraction: frac(&incoming),
        largest_component: largest,
    })
}
