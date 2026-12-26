# B08 · Language-Dependent Token Inflation — Solution

Severity: MEDIUM. Category: 1 Token and cost.

## Problem

- Low-resource languages tokenize poorly.
- Agents spend tokens on syntax form instead of function.

## Solution: Language-aware token budgets and syntax templates

Profiles from the source:

| Language | Token ratio | Budget multiplier |
| --- | --- | --- |
| Python | 1.0 | 1.0 |
| Ruby | 1.05 | 1.05 |
| JavaScript | 1.1 | 1.1 |
| TypeScript | 1.15 | 1.15 |
| Go | 1.2 | 1.2 |
| Rust | 1.3 | 1.3 |
| Java | 1.4 | 1.4 |
| Elixir | 1.6 | 1.6 |
| Haskell | 1.8 | 1.8 |

## Steps

1. Detect primary language at session start (Tree-sitter gives it).
2. Multiply token budget by language ratio.
3. Add idiom examples to the system prompt for high-ratio languages.
4. For high-ratio languages, verify by running code instead of re-reading it.

## Note

Ratio values are source estimates, not measured on our tokenizer.
