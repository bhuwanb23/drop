//! Rust extractor: items → entities, `use` → Imports, direct calls → Calls.

use agent_core::types::EntityType;
use tree_sitter::Node;

use super::{field_text, node_text, prev_sibling_texts, signature_until_body, LanguageExtractor};

pub struct RustExtractor;

fn has_visibility(node: &Node<'_>) -> bool {
    node.named_children(&mut node.walk())
        .any(|c| c.kind() == "visibility_modifier")
}

impl LanguageExtractor for RustExtractor {
    fn separator(&self) -> &'static str {
        "::"
    }

    fn entity_kind(&self, node: &Node<'_>) -> Option<EntityType> {
        Some(match node.kind() {
            "function_item" => EntityType::Function,
            "struct_item" => EntityType::Struct,
            "enum_item" => EntityType::Enum,
            "trait_item" => EntityType::Trait,
            "impl_item" => EntityType::Impl,
            "mod_item" => EntityType::Module,
            "type_item" => EntityType::TypeAlias,
            "const_item" => EntityType::Const,
            "static_item" => EntityType::Static,
            _ => return None,
        })
    }

    fn entity_name(&self, node: &Node<'_>, src: &str) -> Option<String> {
        match node.kind() {
            "impl_item" => {
                let ty = field_text(node, "type", src)?;
                match field_text(node, "trait", src) {
                    Some(tr) => Some(format!("{tr}::{ty}_impl")),
                    None => Some(ty),
                }
            }
            _ => field_text(node, "name", src),
        }
    }

    fn signature(&self, node: &Node<'_>, src: &str) -> String {
        let base = signature_until_body(node, src);
        if node.kind() == "trait_item" {
            // Append bounded associated-function signatures so the trait's
            // public surface is visible without its body.
            let mut extra = Vec::new();
            let mut cursor = node.walk();
            if let Some(body) = node
                .children(&mut cursor)
                .find(|c| c.kind() == "declaration_list")
            {
                let mut c2 = body.walk();
                for item in body.named_children(&mut c2) {
                    if item.kind() == "function_signature_item" {
                        extra.push(signature_until_body(&item, src));
                    }
                }
            }
            if extra.is_empty() {
                base
            } else {
                format!("{base} {}", extra.join(" "))
            }
        } else {
            base
        }
    }

    fn is_public(&self, node: &Node<'_>, _src: &str) -> bool {
        has_visibility(node)
    }

    fn is_test(&self, node: &Node<'_>, _ctx: &super::ExtractCtx<'_>, src: &str) -> bool {
        prev_sibling_texts(node, src, &["attribute_item"])
            .iter()
            .any(|a| {
                let trimmed = a.trim_start_matches('#').trim_matches(['[', ']']);
                trimmed
                    .rsplit("::")
                    .next()
                    .is_some_and(|last| last.trim() == "test")
            })
    }

    fn test_context(&self, _node: &Node<'_>, kind: EntityType, name: &str, _src: &str) -> bool {
        kind == EntityType::Module && (name == "tests" || name == "test")
    }

    fn doc_comment(&self, node: &Node<'_>, src: &str) -> Option<String> {
        let docs: Vec<String> = prev_sibling_texts(node, src, &["line_comment"])
            .into_iter()
            .filter_map(|c| {
                c.trim_start()
                    .strip_prefix("///")
                    .map(str::trim)
                    .map(str::to_string)
            })
            .collect();
        (!docs.is_empty()).then(|| docs.join("\n"))
    }

    fn import_target(&self, node: &Node<'_>, src: &str) -> Option<String> {
        if node.kind() != "use_declaration" {
            return None;
        }
        let arg = node.child_by_field_name("argument")?;
        let text = node_text(&arg, src)
            .trim()
            .trim_start_matches("use ")
            .trim_end_matches(';')
            .trim();
        (!text.is_empty()).then(|| text.to_string())
    }

    fn call_target(&self, node: &Node<'_>, src: &str) -> Option<String> {
        if node.kind() != "call_expression" {
            return None;
        }
        let func = node.child_by_field_name("function")?;
        match func.kind() {
            "identifier" | "scoped_identifier" => {
                let text = node_text(&func, src).trim().to_string();
                (!text.is_empty()).then_some(text)
            }
            _ => None,
        }
    }
}
