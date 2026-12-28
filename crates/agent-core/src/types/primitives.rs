use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::macros::str_enum;

/// Execution phase. Order matters: Orient before Plan before Execute before Verify.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Phase {
    Orient,
    Plan,
    Execute,
    Verify,
}

str_enum!(Phase {
    Orient => "ORIENT",
    Plan => "PLAN",
    Execute => "EXECUTE",
    Verify => "VERIFY",
});

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "PascalCase")]
pub enum TaskComplexity {
    Simple,
    Moderate,
    Complex,
}

str_enum!(TaskComplexity {
    Simple => "Simple",
    Moderate => "Moderate",
    Complex => "Complex",
});

/// Budget health. Moves one way only: Nominal -> Warning -> Critical -> Exhausted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum BudgetState {
    Nominal,
    Warning,
    Critical,
    Exhausted,
}

str_enum!(BudgetState {
    Nominal => "NOMINAL",
    Warning => "WARNING",
    Critical => "CRITICAL",
    Exhausted => "EXHAUSTED",
});

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub enum ChangeType {
    Fix,
    Feature,
    Refactor,
    Test,
    Migration,
    Config,
    Dependency,
    Documentation,
    Chore,
}

str_enum!(ChangeType {
    Fix => "Fix",
    Feature => "Feature",
    Refactor => "Refactor",
    Test => "Test",
    Migration => "Migration",
    Config => "Config",
    Dependency => "Dependency",
    Documentation => "Documentation",
    Chore => "Chore",
});

impl ChangeType {
    /// Conventional Commits prefix for this change type.
    pub fn conventional_prefix(self) -> &'static str {
        match self {
            ChangeType::Fix => "fix:",
            ChangeType::Feature => "feat:",
            ChangeType::Refactor => "refactor:",
            ChangeType::Test => "test:",
            ChangeType::Migration => "chore(migration):",
            ChangeType::Config => "chore(config):",
            ChangeType::Dependency => "deps:",
            ChangeType::Documentation => "docs:",
            ChangeType::Chore => "chore:",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EdgeType {
    #[serde(rename = "Calls")]
    Calls,
    #[serde(rename = "Imports")]
    Imports,
    #[serde(rename = "Implements")]
    Implements,
    #[serde(rename = "Tests")]
    Tests,
    #[serde(rename = "Extends")]
    Extends,
    #[serde(rename = "Uses")]
    Uses,
    #[serde(rename = "References")]
    References,
    #[serde(rename = "Migrates")]
    Migrates,
}

str_enum!(EdgeType {
    Calls => "Calls",
    Imports => "Imports",
    Implements => "Implements",
    Tests => "Tests",
    Extends => "Extends",
    Uses => "Uses",
    References => "References",
    Migrates => "Migrates",
});

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EntityType {
    #[serde(rename = "Function")]
    Function,
    #[serde(rename = "Method")]
    Method,
    #[serde(rename = "Struct")]
    Struct,
    #[serde(rename = "Enum")]
    Enum,
    #[serde(rename = "Trait")]
    Trait,
    #[serde(rename = "Impl")]
    Impl,
    #[serde(rename = "Module")]
    Module,
    #[serde(rename = "Const")]
    Const,
    #[serde(rename = "Static")]
    Static,
    #[serde(rename = "TypeAlias")]
    TypeAlias,
    #[serde(rename = "Macro")]
    Macro,
    #[serde(rename = "Class")]
    Class,
    #[serde(rename = "Interface")]
    Interface,
    #[serde(rename = "Property")]
    Property,
    #[serde(rename = "Constructor")]
    Constructor,
}

str_enum!(EntityType {
    Function => "Function",
    Method => "Method",
    Struct => "Struct",
    Enum => "Enum",
    Trait => "Trait",
    Impl => "Impl",
    Module => "Module",
    Const => "Const",
    Static => "Static",
    TypeAlias => "TypeAlias",
    Macro => "Macro",
    Class => "Class",
    Interface => "Interface",
    Property => "Property",
    Constructor => "Constructor",
});

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    Rust,
    Python,
    TypeScript,
    JavaScript,
    Go,
    Java,
    C,
    Cpp,
    Ruby,
    Toml,
    Json,
    Yaml,
    Sql,
    Html,
    Css,
    #[default]
    Unknown,
}

impl Language {
    pub fn from_extension(ext: &str) -> Language {
        match ext.trim_start_matches('.').to_lowercase().as_str() {
            "rs" => Language::Rust,
            "py" => Language::Python,
            "ts" | "tsx" => Language::TypeScript,
            "js" | "jsx" => Language::JavaScript,
            "go" => Language::Go,
            "java" => Language::Java,
            "c" | "h" => Language::C,
            "cpp" | "cc" | "hh" => Language::Cpp,
            "rb" => Language::Ruby,
            "toml" => Language::Toml,
            "json" => Language::Json,
            "yaml" | "yml" => Language::Yaml,
            "sql" => Language::Sql,
            "html" | "htm" => Language::Html,
            "css" | "scss" | "sass" | "less" => Language::Css,
            _ => Language::Unknown,
        }
    }
}

str_enum!(Language {
    Rust => "rust",
    Python => "python",
    TypeScript => "typescript",
    JavaScript => "javascript",
    Go => "go",
    Java => "java",
    C => "c",
    Cpp => "cpp",
    Ruby => "ruby",
    Toml => "toml",
    Json => "json",
    Yaml => "yaml",
    Sql => "sql",
    Html => "html",
    Css => "css",
    Unknown => "unknown",
});

/// Finding severity. Declared low to high so derived Ord gives Blocker > Warning > Info.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Severity {
    Info,
    Warning,
    Blocker,
}

str_enum!(Severity {
    Info => "INFO",
    Warning => "WARNING",
    Blocker => "BLOCKER",
});

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FailureClass {
    NewFailure,
    PreExisting,
    NewlyFlaky,
    KnownFlaky,
}

str_enum!(FailureClass {
    NewFailure => "NEW_FAILURE",
    PreExisting => "PRE_EXISTING",
    NewlyFlaky => "NEWLY_FLAKY",
    KnownFlaky => "KNOWN_FLAKY",
});

/// Error source layer. Letters match the `action_trace.esce_layer` column.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EsceLayer {
    #[serde(rename = "C")]
    Code,
    #[serde(rename = "E")]
    Environment,
    #[serde(rename = "D")]
    Dependency,
    #[serde(rename = "N")]
    Network,
}

str_enum!(EsceLayer {
    Code => "C",
    Environment => "E",
    Dependency => "D",
    Network => "N",
});
