//! Code-aware tokenizer for the BM25 index (sub-phase 1.4).
//!
//! Splits identifiers the way developers write them: snake_case,
//! camelCase, acronym runs (`HTTPSServer` → `https`, `server`), and
//! path separators (`::`, `.`, `/`), then lowercases and drops
//! single-character tokens. Tantivy positions/offsets are preserved
//! (offsets enable later result highlighting).

use tantivy::tokenizer::{Token, TokenStream, Tokenizer};

/// Tokenizer registered in the search index under the name `"code"`.
#[derive(Debug, Default, Clone, Copy)]
pub struct CodeTokenizer;

pub struct CodeTokenStream {
    iter: std::vec::IntoIter<Token>,
    current: Token,
}

impl TokenStream for CodeTokenStream {
    fn advance(&mut self) -> bool {
        match self.iter.next() {
            Some(token) => {
                self.current = token;
                true
            }
            None => false,
        }
    }

    fn token(&self) -> &Token {
        &self.current
    }

    fn token_mut(&mut self) -> &mut Token {
        &mut self.current
    }
}

impl Tokenizer for CodeTokenizer {
    type TokenStream<'a> = CodeTokenStream;

    fn token_stream<'a>(&'a mut self, text: &'a str) -> Self::TokenStream<'a> {
        CodeTokenStream {
            iter: code_tokens(text).into_iter(),
            current: Token::default(),
        }
    }
}

/// Token texts produced by the code tokenizer (test/debug helper;
/// also used for query-side term inspection).
pub fn code_token_texts(text: &str) -> Vec<String> {
    code_tokens(text).into_iter().map(|t| t.text).collect()
}

fn is_ident_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Split one identifier chunk at camel/acronym boundaries. Returns
/// (start, end) char-index ranges within `chars`.
fn camel_boundaries(chars: &[char]) -> Vec<(usize, usize)> {
    let mut ranges = Vec::new();
    let mut start = 0usize;
    for i in 1..chars.len() {
        let prev = chars[i - 1];
        let cur = chars[i];
        let boundary = (prev.is_lowercase() || prev.is_ascii_digit()) && cur.is_uppercase()
            || (prev.is_uppercase()
                && cur.is_uppercase()
                && chars.get(i + 1).is_some_and(|n| n.is_lowercase()));
        if boundary {
            ranges.push((start, i));
            start = i;
        }
    }
    ranges.push((start, chars.len()));
    ranges
}

fn code_tokens(text: &str) -> Vec<Token> {
    let indexed: Vec<(usize, char)> = text.char_indices().collect();
    let mut tokens: Vec<Token> = Vec::new();
    let mut position = 0usize;
    let mut i = 0usize;
    while i < indexed.len() {
        if !is_ident_char(indexed[i].1) {
            i += 1;
            continue;
        }
        let chunk_start = i;
        while i < indexed.len() && is_ident_char(indexed[i].1) {
            i += 1;
        }
        let chunk = &indexed[chunk_start..i];
        let chunk_end_byte = chunk.last().map_or(text.len(), |&(b, c)| b + c.len_utf8());
        let chunk_chars: Vec<char> = chunk.iter().map(|&(_, c)| c).collect();

        // Split on '_' first (empty parts from runs like "__init__" drop).
        let mut part_start = 0usize;
        let mut parts: Vec<(usize, usize)> = Vec::new();
        for (idx, &c) in chunk_chars.iter().enumerate() {
            if c == '_' {
                if idx > part_start {
                    parts.push((part_start, idx));
                }
                part_start = idx + 1;
            }
        }
        if chunk_chars.len() > part_start {
            parts.push((part_start, chunk_chars.len()));
        }

        for (part_lo, part_hi) in parts {
            let part = &chunk_chars[part_lo..part_hi];
            for (lo, hi) in camel_boundaries(part) {
                let abs_lo = part_lo + lo;
                let abs_hi = part_lo + hi;
                let word: String = chunk_chars[abs_lo..abs_hi].iter().collect();
                let lowered = word.to_lowercase();
                if lowered.chars().count() < 2 {
                    continue;
                }
                let offset_from = chunk[abs_lo].0;
                let offset_to = if abs_hi < chunk.len() {
                    // chars is index-aligned with chunk (same order).
                    chunk[abs_hi].0
                } else {
                    chunk_end_byte
                };
                tokens.push(Token {
                    position,
                    offset_from,
                    offset_to,
                    text: lowered,
                    position_length: 1,
                });
                position += 1;
            }
        }
    }
    tokens
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;

    fn texts(input: &str) -> Vec<String> {
        code_token_texts(input)
    }

    /// Guide test 1 (tokenizer rules).
    #[test]
    fn code_tokenizer_rules() {
        assert_eq!(
            texts("validate_token_expiry"),
            ["validate", "token", "expiry"]
        );
        assert_eq!(
            texts("validateTokenExpiry"),
            ["validate", "token", "expiry"]
        );
        assert_eq!(texts("HTTPSServer"), ["https", "server"]);
        assert_eq!(texts("TokenAuth"), ["token", "auth"]);
        assert_eq!(texts("parseJSON"), ["parse", "json"]);
        assert_eq!(
            texts("auth::token::validate"),
            ["auth", "token", "validate"]
        );
        assert_eq!(texts("Result<Token, Error>"), ["result", "token", "error"]);
        assert_eq!(texts("fn(i32, i32) -> bool"), ["fn", "i32", "i32", "bool"]);
        assert_eq!(texts("__init__"), ["init"]);
        assert_eq!(texts("get_or_create"), ["get", "or", "create"]);
        assert_eq!(
            texts("com/example/AuthService"),
            ["com", "example", "auth", "service"]
        );
        assert!(texts("x").is_empty());
        assert!(texts("i").is_empty());
        assert_eq!(texts("fn go rs py js"), ["fn", "go", "rs", "py", "js"]);
        assert_eq!(texts("*mut u8"), ["mut", "u8"]);
        assert_eq!(texts("sha256Hash"), ["sha256", "hash"]);
    }

    #[test]
    fn offsets_point_into_source() {
        let source = "validateToken";
        let tokens = code_tokens(source);
        assert_eq!(tokens.len(), 2);
        for t in &tokens {
            assert_eq!(source[t.offset_from..t.offset_to].to_lowercase(), t.text);
        }
        assert_eq!(tokens[0].position, 0);
        assert_eq!(tokens[1].position, 1);
    }
}
