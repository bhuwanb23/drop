//! Python extractor.
//!
//! Qualified names are rooted at the dotted module path derived from the
//! file path (`src/auth/token.py` → `src.auth.token`, `__init__.py` → its
//! package). `decorated_definition` is unwrapped: the inner definition is
//! the entity, and its decorators feed test detection.

use std::path::Path;

use agent_core::types::EntityType;
use tree_sitter::Node;

use super::{
    field_text, node_text, prev_sibling_texts, signature_until_body, ExtractCtx, LanguageExtractor,
};

pub struct PythonExtractor;

/// Dotted module name from a relative file path.
pub fn module_name(path: &Path) -> String {
    let mut parts: Vec<String> = Vec::new();
    let parent = path.parent();
    if let Some(p) = parent {
        for comp in p.components() {
            if let Some(s) = comp.as_os_str().to_str() {
                if s != "." && s != "/" && s != "\\" {
                    parts.push(s.replace('\\', "."));
                }
            }
        }
    }
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_string();
    if stem != "__init__" && !stem.is_empty() {
        parts.push(stem);
    }
    let joined = parts.join(".");
    joined.trim_matches('.').to_string()
}

impl LanguageExtractor for PythonExtractor {
    fn separator(&self) -> &'static str {
        "."
    }

    fn root_segment(&self, _root: &Node<'_>, _src: &str, path: &Path) -> Option<String> {
        let m = module_name(path);
        (!m.is_empty()).then_some(m)
    }

    fn file_module_name(&self, path: &Path) -> String {
        module_name(path)
    }

    fn entity_kind(&self, node: &Node<'_>) -> Option<EntityType> {
        Some(match node.kind() {
            "function_definition" => EntityType::Function,
            "class_definition" => EntityType::Class,
            _ => return None,
        })
    }

    fn entity_name(&self, node: &Node<'_>, src: &str) -> Option<String> {
        field_text(node, "name", src)
    }

    fn signature(&self, node: &Node<'_>, src: &str) -> String {
        // Bytes start..body start, trimmed: ends at the `:` header. A
        // same-line comment after the colon rides along in that slice
        // (the body block starts at the first statement), so cut at the
        // first ` #` outside quotes.
        let raw = signature_until_body(node, src);
        let mut in_single = false;
        let mut in_double = false;
        let bytes: Vec<char> = raw.chars().collect();
        for i in 0..bytes.len() {
            match bytes[i] {
                '\'' if !in_double => in_single = !in_single,
                '"' if !in_single => in_double = !in_double,
                '#' if !in_single && !in_double && (i == 0 || bytes[i - 1].is_whitespace()) => {
                    return bytes[..i].iter().collect::<String>().trim_end().to_string();
                }
                _ => {}
            }
        }
        raw
    }

    fn is_public(&self, node: &Node<'_>, src: &str) -> bool {
        match field_text(node, "name", src) {
            Some(name) => !name.starts_with('_'),
            None => true,
        }
    }

    fn is_test(&self, node: &Node<'_>, _ctx: &ExtractCtx<'_>, src: &str) -> bool {
        if node.kind() != "function_definition" {
            return false;
        }
        if let Some(name) = field_text(node, "name", src) {
            if name == "test" || name.starts_with("test_") {
                return true;
            }
        }
        // Decorators arrive either on a wrapping decorated_definition
        // (handled by prev siblings of the wrapper — see below) or, when the
        // walker reaches the inner function, on the parent.
        let decorator_sources: Vec<String> = match node.parent() {
            Some(p) if p.kind() == "decorated_definition" => {
                prev_sibling_texts(&p, src, &["decorator"])
                    .into_iter()
                    .chain(
                        p.named_children(&mut p.walk())
                            .filter(|c| c.kind() == "decorator")
                            .map(|c| node_text(&c, src).to_string()),
                    )
                    .collect()
            }
            _ => prev_sibling_texts(node, src, &["decorator"]),
        };
        decorator_sources
            .iter()
            .filter_map(|d| d.strip_prefix('@'))
            .any(|d| d.trim_start().starts_with("pytest.mark"))
    }

    fn test_context(&self, _node: &Node<'_>, kind: EntityType, name: &str, _src: &str) -> bool {
        kind == EntityType::Class && name.starts_with("Test")
    }

    fn doc_comment(&self, node: &Node<'_>, src: &str) -> Option<String> {
        // First statement of a function/class body may be a docstring.
        let body = node.child_by_field_name("body")?;
        let mut cursor = body.walk();
        let first = body.named_children(&mut cursor).next()?;
        if first.kind() != "expression_statement" {
            return None;
        }
        let mut c2 = first.walk();
        let inner = first.named_children(&mut c2).next()?;
        if inner.kind() != "string" {
            return None;
        }
        let text = node_text(&inner, src)
            .trim()
            .trim_matches('"')
            .trim_matches('\'');
        let text = text.trim();
        (!text.is_empty()).then(|| text.to_string())
    }

    fn import_target(&self, node: &Node<'_>, src: &str) -> Option<String> {
        match node.kind() {
            "import_statement" => {
                // `import a.b as c, d` — first dotted name is the target.
                let mut cursor = node.walk();
                for child in node.named_children(&mut cursor) {
                    if child.kind() == "dotted_name" {
                        let t = node_text(&child, src).trim().to_string();
                        if !t.is_empty() {
                            return Some(t);
                        }
                    }
                }
                None
            }
            "import_from_statement" => {
                let module = field_text(node, "module_name", src)
                    .or_else(|| field_text(node, "module", src))?;
                // Also record `module.name` for the first imported name.
                let mut cursor = node.walk();
                for child in node.named_children(&mut cursor) {
                    if child.kind() == "dotted_name" {
                        let imported = node_text(&child, src).trim().to_string();
                        if imported != module && !imported.is_empty() {
                            return Some(format!("{module}.{imported}"));
                        }
                    }
                }
                Some(module)
            }
            _ => None,
        }
    }

    fn call_target(&self, node: &Node<'_>, src: &str) -> Option<String> {
        if node.kind() != "call" {
            return None;
        }
        let func = node.child_by_field_name("function")?;
        match func.kind() {
            "identifier" => field_text(&func, "name", src).or_else(|| {
                let t = node_text(&func, src).trim().to_string();
                (!t.is_empty()).then_some(t)
            }),
            "attribute" => {
                let t = node_text(&func, src).trim().to_string();
                (!t.is_empty()).then_some(t)
            }
            _ => None,
        }
    }
}
