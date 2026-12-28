//! Shared extraction core for the tree-sitter language extractors (1.1).
//!
//! One generic DFS walker drives every language: it maintains the
//! qualified-name context stack and the enclosing-entity stack, records
//! `ERROR`/`MISSING` subtrees as skipped, and asks the per-language
//! [`LanguageExtractor`] trait object only for language facts (node kind,
//! name, signature, test/public detection, import/call targets).

use std::collections::HashMap;
use std::path::Path;

use agent_core::types::{CodeEntity, EdgeType, EntityId, EntityType, Language};
use chrono::{DateTime, Utc};
use sha2::{Digest, Sha256};
use tree_sitter::Node;

use crate::parser::ParserKind;

pub mod c;
pub mod go;
pub mod java;
pub mod python;
pub mod ruby;
pub mod rust;
pub mod typescript;

/// Inputs the caller supplies so parsing stays pure (no IO, DB, or clock).
#[derive(Debug, Clone)]
pub struct ParseContext {
    pub git_commit: String,
    pub indexed_at: DateTime<Utc>,
}

/// Where an unresolved edge originates: inside a parsed entity, or at file
/// scope (top-level imports), identified by its qualified module name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EdgeSource {
    Entity(EntityId),
    FileModule(String),
}

/// An import/call whose target has no entity yet. Resolution to
/// `EntityEdge` rows happens in sub-phase 1.3.
#[derive(Debug, Clone, PartialEq)]
pub struct UnresolvedEdge {
    pub source: EdgeSource,
    pub target_name: String,
    pub edge_type: EdgeType,
    pub weight: f32,
}

/// Everything one `parse_file` call produces.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ExtractionOutcome {
    pub entities: Vec<CodeEntity>,
    pub edges: Vec<UnresolvedEdge>,
}

/// Files larger than this are skipped (empty outcome).
pub const MAX_SOURCE_BYTES: usize = 10 * 1024 * 1024;
/// Signatures are bounded to this many characters (word-boundary ellipsis).
pub const MAX_SIGNATURE_CHARS: usize = 500;

/// Per-file facts handed to extractor hooks.
#[derive(Debug, Clone, Copy)]
pub struct ExtractCtx<'a> {
    pub path: &'a Path,
    pub language: Language,
    pub file_is_test: bool,
}

/// Language-specific facts the generic walker needs. Defaults are inert so a
/// new language only overrides what it actually distinguishes.
pub trait LanguageExtractor {
    /// Separator between qualified-name segments (`::`, `.`, ...).
    fn separator(&self) -> &'static str;
    /// Leading qualified-name segment (Python module, Go package, Java
    /// package, ...); `None` for languages rooted at the file itself.
    fn root_segment(&self, _root: &Node<'_>, _src: &str, _path: &Path) -> Option<String> {
        None
    }
    /// Name identifying the file module for file-scope edges when there is
    /// no root segment (defaults to the file stem).
    fn file_module_name(&self, path: &Path) -> String {
        path.file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_string()
    }
    /// File-path convention marking every entity in the file as a test.
    fn file_is_test(&self, _path: &Path) -> bool {
        false
    }
    /// Entity type for a definition node, if this node is a definition.
    fn entity_kind(&self, _node: &Node<'_>) -> Option<EntityType> {
        None
    }
    /// Display name of the entity a definition node introduces.
    fn entity_name(&self, _node: &Node<'_>, _src: &str) -> Option<String> {
        None
    }
    /// Qualified-name segment contributed by this entity. Defaults to the
    /// plain name; Go methods (`RecvType.Name`) and C++ out-of-line methods
    /// (`Class::name`) override it while keeping `name` simple.
    fn segment_name(&self, _node: &Node<'_>, _src: &str, name: &str) -> String {
        name.to_string()
    }
    /// Signature text (bounded by the caller via [`bound_signature`]).
    fn signature(&self, node: &Node<'_>, src: &str) -> String {
        node_text(node, src).to_string()
    }
    fn is_public(&self, _node: &Node<'_>, _src: &str) -> bool {
        true
    }
    fn is_test(&self, _node: &Node<'_>, _ctx: &ExtractCtx<'_>, _src: &str) -> bool {
        false
    }
    /// True when this entity opens a test context for its children
    /// (e.g. a Rust `mod tests`, a Python `Test*` class).
    fn test_context(&self, _node: &Node<'_>, _kind: EntityType, _name: &str, _src: &str) -> bool {
        false
    }
    fn doc_comment(&self, _node: &Node<'_>, _src: &str) -> Option<String> {
        None
    }
    /// Import target name when this node is an import construct.
    fn import_target(&self, _node: &Node<'_>, _src: &str) -> Option<String> {
        None
    }
    /// Called-name text when this node is a direct call.
    fn call_target(&self, _node: &Node<'_>, _src: &str) -> Option<String> {
        None
    }
}

/// Oversized or likely-binary inputs are rejected before parsing.
pub fn is_plausible_source(source: &[u8]) -> bool {
    if source.len() > MAX_SOURCE_BYTES {
        return false;
    }
    if source.contains(&0) {
        return false;
    }
    let suspicious = source.iter().filter(|b| (0x80..=0x9F).contains(*b)).count();
    suspicious * 10 <= source.len() * 3
}

/// Collapse whitespace and bound to [`MAX_SIGNATURE_CHARS`] chars, cutting at
/// a word boundary with a trailing ellipsis when truncated.
pub fn bound_signature(s: &str) -> String {
    let normalized = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if normalized.chars().count() <= MAX_SIGNATURE_CHARS {
        return normalized;
    }
    let budget = MAX_SIGNATURE_CHARS - 3;
    let mut out: String = normalized.chars().take(budget).collect();
    if let Some(idx) = out.rfind(' ') {
        out.truncate(idx);
    }
    out.push_str("...");
    out
}

/// SHA-256 hex of the trimmed, LF-normalized node text.
pub fn body_hash(text: &str) -> String {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let digest = Sha256::digest(normalized.trim().as_bytes());
    format!("{digest:x}")
}

/// Source text of `node` within the lossy source string.
pub fn node_text<'a>(node: &Node<'_>, src: &'a str) -> &'a str {
    &src[node.start_byte()..node.end_byte()]
}

/// Text of a named field, if present and non-empty.
pub fn field_text(node: &Node<'_>, field: &str, src: &str) -> Option<String> {
    let child = node.child_by_field_name(field)?;
    let text = node_text(&child, src).trim().to_string();
    (!text.is_empty()).then_some(text)
}

/// Signature slice from node start up to (excluding) the `body` field;
/// falls back to the whole node when there is no body field.
pub fn signature_until_body(node: &Node<'_>, src: &str) -> String {
    let end = node
        .child_by_field_name("body")
        .map_or_else(|| node.end_byte(), |b| b.start_byte());
    src[node.start_byte()..end].to_string()
}

/// Texts of preceding *named* siblings whose kind is in `kinds`, in order.
pub fn prev_sibling_texts(node: &Node<'_>, src: &str, kinds: &[&str]) -> Vec<String> {
    let Some(parent) = node.parent() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut cursor = parent.walk();
    for child in parent.named_children(&mut cursor) {
        if child.id() == node.id() {
            break;
        }
        if kinds.contains(&child.kind()) {
            out.push(node_text(&child, src).to_string());
        }
    }
    out
}

/// Dispatch to the extractor for `kind` and walk the tree.
pub fn extract(
    kind: ParserKind,
    language: Language,
    path: &Path,
    src: &str,
    root: Node<'_>,
    ctx: &ParseContext,
) -> ExtractionOutcome {
    let extractor: Box<dyn LanguageExtractor> = match kind {
        ParserKind::Rust => Box::new(rust::RustExtractor),
        ParserKind::Python => Box::new(python::PythonExtractor),
        ParserKind::TypeScript => Box::new(typescript::TypeScriptExtractor::typescript()),
        ParserKind::Tsx => Box::new(typescript::TypeScriptExtractor::tsx()),
        ParserKind::JavaScript => Box::new(typescript::TypeScriptExtractor::javascript()),
        ParserKind::Go => Box::new(go::GoExtractor),
        ParserKind::Java => Box::new(java::JavaExtractor),
        ParserKind::C => Box::new(c::CExtractor::c()),
        ParserKind::Cpp => Box::new(c::CExtractor::cpp()),
        ParserKind::Ruby => Box::new(ruby::RubyExtractor),
    };
    let file_is_test = extractor.file_is_test(path);
    let root_segment = extractor.root_segment(&root, src, path);
    let mut walker = Walker {
        extractor: extractor.as_ref(),
        path,
        language,
        src,
        ctx,
        file_is_test,
        root_segment,
        segments: Vec::new(),
        entity_stack: Vec::new(),
        test_depth: 0,
        entities: Vec::new(),
        edges: Vec::new(),
        by_range: HashMap::new(),
        qname_counts: HashMap::new(),
    };
    walker.visit(root);
    ExtractionOutcome {
        entities: walker.entities,
        edges: walker.edges,
    }
}

/// UUIDv5 namespace for deterministic code-entity IDs
/// (Phase 1 checklist §2.6: identical IDs across rebuilds).
const ENTITY_ID_NAMESPACE: uuid::Uuid =
    uuid::Uuid::from_u128(0x6ba7_b811_9dad_11d1_80b4_00c0_4fd4_30c8);

struct Walker<'a> {
    extractor: &'a dyn LanguageExtractor,
    path: &'a Path,
    language: Language,
    src: &'a str,
    ctx: &'a ParseContext,
    file_is_test: bool,
    root_segment: Option<String>,
    segments: Vec<String>,
    entity_stack: Vec<EntityId>,
    test_depth: usize,
    entities: Vec<CodeEntity>,
    edges: Vec<UnresolvedEdge>,
    by_range: HashMap<(usize, usize), usize>,
    qname_counts: HashMap<String, u32>,
}

impl Walker<'_> {
    fn qualified(&self, name: &str) -> String {
        let mut parts: Vec<&str> = Vec::new();
        if let Some(root) = &self.root_segment {
            parts.push(root);
        }
        parts.extend(self.segments.iter().map(String::as_str));
        parts.push(name);
        parts.join(self.extractor.separator())
    }

    fn file_module(&self) -> String {
        if !self.segments.is_empty() || self.root_segment.is_some() {
            let mut parts: Vec<String> = Vec::new();
            if let Some(root) = &self.root_segment {
                parts.push(root.clone());
            }
            parts.extend(self.segments.iter().cloned());
            parts.join(self.extractor.separator())
        } else {
            self.extractor.file_module_name(self.path)
        }
    }

    fn edge_source(&self) -> EdgeSource {
        match self.entity_stack.last() {
            Some(id) => EdgeSource::Entity(*id),
            None => EdgeSource::FileModule(self.file_module()),
        }
    }

    fn visit(&mut self, node: Node<'_>) {
        if node.is_missing() || node.kind() == "ERROR" {
            return;
        }
        if let Some(kind) = self.extractor.entity_kind(&node) {
            if let Some(name) = self.extractor.entity_name(&node, self.src) {
                self.visit_entity(node, kind, name);
                return;
            }
        }
        if let Some(target) = self.extractor.import_target(&node, self.src) {
            self.edges.push(UnresolvedEdge {
                source: self.edge_source(),
                target_name: target,
                edge_type: EdgeType::Imports,
                weight: 1.0,
            });
        } else if let Some(target) = self.extractor.call_target(&node, self.src) {
            self.edges.push(UnresolvedEdge {
                source: self.edge_source(),
                target_name: target,
                edge_type: EdgeType::Calls,
                weight: 1.0,
            });
        }
        self.visit_children(node);
    }

    fn visit_entity(&mut self, node: Node<'_>, kind: EntityType, name: String) {
        let ctx = ExtractCtx {
            path: self.path,
            language: self.language,
            file_is_test: self.file_is_test,
        };
        let is_test = self.file_is_test
            || self.test_depth > 0
            || self.extractor.is_test(&node, &ctx, self.src);
        let segment = self.extractor.segment_name(&node, self.src, &name);
        let qualified_name = self.qualified(&segment);
        // Deterministic entity_id (Phase 1 checklist §2.6): stable
        // across rebuilds of unchanged source and independent of
        // line shifts; the per-file occurrence index disambiguates
        // same-qname duplicates (e.g. #[cfg] variants).
        let occurrence = {
            let slot = self.qname_counts.entry(qualified_name.clone()).or_insert(0);
            let n = *slot;
            *slot += 1;
            n
        };
        let entity_id = EntityId::from(uuid::Uuid::new_v5(
            &ENTITY_ID_NAMESPACE,
            format!(
                "{}\u{0}{qualified_name}\u{0}{occurrence}",
                self.path.display()
            )
            .as_bytes(),
        ));
        let entity = CodeEntity {
            entity_id,
            qualified_name,
            name: name.clone(),
            entity_type: kind,
            file_path: self.path.to_path_buf(),
            line_start: node.start_position().row as u32 + 1,
            line_end: node.end_position().row as u32 + 1,
            language: self.language,
            signature: bound_signature(&self.extractor.signature(&node, self.src)),
            body: None,
            body_hash: body_hash(node_text(&node, self.src)),
            community_id: None,
            is_test,
            is_derived: false,
            is_public: self.extractor.is_public(&node, self.src),
            doc_comment: self.extractor.doc_comment(&node, self.src),
            indexed_at: self.ctx.indexed_at,
            git_commit: self.ctx.git_commit.clone(),
        };
        let id = entity.entity_id;
        let idx = self.entities.len();
        self.by_range
            .insert((node.start_byte(), node.end_byte()), idx);
        self.entities.push(entity);

        let opens_test = self.extractor.test_context(&node, kind, &name, self.src) || is_test;
        let pushed = is_container(kind);
        if pushed {
            self.segments.push(segment);
            self.entity_stack.push(id);
        }
        if opens_test {
            self.test_depth += 1;
        }
        self.visit_children(node);
        if opens_test {
            self.test_depth -= 1;
        }
        if pushed {
            self.segments.pop();
            self.entity_stack.pop();
        }
    }

    fn visit_children(&mut self, node: Node<'_>) {
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            self.visit(child);
        }
    }
}

/// Whether entities of this kind can contain other entities (and thus push a
/// qualified-name segment). Leaf kinds never contain definitions.
fn is_container(kind: EntityType) -> bool {
    !matches!(
        kind,
        EntityType::Const
            | EntityType::Static
            | EntityType::TypeAlias
            | EntityType::Property
            | EntityType::Constructor
            | EntityType::Macro
    )
}
