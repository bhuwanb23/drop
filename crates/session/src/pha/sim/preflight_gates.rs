//! Pre-flight Gates 1+3 (Phase 4.7, split from `preflight` for
//! size): Gate 1 Tree-sitter syntax scoped to changed lines;
//! Gate 3 lightweight Rust type-consistency heuristics. Gate 2
//! (lint) lives in `preflight_lint`.

use std::collections::HashMap;
use std::path::Path;

use agent_core::types::Language;
use knowledge::parser::{ParserKind, ParserRegistry};
use tree_sitter::{Node, Parser, Tree};

/// Syntax-gate failure located in the shadow buffer (1-based).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SyntaxFailure {
    pub line: u32,
    pub col: u32,
    pub description: String,
}

/// Gate-3 issue (severity Error only in v1; suspicions deferred).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TypeIssue {
    pub line: u32,
    pub description: String,
}

/// Resolve grammar kind for `path` and parse `source` once.
/// Returns None when the language is unknown/unsupported.
pub(crate) fn parse_tree(
    registry: &ParserRegistry,
    path: &str,
    source: &str,
) -> Option<(ParserKind, Tree)> {
    let path_ref = Path::new(path);
    let ext = path_ref
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default();
    let kind = ParserKind::from_language_ext(Language::from_extension(ext), path_ref)?;
    let grammar = registry.language(kind)?;
    let mut parser = Parser::new();
    parser.set_language(grammar).ok()?;
    parser.parse(source, None).map(|tree| (kind, tree))
}

fn node_text<'a>(node: &Node<'_>, source: &'a str) -> &'a str {
    node.utf8_text(source.as_bytes()).unwrap_or_default()
}

struct ErrorSite {
    start_row: usize,
    end_row: usize,
    start_col: usize,
    depth: usize,
    excerpt: String,
}

fn collect_errors(node: Node<'_>, source: &str, depth: usize, out: &mut Vec<ErrorSite>) {
    if node.is_error() || node.is_missing() {
        let start = node.start_position();
        let end = node.end_position();
        let excerpt: String = node_text(&node, source)
            .chars()
            .filter(|c| *c != '\n')
            .take(40)
            .collect();
        out.push(ErrorSite {
            start_row: start.row,
            end_row: end.row.max(start.row),
            start_col: start.column,
            depth,
            excerpt: excerpt.trim().to_string(),
        });
        return; // don't descend into an error subtree
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_errors(child, source, depth + 1, out);
    }
}

/// Number of ERROR/missing sites in a parse tree (used by the
/// already-broken-file guard in the gate).
pub(crate) fn error_site_count(tree: &Tree, source: &str) -> usize {
    let mut sites = Vec::new();
    collect_errors(tree.root_node(), source, 0, &mut sites);
    sites.len()
}

/// Gate 1: Broken when an ERROR/missing node is top-level, spans
/// over 20% of the file, or intersects the changed line range
/// (0-based inclusive). Errors elsewhere are not the edit's fault.
pub(crate) fn syntax_gate(
    tree: &Tree,
    source: &str,
    changed: (usize, usize),
) -> Option<SyntaxFailure> {
    let total_lines = source.lines().count().max(1);
    let mut sites = Vec::new();
    collect_errors(tree.root_node(), source, 0, &mut sites);
    sites.sort_by_key(|s| (s.start_row, s.start_col));
    for site in &sites {
        let span = site.end_row - site.start_row + 1;
        let top_level = site.depth <= 1;
        let in_changed = site.end_row >= changed.0 && site.start_row <= changed.1;
        let huge = span * 5 > total_lines;
        if top_level || in_changed || huge {
            let where_ = if top_level {
                "at the top level"
            } else if in_changed {
                "in the edited region"
            } else {
                "spanning a large part of the file"
            };
            return Some(SyntaxFailure {
                line: u32::try_from(site.start_row + 1).unwrap_or(u32::MAX),
                col: u32::try_from(site.start_col + 1).unwrap_or(u32::MAX),
                description: format!(
                    "syntax error at line {}, column {} {} near `{}`",
                    site.start_row + 1,
                    site.start_col + 1,
                    where_,
                    site.excerpt
                ),
            });
        }
    }
    None
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LitClass {
    Bool,
    Int,
    Float,
    Str,
    Char,
    Unit,
    Other,
}

fn declared_class(ret: &str) -> Option<LitClass> {
    let ret = ret.trim();
    match ret {
        "bool" => Some(LitClass::Bool),
        "()" => Some(LitClass::Unit),
        "&str" | "str" | "String" | "&String" => Some(LitClass::Str),
        "char" | "&char" => Some(LitClass::Char),
        _ if [
            "i8", "i16", "i32", "i64", "isize", "u8", "u16", "u32", "u64", "usize",
        ]
        .contains(&ret) =>
        {
            Some(LitClass::Int)
        }
        _ if ret == "f32" || ret == "f64" => Some(LitClass::Float),
        _ if ret.starts_with("Result") || ret.starts_with("Option") => Some(LitClass::Other),
        _ => None,
    }
}

fn literal_class(node: &Node<'_>) -> Option<LitClass> {
    match node.kind() {
        "integer_literal" => Some(LitClass::Int),
        "float_literal" => Some(LitClass::Float),
        "true" | "false" | "boolean_literal" => Some(LitClass::Bool),
        "string_literal" => Some(LitClass::Str),
        "char_literal" => Some(LitClass::Char),
        _ => None,
    }
}

fn class_name(class: LitClass) -> &'static str {
    match class {
        LitClass::Bool => "bool",
        LitClass::Int => "integer",
        LitClass::Float => "float",
        LitClass::Str => "string",
        LitClass::Char => "char",
        LitClass::Unit => "unit",
        LitClass::Other => "non-literal",
    }
}

/// First direct child whose kind is in `kinds` (grammar-version
/// fallback for nodes without field names on the wanted slots).
fn child_of_kind<'t>(node: &Node<'t>, kinds: &[&str]) -> Option<Node<'t>> {
    let mut c = node.walk();
    let found = node.children(&mut c).find(|n| kinds.contains(&n.kind()));
    found
}

fn intersects(node: &Node<'_>, changed: (usize, usize)) -> bool {
    let start = node.start_position().row;
    let end = node.end_position().row.max(start);
    end >= changed.0 && start <= changed.1
}

/// `(name, fields)` for a `struct_item` node. Field names vary
/// by grammar version: prefer the `name`/`body` fields, fall
/// back to the type_identifier / field_declaration_list children.
fn struct_fields(node: &Node<'_>, source: &str) -> Option<(String, Vec<String>)> {
    let name_node = node
        .child_by_field_name("name")
        .or_else(|| child_of_kind(node, &["type_identifier"]))?;
    let name = node_text(&name_node, source).to_string();
    let mut fields = Vec::new();
    let body = node
        .child_by_field_name("body")
        .or_else(|| child_of_kind(node, &["field_declaration_list"]));
    if let Some(body) = body {
        let mut c = body.walk();
        for f in body.named_children(&mut c) {
            if f.kind() == "field_declaration" {
                let fname = f
                    .child_by_field_name("name")
                    .or_else(|| child_of_kind(&f, &["field_identifier"]));
                if let Some(fname) = fname {
                    fields.push(node_text(&fname, source).to_string());
                }
            }
        }
    }
    Some((name, fields))
}

/// Gate 3 (Rust only): (a) declared return type vs literal tail
/// expression; (b) struct-literal field completeness against
/// structs defined in the same shadow buffer. Non-literal tails
/// and unknown declarations never flag (no false positives).
pub(crate) fn type_gate(tree: &Tree, source: &str, changed: (usize, usize)) -> Vec<TypeIssue> {
    let mut issues = Vec::new();
    // Pass 1: register every struct in the buffer first (the DFS
    // below would otherwise visit a literal before its definition).
    let mut structs: HashMap<String, Vec<String>> = HashMap::new();
    let mut stack: Vec<Node<'_>> = vec![tree.root_node()];
    while let Some(node) = stack.pop() {
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            stack.push(child);
        }
        if node.kind() == "struct_item" {
            if let Some((name, fields)) = struct_fields(&node, source) {
                structs.insert(name, fields);
            }
        }
    }
    // Pass 2: function return types + struct literals.
    let mut stack: Vec<Node<'_>> = vec![tree.root_node()];
    while let Some(node) = stack.pop() {
        let mut cursor = node.walk();
        let children: Vec<Node<'_>> = node.children(&mut cursor).collect();
        for child in &children {
            stack.push(*child);
        }
        match node.kind() {
            "struct_item" => {
                if let Some((name, fields)) = struct_fields(&node, source) {
                    structs.insert(name, fields);
                }
            }
            "function_item" if intersects(&node, changed) => {
                if let Some(issue) = return_type_issue(&node, source) {
                    issues.push(issue);
                }
            }
            "struct_expression" if intersects(&node, changed) => {
                if let Some(issue) = struct_literal_issue(&node, source, &structs) {
                    issues.push(issue);
                }
            }
            _ => {}
        }
    }
    issues
}

fn return_type_issue(node: &Node<'_>, source: &str) -> Option<TypeIssue> {
    let body = node.child_by_field_name("body")?;
    // Signature text: node text before the body starts.
    let sig_end = body.start_byte();
    let node_start = node.start_byte();
    let sig = source.get(node_start..sig_end)?;
    let arrow = sig.rfind("->")?;
    let ret_text = sig[arrow + 2..].trim();
    let declared = declared_class(ret_text)?;
    let mut cursor = body.walk();
    let tail = body.named_children(&mut cursor).last()?;
    if tail.kind() == "expression_statement" || tail.kind() == "let_declaration" {
        return None;
    }
    let lit = literal_class(&tail)?;
    if lit == declared {
        return None;
    }
    let name = node
        .child_by_field_name("name")
        .map_or_else(|| "?".to_string(), |n| node_text(&n, source).to_string());
    Some(TypeIssue {
        line: u32::try_from(tail.start_position().row + 1).unwrap_or(u32::MAX),
        description: format!(
            "function `{name}` declares return type `{ret_text}` but its last \
             expression is a {} literal",
            class_name(lit)
        ),
    })
}

fn struct_literal_issue(
    node: &Node<'_>,
    source: &str,
    structs: &HashMap<String, Vec<String>>,
) -> Option<TypeIssue> {
    let type_node = node
        .child_by_field_name("type")
        .or_else(|| child_of_kind(node, &["type_identifier", "scoped_type_identifier"]))?;
    let full = node_text(&type_node, source);
    let short = full.rsplit("::").next().unwrap_or(full);
    let defined = structs.get(short)?;
    let body = node
        .child_by_field_name("body")
        .or_else(|| child_of_kind(node, &["field_initializer_list"]))?;
    let mut present: Vec<String> = Vec::new();
    let mut cursor = body.walk();
    for child in body.children(&mut cursor) {
        if child.kind() == ".." {
            return None; // spread: completeness unknown, never flag
        }
        if child.kind() == "field_initializer" {
            let named = child
                .child_by_field_name("field")
                .or_else(|| child.named_child(0));
            if let Some(fname) = named {
                present.push(node_text(&fname, source).to_string());
            }
        }
    }
    let missing: Vec<&String> = defined.iter().filter(|f| !present.contains(f)).collect();
    if missing.is_empty() {
        return None;
    }
    Some(TypeIssue {
        line: u32::try_from(node.start_position().row + 1).unwrap_or(u32::MAX),
        description: format!(
            "struct literal for `{short}` is missing required field(s): {}",
            missing
                .iter()
                .map(|f| f.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ),
    })
}
