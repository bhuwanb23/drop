//! C / C++ extractor (one impl, C++ flag on).
//!
//! C signatures come from the type-specifier + declarator text before the
//! body. C++ adds classes, namespaces, templates (parameters prepended to
//! the signature), `::`-scoped methods, and gtest `TEST`/`TEST_F` macros
//! synthesized as test Functions named `Suite.Name`.
//!
//! File-scope variable heuristic (documented): a plain `declaration` at
//! translation-unit level becomes `Static` when it carries a `static`
//! storage-class specifier, otherwise `Const`. Function prototypes are
//! excluded (their declarator is a `function_declarator`).

use std::path::Path;

use agent_core::types::EntityType;
use tree_sitter::Node;

use super::{field_text, node_text, signature_until_body, ExtractCtx, LanguageExtractor};

pub struct CExtractor {
    pub cpp: bool,
}

impl CExtractor {
    pub fn c() -> Self {
        Self { cpp: false }
    }
    pub fn cpp() -> Self {
        Self { cpp: true }
    }
}

/// Leftmost identifier of a declarator subtree (unwraps pointer/array/
/// function/parenthesized declarators).
fn declarator_name(node: &Node<'_>, src: &str) -> Option<String> {
    match node.kind() {
        "identifier" | "type_identifier" | "field_identifier" => {
            let t = node_text(node, src).trim().to_string();
            (!t.is_empty()).then_some(t)
        }
        "qualified_identifier" => {
            // Last `::` segment is the plain name.
            let t = node_text(node, src);
            let last = t.rsplit("::").next().unwrap_or(t).trim().to_string();
            (!last.is_empty()).then_some(last)
        }
        _ => {
            let inner = node.child_by_field_name("declarator")?;
            declarator_name(&inner, src)
        }
    }
}

fn contains_qualified(node: &Node<'_>) -> Option<String> {
    if node.kind() == "qualified_identifier" {
        return Some(node.id().to_string()); // marker only, replaced by caller
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if child.kind() == "qualified_identifier" {
            return Some(child.id().to_string());
        }
        if let Some(found) = contains_qualified(&child) {
            return Some(found);
        }
    }
    None
}

fn qualified_text<'a>(node: &Node<'_>, src: &'a str) -> Option<&'a str> {
    if node.kind() == "qualified_identifier" {
        return Some(node_text(node, src));
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if child.kind() == "qualified_identifier" {
            return Some(node_text(&child, src));
        }
        if let Some(found) = qualified_text(&child, src) {
            return Some(found);
        }
    }
    None
}

fn has_storage_static(node: &Node<'_>, src: &str) -> bool {
    let mut cursor = node.walk();
    let found = node.children(&mut cursor).any(|c| {
        c.kind() == "storage_class_specifier"
            && node_text(&c, src).split_whitespace().any(|w| w == "static")
    });
    found
}

fn is_top_level_declaration(node: &Node<'_>) -> bool {
    node.parent()
        .is_some_and(|p| p.kind() == "translation_unit")
}

/// gtest macro call `TEST(Suite, Name)` / `TEST_F(Fixture, Name)`.
fn test_macro_call<'a>(node: &Node<'a>, _src: &str) -> Option<Node<'a>> {
    if node.kind() != "call_expression" {
        return None;
    }
    let func = node.child_by_field_name("function")?;
    if func.kind() == "identifier" {
        // Caller compares text; kind check here avoids `src` plumbing dupes.
        return Some(func);
    }
    None
}

fn macro_name(node: &Node<'_>, src: &str) -> Option<String> {
    let func = test_macro_call(node, src)?;
    let name = node_text(&func, src).trim();
    (name == "TEST" || name == "TEST_F").then(|| name.to_string())
}

fn test_macro_entity_name(node: &Node<'_>, src: &str) -> Option<String> {
    let args = node.child_by_field_name("arguments")?;
    let mut cursor = args.walk();
    let parts: Vec<String> = args
        .named_children(&mut cursor)
        .map(|c| node_text(&c, src).trim().to_string())
        .filter(|t| !t.is_empty())
        .collect();
    if parts.len() >= 2 {
        Some(format!("{}.{}", parts[0], parts[1]))
    } else {
        None
    }
}

/// `TEST(Suite, Name) { ... }` parses as a function_definition whose
/// declarator identifier is TEST/TEST_F and whose parameter list holds the
/// suite/name types. Returns `Suite.Name` when so.
fn test_macro_function_name(node: &Node<'_>, src: &str) -> Option<String> {
    if node.kind() != "function_definition" {
        return None;
    }
    let declarator = node.child_by_field_name("declarator")?;
    if declarator.kind() != "function_declarator" {
        return None;
    }
    let inner = declarator.child_by_field_name("declarator")?;
    if inner.kind() != "identifier" {
        return None;
    }
    let macro_id = node_text(&inner, src).trim();
    if macro_id != "TEST" && macro_id != "TEST_F" {
        return None;
    }
    let params = declarator.child_by_field_name("parameters")?;
    let mut cursor = params.walk();
    let parts: Vec<String> = params
        .named_children(&mut cursor)
        .filter_map(|p| p.child_by_field_name("type"))
        .map(|t| node_text(&t, src).trim().to_string())
        .filter(|t| !t.is_empty())
        .collect();
    (parts.len() >= 2).then(|| format!("{}.{}", parts[0], parts[1]))
}

impl LanguageExtractor for CExtractor {
    fn separator(&self) -> &'static str {
        "::"
    }

    fn root_segment(&self, _root: &Node<'_>, _src: &str, path: &Path) -> Option<String> {
        if self.cpp {
            None
        } else {
            // C: qualified names are rooted at the path as given.
            let p = path.to_string_lossy().replace('\\', "/");
            (!p.is_empty()).then_some(p)
        }
    }

    fn file_module_name(&self, path: &Path) -> String {
        path.to_string_lossy().replace('\\', "/")
    }

    fn file_is_test(&self, path: &Path) -> bool {
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            return false;
        };
        stem.starts_with("test_") || stem.ends_with("_test")
    }

    fn entity_kind(&self, node: &Node<'_>) -> Option<EntityType> {
        match node.kind() {
            "function_definition" => {
                if self.cpp {
                    let declarator = node.child_by_field_name("declarator");
                    let scoped = declarator
                        .as_ref()
                        .is_some_and(|d| contains_qualified(d).is_some());
                    let in_class = node
                        .parent()
                        .is_some_and(|p| p.kind() == "field_declaration_list");
                    if scoped || in_class {
                        return Some(EntityType::Method);
                    }
                }
                Some(EntityType::Function)
            }
            "struct_specifier" => Some(EntityType::Struct),
            "enum_specifier" => Some(EntityType::Enum),
            "type_definition" => Some(EntityType::TypeAlias),
            "class_specifier" if self.cpp => Some(EntityType::Class),
            "namespace_definition" if self.cpp => Some(EntityType::Module),
            "declaration" if is_top_level_declaration(node) => {
                // children kinds only (no src): storage_class_specifier => Static
                let mut cursor = node.walk();
                let is_static = node
                    .children(&mut cursor)
                    .any(|c| c.kind() == "storage_class_specifier");
                Some(if is_static {
                    EntityType::Static
                } else {
                    EntityType::Const
                })
            }
            "call_expression" if self.cpp => {
                // Standalone gtest macro (not nested in a function_definition
                // declarator, which claims it below).
                let parent_kind = node.parent().map(|p| p.kind().to_string());
                if parent_kind.as_deref() == Some("function_definition") {
                    return None;
                }
                // Name check needs src; defer to entity_name returning None
                // for non-TEST calls, which makes the walker skip the entity.
                Some(EntityType::Function)
            }
            _ => None,
        }
    }

    fn entity_name(&self, node: &Node<'_>, src: &str) -> Option<String> {
        match node.kind() {
            "call_expression" => {
                macro_name(node, src)?;
                test_macro_entity_name(node, src)
            }
            "function_definition" => {
                if self.cpp {
                    if let Some(name) = test_macro_function_name(node, src) {
                        return Some(name);
                    }
                }
                let declarator = node.child_by_field_name("declarator")?;
                declarator_name(&declarator, src)
            }
            "declaration" => {
                let declarator = node.child_by_field_name("declarator")?;
                if declarator.kind() == "function_declarator" {
                    return None; // prototype, not a variable
                }
                declarator_name(&declarator, src)
            }
            "type_definition" => {
                let declarator = node.child_by_field_name("declarator")?;
                declarator_name(&declarator, src)
            }
            _ => field_text(node, "name", src),
        }
    }

    fn segment_name(&self, node: &Node<'_>, src: &str, name: &str) -> String {
        if node.kind() == "function_definition" {
            if let Some(declarator) = node.child_by_field_name("declarator") {
                if let Some(q) = qualified_text(&declarator, src) {
                    let q = q.trim();
                    if !q.is_empty() {
                        return q.to_string();
                    }
                }
            }
        }
        name.to_string()
    }

    fn signature(&self, node: &Node<'_>, src: &str) -> String {
        let base = match node.kind() {
            "call_expression" => {
                let text = node_text(node, src);
                text.lines().next().unwrap_or(text).trim().to_string()
            }
            "declaration" | "type_definition" => {
                let text = node_text(node, src);
                let cut = text.find('{').map_or(text.len(), |i| i);
                text[..cut].trim().trim_end_matches(';').trim().to_string()
            }
            _ => signature_until_body(node, src),
        };
        if self.cpp {
            if let Some(parent) = node.parent() {
                if parent.kind() == "template_declaration" {
                    if let Some(params) = parent.child_by_field_name("parameters") {
                        let p = node_text(&params, src).trim();
                        if !p.is_empty() {
                            return format!("template{p} {base}");
                        }
                    }
                }
            }
        }
        base
    }

    fn is_public(&self, node: &Node<'_>, src: &str) -> bool {
        !has_storage_static(node, src)
    }

    fn is_test(&self, node: &Node<'_>, ctx: &ExtractCtx<'_>, src: &str) -> bool {
        match node.kind() {
            "call_expression" => macro_name(node, src).is_some(),
            "function_definition" => {
                if self.cpp && test_macro_function_name(node, src).is_some() {
                    return true;
                }
                match self.entity_name(node, src) {
                    Some(name) => name.starts_with("test_") || name.starts_with("Test"),
                    None => false,
                }
            }
            _ => {
                let _ = ctx;
                false
            }
        }
    }

    fn import_target(&self, node: &Node<'_>, src: &str) -> Option<String> {
        if node.kind() != "preproc_include" {
            return None;
        }
        let path_node = node.child_by_field_name("path")?;
        let t = node_text(&path_node, src).trim().to_string();
        (!t.is_empty()).then_some(t)
    }

    fn call_target(&self, node: &Node<'_>, src: &str) -> Option<String> {
        if node.kind() != "call_expression" {
            return None;
        }
        if self.cpp && macro_name(node, src).is_some() {
            return None;
        }
        let func = node.child_by_field_name("function")?;
        match func.kind() {
            "identifier" | "qualified_identifier" | "field_expression" => {
                let t = node_text(&func, src).trim().to_string();
                (!t.is_empty()).then_some(t)
            }
            _ => None,
        }
    }
}
