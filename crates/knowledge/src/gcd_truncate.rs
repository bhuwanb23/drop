//! GCD token-budget helpers (sub-phase 1.8): conservative token
//! estimation, signature/body truncation, and language-aware context
//! line scanning for Tier-2 body extraction. Pure functions only —
//! the [`crate::gcd`] layer owns all I/O and budgeting policy.

/// Conservative token estimate: `ceil(chars / 3)`. Overestimates for
/// typical code, which is the safe direction for budget enforcement
/// (the exact per-model tokenizer belongs to the Phase-7 CSL).
pub fn approx_tokens(text: &str) -> u32 {
    let chars = text.chars().count() as u32;
    chars.div_ceil(3)
}

/// Truncate a declaration signature to `budget` approx tokens.
/// Cuts at the last top-level parameter boundary (comma at paren
/// depth 1, outside `<…>` generics) that fits, keeping the trailing
/// `-> ReturnType` when present; output ends the parameter list with
/// `...`. Falls back to a hard character cut when even the first
/// parameter does not fit. Signatures within budget return unchanged.
pub fn truncate_signature(signature: &str, budget: u32) -> String {
    if signature.is_empty() || approx_tokens(signature) <= budget {
        return signature.to_string();
    }
    // Split off a trailing return type: last " -> " whose head ends
    // with the parameter list's closing paren.
    let (head, ret) = match signature.rfind(" -> ") {
        Some(pos) if signature[..pos].trim_end().ends_with(')') => {
            (&signature[..pos], &signature[pos..])
        }
        _ => (signature, ""),
    };
    let Some(open) = head.find('(') else {
        return hard_cut(head, ret, budget);
    };
    // Candidate cut points: commas at depth 1 (inside the outermost
    // parens, not inside nested <…>, (…), […]).
    let mut depth_paren = 0i32;
    let mut depth_angle = 0i32;
    let mut depth_bracket = 0i32;
    let mut commas: Vec<usize> = Vec::new();
    for (i, ch) in head.char_indices().skip_while(|&(i, _)| i < open) {
        match ch {
            '(' => depth_paren += 1,
            ')' => depth_paren -= 1,
            '<' => depth_angle += 1,
            '>' => depth_angle -= 1,
            '[' => depth_bracket += 1,
            ']' => depth_bracket -= 1,
            ',' if depth_paren == 1 && depth_angle == 0 && depth_bracket == 0 => {
                commas.push(i);
            }
            _ => {}
        }
    }
    for &pos in commas.iter().rev() {
        // Keep through the comma, then "..." (guide example style).
        let candidate = format!("{}...{}", &head[..=pos], ret);
        if approx_tokens(&candidate) <= budget {
            return candidate;
        }
    }
    hard_cut(head, ret, budget)
}

/// Last-resort cut: longest char-boundary prefix of `head` such that
/// `prefix + "..." + ret` fits the budget.
fn hard_cut(head: &str, ret: &str, budget: u32) -> String {
    let mut prefix = String::new();
    let ret_chars = ret.chars().count();
    for (prefix_chars, ch) in head.chars().enumerate() {
        let total_chars = prefix_chars + 1 + 3 + ret_chars;
        if total_chars.div_ceil(3) > budget as usize {
            break;
        }
        prefix.push(ch);
    }
    format!("{prefix}...{ret}")
}

/// Join body `lines` (1-based starting at `first_line`) within the
/// token budget. When lines remain, appends a retrieval note:
/// `// ... [body truncated at line {N}, {remaining} lines remaining.
/// Use get_file with line range to see more.]` (`#` for Python).
/// At least one line is always kept (soft budget).
pub fn truncate_body(lines: &[String], first_line: i64, budget: u32, language: &str) -> String {
    let mut kept: Vec<&String> = Vec::new();
    let mut joined_len = 0usize;
    for line in lines {
        let extra = line.chars().count() + usize::from(!kept.is_empty());
        if !kept.is_empty() && (joined_len + extra).div_ceil(3) > budget as usize {
            break;
        }
        joined_len += extra;
        kept.push(line);
    }
    let mut out = kept
        .iter()
        .map(|l| l.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    if kept.len() < lines.len() {
        let prefix = if language == "python" { "#" } else { "//" };
        let next_line = first_line + kept.len() as i64;
        let remaining = lines.len() - kept.len();
        out.push_str(&format!(
            "\n{prefix} ... [body truncated at line {next_line}, {remaining} lines remaining. \
             Use get_file with line range to see more.]"
        ));
    }
    out
}

/// 1-based start line for body extraction including declaration
/// context lines immediately above the entity (max 10 lines back):
/// Rust doc comments (`///`) and attributes (`#[…]`), Python
/// decorators (`@…`), TypeScript/JavaScript JSDoc blocks.
pub fn context_start(lines: &[String], line_start: i64, language: &str) -> i64 {
    if line_start <= 1 || lines.is_empty() {
        return line_start.max(1);
    }
    let mut idx = (line_start - 1) as usize; // 0-based index of entity line
    let mut scanned = 0usize;
    let mut in_jsdoc = false;
    while idx > 0 && scanned < 10 {
        let prev = lines[idx - 1].trim();
        let include = match language {
            "rust" => prev.starts_with("///") || prev.starts_with("#["),
            "python" => prev.starts_with('@'),
            "typescript" | "javascript" => {
                if in_jsdoc {
                    if prev.starts_with("/**") {
                        in_jsdoc = false;
                        true
                    } else {
                        prev.starts_with('*')
                    }
                } else if prev.ends_with("*/") {
                    in_jsdoc = true;
                    true
                } else {
                    false
                }
            }
            _ => false,
        };
        if !include {
            break;
        }
        idx -= 1;
        scanned += 1;
    }
    (idx + 1) as i64
}

/// Go interface entities have signatures only — no body exists.
pub fn is_bodyless_go_interface(entity_type: &str, language: &str) -> bool {
    language == "go" && entity_type == "Interface"
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Guide 5 (logic): over-budget signature truncates at a parameter
    /// boundary, keeps name + return type, ends params with `...`,
    /// and fits the token budget.
    #[test]
    fn guide5_signature_truncation() {
        let sig = "pub fn complex_function_with_long_name<ParamOne: SomeTrait + OtherTrait>(first_parameter: FirstLongTypeName, second_parameter: SecondLongTypeName, third_parameter: ThirdLongTypeName, fourth_parameter: FourthLongTypeName) -> Result<ComplexReturnType, ComplexErrorType>";
        let out = truncate_signature(sig, 50);
        assert!(
            approx_tokens(&out) <= 50,
            "tokens={} out={out}",
            approx_tokens(&out)
        );
        assert!(
            out.starts_with("pub fn complex_function_with_long_name"),
            "{out}"
        );
        assert!(out.contains("..."), "{out}");
        assert!(
            out.contains("-> Result<ComplexReturnType, ComplexErrorType>"),
            "{out}"
        );
        // Within budget → unchanged.
        let short = "pub fn validate(token: &str) -> bool";
        assert_eq!(truncate_signature(short, 50), short);
    }

    /// Guide 6 (logic): over-budget body keeps a fitting prefix and
    /// appends the exact retrieval note.
    #[test]
    fn guide6_body_truncation_note() {
        let lines: Vec<String> = (0..2000)
            .map(|i| format!("    let x{i} = compute_value({i});"))
            .collect();
        let out = truncate_body(&lines, 10, 500, "rust");
        assert!(out.contains("[body truncated at line "), "{out}");
        assert!(out.contains("Use get_file with line range to see more.]"));
        let kept = out.lines().count() - 1;
        assert!(kept < 2000 && kept > 0, "kept={kept}");
        let remaining = 2000 - kept;
        assert!(
            out.contains(&format!("{remaining} lines remaining")),
            "{out}"
        );
        assert!(out.contains(&format!("truncated at line {}", 10 + kept as i64)));
    }

    #[test]
    fn context_scan_languages() {
        let rust: Vec<String> = [
            "/// Validates a token.",
            "#[instrument(level = \"debug\")]",
            "#[allow(dead_code)]",
            "pub fn validate(token: &str) -> bool {",
            "    true",
            "}",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert_eq!(context_start(&rust, 4, "rust"), 1);

        let python: Vec<String> = [
            "@pytest.mark.parametrize(\"case\", [1, 2])",
            "@staticmethod",
            "def helper(case):",
            "    return case",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert_eq!(context_start(&python, 3, "python"), 1);

        let js: Vec<String> = [
            "/**",
            " * Validates a token.",
            " */",
            "export function validate(token) {",
            "  return true;",
            "}",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert_eq!(context_start(&js, 4, "typescript"), 1);

        // Non-matching line above stops the scan.
        let plain: Vec<String> = ["let x = 1;", "pub fn f() {"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(context_start(&plain, 2, "rust"), 2);
    }

    #[test]
    fn go_interface_detection() {
        assert!(is_bodyless_go_interface("Interface", "go"));
        assert!(!is_bodyless_go_interface("Interface", "rust"));
        assert!(!is_bodyless_go_interface("Struct", "go"));
    }
}
