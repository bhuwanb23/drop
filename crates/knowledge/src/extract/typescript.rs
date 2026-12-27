//! TypeScript / TSX / JavaScript extractor (one impl, TS-only kinds gated).
//!
//! `export` wrappers are transparent: the inner declaration is the entity
//! with `is_public = true`. Arrow functions assigned to variables become
//! Function entities named after the declarator. `it()`/`describe()` blocks
//! are calls, not definitions — intentionally not synthesized (1.1 docs).

use std::path::Path;

use agent_core::types::EntityType;
use tree_sitter::Node;

use super::{
    field_text, node_text, prev_sibling_texts, signature_until_body, ExtractCtx, LanguageExtractor,
};

pub struct TypeScriptExtractor {
    pub ts: bool,
}

impl TypeScriptExtractor {
    pub fn typescript() -> Self {
        Self { ts: true }
    }
    pub fn tsx() -> Self {
        Self { ts: true }
    }
    pub fn javascript() -> Self {
        Self { ts: false }
    }
}

fn is_arrow_declarator(node: &Node<'_>) -> bool {
    node.kind() == "variable_declarator"
        && node
            .child_by_field_name("value")
            .is_some_and(|v| v.kind() == "arrow_function")
}

impl LanguageExtractor for TypeScriptExtractor {
    fn separator(&self) -> &'static str {
        "."
    }

    fn file_is_test(&self, path: &Path) -> bool {
        let s = path.to_string_lossy();
        s.contains("__tests__") || s.contains(".test.") || s.contains(".spec.")
    }

    fn entity_kind(&self, node: &Node<'_>) -> Option<EntityType> {
        if is_arrow_declarator(node) {
            return Some(EntityType::Function);
        }
        Some(match node.kind() {
            "function_declaration" | "generator_function_declaration" => EntityType::Function,
            "method_definition" => EntityType::Method,
            "class_declaration" | "abstract_class_declaration" => EntityType::Class,
            "interface_declaration" if self.ts => EntityType::Interface,
            "type_alias_declaration" if self.ts => EntityType::TypeAlias,
            "enum_declaration" if self.ts => EntityType::Enum,
            "module_declaration" => EntityType::Module,
            _ => return None,
        })
    }

    fn entity_name(&self, node: &Node<'_>, src: &str) -> Option<String> {
        if node.kind() == "module_declaration" {
            return field_text(node, "name", src).or_else(|| {
                let name_node = node.child_by_field_name("name")?;
                let t = node_text(&name_node, src)
                    .trim()
                    .trim_matches('"')
                    .to_string();
                (!t.is_empty()).then_some(t)
            });
        }
        field_text(node, "name", src)
    }

    fn signature(&self, node: &Node<'_>, src: &str) -> String {
        if is_arrow_declarator(node) {
            // `name = (params) => ...` up to the arrow body.
            let name = field_text(node, "name", src).unwrap_or_default();
            let arrow = node.child_by_field_name("value").unwrap_or(*node);
            let params_start = arrow
                .child_by_field_name("parameters")
                .map_or(arrow.start_byte(), |p| p.start_byte());
            let body_start = arrow
                .child_by_field_name("body")
                .map_or(arrow.end_byte(), |b| b.start_byte());
            format!("{name} = {}", src[params_start..body_start].trim())
        } else {
            signature_until_body(node, src)
        }
    }

    fn is_public(&self, node: &Node<'_>, src: &str) -> bool {
        if let Some(parent) = node.parent() {
            if parent.kind() == "export_statement" {
                return true;
            }
        }
        if node.kind() == "method_definition" {
            // Methods are public unless a private/protected modifier
            // child node says otherwise.
            let mut cursor = node.walk();
            for child in node.children(&mut cursor) {
                let t = node_text(&child, src).trim();
                if t == "private" || t == "protected" {
                    return false;
                }
            }
            return true;
        }
        false
    }

    fn is_test(&self, node: &Node<'_>, _ctx: &ExtractCtx<'_>, src: &str) -> bool {
        prev_sibling_texts(node, src, &["decorator"])
            .iter()
            .any(|d| {
                let d = d.trim_start_matches('@').trim();
                d == "test" || d == "Test" || d.starts_with("test(") || d.starts_with("Test(")
            })
    }

    fn doc_comment(&self, node: &Node<'_>, src: &str) -> Option<String> {
        let wrapper = node.parent().filter(|p| p.kind() == "export_statement");
        let anchor = wrapper.as_ref().unwrap_or(node);
        let comments: Vec<String> = prev_sibling_texts(anchor, src, &["comment"])
            .into_iter()
            .filter_map(|c| {
                let t = c.trim();
                t.strip_prefix("/**")
                    .map(|rest| {
                        rest.trim_end_matches("*/")
                            .lines()
                            .map(|l| l.trim().trim_start_matches('*').trim())
                            .collect::<Vec<_>>()
                            .join("\n")
                            .trim()
                            .to_string()
                    })
                    .or_else(|| t.strip_prefix("//").map(|rest| rest.trim().to_string()))
            })
            .filter(|c| !c.is_empty())
            .collect();
        (!comments.is_empty()).then(|| comments.join("\n"))
    }

    fn import_target(&self, node: &Node<'_>, src: &str) -> Option<String> {
        if node.kind() != "import_statement" {
            return None;
        }
        let source = node.child_by_field_name("source")?;
        let t = node_text(&source, src)
            .trim()
            .trim_matches('"')
            .trim_matches('\'')
            .to_string();
        (!t.is_empty()).then_some(t)
    }

    fn call_target(&self, node: &Node<'_>, src: &str) -> Option<String> {
        if node.kind() != "call_expression" {
            return None;
        }
        let func = node.child_by_field_name("function")?;
        match func.kind() {
            "identifier" | "member_expression" => {
                let t = node_text(&func, src).trim().to_string();
                (!t.is_empty()).then_some(t)
            }
            _ => None,
        }
    }
}
