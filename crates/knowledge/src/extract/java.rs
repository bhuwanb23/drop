//! Java extractor. Root segment is the dotted package name; nested classes
//! stack with `.`. Test detection: `@Test`/`@ParameterizedTest` annotations
//! or an enclosing class named `*Test`/`*Tests`.

use agent_core::types::EntityType;
use tree_sitter::Node;

use super::{
    field_text, node_text, prev_sibling_texts, signature_until_body, ExtractCtx, LanguageExtractor,
};

pub struct JavaExtractor;

fn modifier_texts(node: &Node<'_>, src: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if child.kind() == "modifiers" {
            out.push(node_text(&child, src).to_string());
        }
    }
    out
}

fn annotation_names(node: &Node<'_>, src: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let collect = |n: &Node<'_>, out: &mut Vec<String>| {
        if n.kind() == "marker_annotation" || n.kind() == "annotation" {
            let t = node_text(n, src).trim().trim_start_matches('@').to_string();
            let base = t.split('(').next().unwrap_or(&t).trim().to_string();
            if !base.is_empty() {
                out.push(base);
            }
        }
    };
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect(&child, &mut out);
        if child.kind() == "modifiers" {
            let mut c2 = child.walk();
            for gc in child.children(&mut c2) {
                collect(&gc, &mut out);
            }
        }
    }
    out.extend(
        prev_sibling_texts(node, src, &["marker_annotation", "annotation"])
            .iter()
            .map(|a| {
                a.trim()
                    .trim_start_matches('@')
                    .split('(')
                    .next()
                    .unwrap_or_default()
                    .trim()
                    .to_string()
            }),
    );
    out
}

impl LanguageExtractor for JavaExtractor {
    fn separator(&self) -> &'static str {
        "."
    }

    fn root_segment(&self, root: &Node<'_>, src: &str, _path: &std::path::Path) -> Option<String> {
        let mut cursor = root.walk();
        for child in root.named_children(&mut cursor) {
            if child.kind() == "package_declaration" {
                if let Some(name) = field_text(&child, "name", src) {
                    return Some(name);
                }
                let mut c2 = child.walk();
                for n in child.named_children(&mut c2) {
                    let t = node_text(&n, src).trim().to_string();
                    if !t.is_empty() {
                        return Some(t);
                    }
                }
            }
        }
        None
    }

    fn entity_kind(&self, node: &Node<'_>) -> Option<EntityType> {
        Some(match node.kind() {
            "class_declaration" => EntityType::Class,
            "interface_declaration" | "annotation_type_declaration" => EntityType::Interface,
            "method_declaration" => EntityType::Method,
            "constructor_declaration" => EntityType::Constructor,
            "field_declaration" => EntityType::Property,
            "enum_declaration" => EntityType::Enum,
            _ => return None,
        })
    }

    fn entity_name(&self, node: &Node<'_>, src: &str) -> Option<String> {
        if node.kind() == "field_declaration" {
            let declarator = node.child_by_field_name("declarator")?;
            return field_text(&declarator, "name", src);
        }
        field_text(node, "name", src)
    }

    fn signature(&self, node: &Node<'_>, src: &str) -> String {
        signature_until_body(node, src)
    }

    fn is_public(&self, node: &Node<'_>, src: &str) -> bool {
        modifier_texts(node, src)
            .iter()
            .any(|m| m.split_whitespace().any(|w| w == "public"))
    }

    fn is_test(&self, node: &Node<'_>, _ctx: &ExtractCtx<'_>, src: &str) -> bool {
        annotation_names(node, src)
            .iter()
            .any(|a| a == "Test" || a == "ParameterizedTest")
    }

    fn test_context(&self, _node: &Node<'_>, kind: EntityType, name: &str, _src: &str) -> bool {
        matches!(
            kind,
            EntityType::Class | EntityType::Interface | EntityType::Enum
        ) && (name.ends_with("Test") || name.ends_with("Tests"))
    }

    fn doc_comment(&self, node: &Node<'_>, src: &str) -> Option<String> {
        let docs: Vec<String> = prev_sibling_texts(node, src, &["block_comment", "line_comment"])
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
        (!docs.is_empty()).then(|| docs.join("\n"))
    }

    fn import_target(&self, node: &Node<'_>, src: &str) -> Option<String> {
        if node.kind() != "import_declaration" {
            return None;
        }
        if let Some(name) = field_text(node, "name", src) {
            return Some(name);
        }
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            if child.kind() == "scoped_identifier" {
                let t = node_text(&child, src).trim().to_string();
                if !t.is_empty() {
                    return Some(t);
                }
            }
        }
        None
    }

    fn call_target(&self, node: &Node<'_>, src: &str) -> Option<String> {
        if node.kind() != "method_invocation" {
            return None;
        }
        if let Some(name) = field_text(node, "name", src) {
            return Some(name);
        }
        // `obj.method(...)`: name field absent in some grammar versions —
        // fall back to the receiver-qualified head before `(`.
        let text = node_text(node, src);
        let head = text.split('(').next().unwrap_or(text).trim();
        // Keep only the last dotted segment for a plain method name, but
        // retain `obj.method` when a receiver is present.
        (!head.is_empty()).then(|| head.to_string())
    }
}
