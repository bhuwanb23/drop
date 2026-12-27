//! Ruby extractor.
//!
//! Test detection: `test_*` method names or `_spec.rb`/`_test.rb` files.
//! `describe`/`it` blocks are calls (expressions with blocks), not
//! definitions — intentionally not synthesized in 1.1. Visibility is a
//! documented approximation: a method is non-public when a `private` or
//! `protected` bare call precedes it in the same class/module body.

use std::path::Path;

use agent_core::types::EntityType;
use tree_sitter::Node;

use super::{field_text, node_text, prev_sibling_texts, ExtractCtx, LanguageExtractor};

pub struct RubyExtractor;

fn call_method_name(node: &Node<'_>, src: &str) -> Option<String> {
    if node.kind() != "call" {
        return None;
    }
    let method = node.child_by_field_name("method")?;
    let t = node_text(&method, src).trim().to_string();
    (!t.is_empty()).then_some(t)
}

fn string_argument(node: &Node<'_>, src: &str) -> Option<String> {
    let args = node.child_by_field_name("arguments")?;
    let mut cursor = args.walk();
    for child in args.named_children(&mut cursor) {
        if child.kind() == "string" {
            let mut c2 = child.walk();
            for part in child.named_children(&mut c2) {
                if part.kind() == "string_content" {
                    let t = node_text(&part, src);
                    if !t.is_empty() {
                        return Some(t.to_string());
                    }
                }
            }
            let raw = node_text(&child, src)
                .trim()
                .trim_matches('"')
                .trim_matches('\'')
                .to_string();
            if !raw.is_empty() {
                return Some(raw);
            }
        }
    }
    None
}

impl LanguageExtractor for RubyExtractor {
    fn separator(&self) -> &'static str {
        "::"
    }

    fn file_is_test(&self, path: &Path) -> bool {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        name.ends_with("_spec.rb") || name.ends_with("_test.rb")
    }

    fn entity_kind(&self, node: &Node<'_>) -> Option<EntityType> {
        Some(match node.kind() {
            "method" | "singleton_method" => EntityType::Method,
            "class" => EntityType::Class,
            "module" => EntityType::Module,
            _ => return None,
        })
    }

    fn entity_name(&self, node: &Node<'_>, src: &str) -> Option<String> {
        field_text(node, "name", src)
    }

    fn signature(&self, node: &Node<'_>, src: &str) -> String {
        // Start of the definition up to the body (`body_statement`).
        let slice = {
            let mut cursor = node.walk();
            let mut found = None;
            for child in node.children(&mut cursor) {
                if child.kind() == "body_statement" {
                    found = Some(src[node.start_byte()..child.start_byte()].to_string());
                    break;
                }
            }
            found.unwrap_or_else(|| {
                let text = node_text(node, src);
                text.lines().next().unwrap_or(text).to_string()
            })
        };
        // The body_statement starts at its first child, which may be a
        // comment line; drop comment-only lines from the header slice.
        let kept: Vec<&str> = slice
            .lines()
            .take_while(|line| !line.trim_start().starts_with('#'))
            .collect();
        kept.join("\n").trim().to_string()
    }

    fn is_public(&self, node: &Node<'_>, src: &str) -> bool {
        let Some(parent) = node.parent() else {
            return true;
        };
        let mut cursor = parent.walk();
        for sibling in parent.named_children(&mut cursor) {
            if sibling.id() == node.id() {
                break;
            }
            // A bare `private` may parse as a call or a plain identifier
            // statement depending on arguments; accept both shapes.
            let called = call_method_name(&sibling, src);
            let bare = (sibling.kind() == "identifier")
                .then(|| node_text(&sibling, src).trim().to_string());
            if let Some(m) = called.or(bare) {
                if m == "private" || m == "protected" {
                    return false;
                }
            }
        }
        true
    }

    fn is_test(&self, node: &Node<'_>, _ctx: &ExtractCtx<'_>, src: &str) -> bool {
        matches!(node.kind(), "method" | "singleton_method")
            && field_text(node, "name", src).is_some_and(|n| n.starts_with("test_"))
    }

    fn doc_comment(&self, node: &Node<'_>, src: &str) -> Option<String> {
        let docs: Vec<String> = prev_sibling_texts(node, src, &["comment"])
            .into_iter()
            .filter_map(|c| c.trim().trim_start_matches('#').trim().to_string().into())
            .filter(|c: &String| !c.is_empty())
            .collect();
        (!docs.is_empty()).then(|| docs.join("\n"))
    }

    fn import_target(&self, node: &Node<'_>, src: &str) -> Option<String> {
        let method = call_method_name(node, src)?;
        if method != "require" && method != "require_relative" {
            return None;
        }
        string_argument(node, src)
    }

    fn call_target(&self, node: &Node<'_>, src: &str) -> Option<String> {
        let method = call_method_name(node, src)?;
        if method == "require" || method == "require_relative" {
            return None;
        }
        Some(method)
    }
}
