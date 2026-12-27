//! Go extractor. Root segment is the package name; methods qualify as
//! `pkg.RecvType.Name` via the segment-name hook while `name` stays plain.

use std::path::Path;

use agent_core::types::EntityType;
use tree_sitter::Node;

use super::{
    field_text, node_text, prev_sibling_texts, signature_until_body, ExtractCtx, LanguageExtractor,
};

pub struct GoExtractor;

fn receiver_type(node: &Node<'_>, src: &str) -> Option<String> {
    // The `receiver` field is itself a parameter_list whose single
    // parameter_declaration carries the receiver type.
    let receiver = node.child_by_field_name("receiver")?;
    let mut cursor = receiver.walk();
    for p in receiver.named_children(&mut cursor) {
        if let Some(ty) = p.child_by_field_name("type") {
            let raw = node_text(&ty, src).trim().trim_start_matches('*').trim();
            // Strip generic instantiations: `List[T]` -> `List`.
            let base = raw.split('[').next().unwrap_or(raw).trim();
            if !base.is_empty() {
                return Some(base.to_string());
            }
        }
    }
    None
}

fn spec_name<'a>(node: &Node<'a>, src: &str, spec_kind: &str) -> Option<String> {
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if child.kind() == spec_kind {
            if let Some(n) = field_text(&child, "name", src) {
                return Some(n);
            }
        }
    }
    field_text(node, "name", src)
}

fn is_top_level_var(node: &Node<'_>) -> bool {
    let mut cur = node.parent();
    while let Some(p) = cur {
        match p.kind() {
            "source_file" => return true,
            "function_declaration" | "method_declaration" => return false,
            _ => cur = p.parent(),
        }
    }
    false
}

impl LanguageExtractor for GoExtractor {
    fn separator(&self) -> &'static str {
        "."
    }

    fn root_segment(&self, root: &Node<'_>, src: &str, _path: &Path) -> Option<String> {
        let mut cursor = root.walk();
        for child in root.named_children(&mut cursor) {
            if child.kind() == "package_clause" {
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

    fn file_is_test(&self, path: &Path) -> bool {
        path.file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.ends_with("_test.go"))
    }

    fn entity_kind(&self, node: &Node<'_>) -> Option<EntityType> {
        Some(match node.kind() {
            "function_declaration" => EntityType::Function,
            "method_declaration" => EntityType::Method,
            "type_declaration" => {
                // type_spec's `type` field decides Struct/Interface/TypeAlias.
                let mut cursor = node.walk();
                for child in node.named_children(&mut cursor) {
                    if child.kind() == "type_spec" {
                        if let Some(ty) = child.child_by_field_name("type") {
                            return Some(match ty.kind() {
                                "struct_type" => EntityType::Struct,
                                "interface_type" => EntityType::Interface,
                                _ => EntityType::TypeAlias,
                            });
                        }
                    }
                }
                EntityType::TypeAlias
            }
            "const_declaration" => EntityType::Const,
            "var_declaration" if is_top_level_var(node) => EntityType::Static,
            _ => return None,
        })
    }

    fn entity_name(&self, node: &Node<'_>, src: &str) -> Option<String> {
        match node.kind() {
            "type_declaration" => spec_name(node, src, "type_spec"),
            "const_declaration" => spec_name(node, src, "const_spec"),
            "var_declaration" => spec_name(node, src, "var_spec"),
            _ => field_text(node, "name", src),
        }
    }

    fn segment_name(&self, node: &Node<'_>, src: &str, name: &str) -> String {
        if node.kind() == "method_declaration" {
            if let Some(recv) = receiver_type(node, src) {
                return format!("{recv}.{name}");
            }
        }
        name.to_string()
    }

    fn signature(&self, node: &Node<'_>, src: &str) -> String {
        if node.kind() == "type_declaration" {
            // `type Name struct {` — cut at the type's opening brace so the
            // signature does not swallow the body.
            let text = node_text(node, src);
            let cut = text.find('{').map_or(text.len(), |i| i);
            return text[..cut].trim().to_string();
        }
        signature_until_body(node, src)
    }

    fn is_public(&self, node: &Node<'_>, src: &str) -> bool {
        match self.entity_name(node, src) {
            Some(name) => name.chars().next().is_some_and(|c| c.is_uppercase()),
            None => false,
        }
    }

    fn is_test(&self, node: &Node<'_>, _ctx: &ExtractCtx<'_>, src: &str) -> bool {
        if node.kind() != "function_declaration" {
            return false;
        }
        let Some(name) = field_text(node, "name", src) else {
            return false;
        };
        let params = node
            .child_by_field_name("parameters")
            .map_or_else(String::new, |p| node_text(&p, src).to_string());
        (name.starts_with("Test") && params.contains("testing.T"))
            || (name.starts_with("Benchmark") && params.contains("testing.B"))
            || name.starts_with("Example")
    }

    fn doc_comment(&self, node: &Node<'_>, src: &str) -> Option<String> {
        let docs: Vec<String> = prev_sibling_texts(node, src, &["comment"])
            .into_iter()
            .map(|c| c.trim().trim_start_matches('/').trim().to_string())
            .filter(|c| !c.is_empty())
            .collect();
        (!docs.is_empty()).then(|| docs.join("\n"))
    }

    fn import_target(&self, node: &Node<'_>, src: &str) -> Option<String> {
        if node.kind() != "import_spec" {
            return None;
        }
        let path_node = node.child_by_field_name("path")?;
        let t = node_text(&path_node, src)
            .trim()
            .trim_matches('"')
            .trim_matches('`')
            .to_string();
        (!t.is_empty()).then_some(t)
    }

    fn call_target(&self, node: &Node<'_>, src: &str) -> Option<String> {
        if node.kind() != "call_expression" {
            return None;
        }
        let func = node.child_by_field_name("function")?;
        match func.kind() {
            "identifier" | "selector_expression" => {
                let t = node_text(&func, src).trim().to_string();
                (!t.is_empty()).then_some(t)
            }
            _ => None,
        }
    }
}
