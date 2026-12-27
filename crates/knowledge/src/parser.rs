//! Grammar registry and the pure per-file parse entry point (sub-phase 1.1).
//!
//! `parse_file` is pure static analysis: no DB writes, no network, no clock
//! reads. The caller supplies everything environment-shaped via
//! [`ParseContext`], which keeps parsing deterministic and thread-safe.

use std::collections::HashMap;
use std::path::Path;

use agent_core::types::Language;
use tree_sitter::Parser;

use crate::extract::{self, ExtractionOutcome, ParseContext};

/// One tree-sitter grammar kind. TSX is split from TypeScript here (required
/// to parse JSX) even though [`Language::TypeScript`] covers both externally.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ParserKind {
    Rust,
    Python,
    TypeScript,
    Tsx,
    JavaScript,
    Go,
    Java,
    C,
    Cpp,
    Ruby,
}

impl ParserKind {
    /// All 10 grammar kinds, in registry order.
    pub fn all() -> [ParserKind; 10] {
        [
            ParserKind::Rust,
            ParserKind::Python,
            ParserKind::TypeScript,
            ParserKind::Tsx,
            ParserKind::JavaScript,
            ParserKind::Go,
            ParserKind::Java,
            ParserKind::C,
            ParserKind::Cpp,
            ParserKind::Ruby,
        ]
    }

    /// Resolve the grammar kind from the caller-supplied language plus the
    /// file extension (`.tsx` → Tsx, `.h` → C, `.hpp` → Cpp).
    pub fn from_language_ext(language: Language, path: &Path) -> Option<ParserKind> {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default()
            .to_lowercase();
        match ext.as_str() {
            "tsx" => return Some(ParserKind::Tsx),
            "hpp" => return Some(ParserKind::Cpp),
            _ => {}
        }
        match language {
            Language::Rust => Some(ParserKind::Rust),
            Language::Python => Some(ParserKind::Python),
            Language::TypeScript => Some(ParserKind::TypeScript),
            Language::JavaScript => Some(ParserKind::JavaScript),
            Language::Go => Some(ParserKind::Go),
            Language::Java => Some(ParserKind::Java),
            Language::C => Some(ParserKind::C),
            Language::Cpp => Some(ParserKind::Cpp),
            Language::Ruby => Some(ParserKind::Ruby),
            _ => None,
        }
    }

    fn language(self) -> tree_sitter::Language {
        match self {
            ParserKind::Rust => tree_sitter_rust::language(),
            ParserKind::Python => tree_sitter_python::language(),
            ParserKind::TypeScript => tree_sitter_typescript::language_typescript(),
            ParserKind::Tsx => tree_sitter_typescript::language_tsx(),
            ParserKind::JavaScript => tree_sitter_javascript::language(),
            ParserKind::Go => tree_sitter_go::language(),
            ParserKind::Java => tree_sitter_java::language(),
            ParserKind::C => tree_sitter_c::language(),
            ParserKind::Cpp => tree_sitter_cpp::language(),
            ParserKind::Ruby => tree_sitter_ruby::language(),
        }
    }
}

/// Builds all 10 grammar languages once; hands out a fresh `Parser` per call
/// (cheap, and keeps later rayon parallelism free of Mutex plumbing).
#[derive(Debug, Default)]
pub struct ParserRegistry {
    languages: HashMap<ParserKind, tree_sitter::Language>,
}

impl ParserRegistry {
    pub fn new() -> Self {
        let languages = ParserKind::all()
            .into_iter()
            .map(|kind| (kind, kind.language()))
            .collect();
        Self { languages }
    }

    /// The grammar registered for `kind`, if any.
    pub fn language(&self, kind: ParserKind) -> Option<&tree_sitter::Language> {
        self.languages.get(&kind)
    }

    /// Number of registered grammars (10).
    pub fn len(&self) -> usize {
        self.languages.len()
    }

    /// True when no grammars are registered (never for [`ParserRegistry::new`]).
    pub fn is_empty(&self) -> bool {
        self.languages.is_empty()
    }

    /// Parse one file into entities + unresolved edges. Never panics on bad
    /// input: oversized/likely-binary/unsupported files yield an empty outcome.
    pub fn parse_file(
        &self,
        path: &Path,
        language: Language,
        source: &[u8],
        ctx: &ParseContext,
    ) -> ExtractionOutcome {
        let Some(kind) = ParserKind::from_language_ext(language, path) else {
            return ExtractionOutcome::default();
        };
        let Some(grammar) = self.languages.get(&kind) else {
            return ExtractionOutcome::default();
        };
        if !extract::is_plausible_source(source) {
            log::debug!(
                "skipping {:?}: oversized or likely-binary input ({} bytes)",
                path,
                source.len()
            );
            return ExtractionOutcome::default();
        }
        // Parse the lossy text so tree-sitter byte ranges align with `src`.
        let src = String::from_utf8_lossy(source).into_owned();
        let mut parser = Parser::new();
        if parser.set_language(grammar).is_err() {
            return ExtractionOutcome::default();
        }
        let Some(tree) = parser.parse(&src, None) else {
            return ExtractionOutcome::default();
        };
        extract::extract(kind, language, path, &src, tree.root_node(), ctx)
    }
}
