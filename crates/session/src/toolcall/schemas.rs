//! The 16-tool catalog schemas and per-phase authorization (sub-phase
//! 2.4). Definitions double as (a) the wire `tools` array sent to Ollama
//! and (b) the dispatcher's validation source.

use std::sync::OnceLock;

use agent_core::types::Phase;

use crate::ollama::llm::{ParamType, ToolDefinition, ToolParam, ToolParameters};

/// All catalog tool names, in guide order.
pub const ALL_TOOL_NAMES: [&str; 16] = [
    "search_code",
    "get_entity",
    "get_file",
    "get_callers",
    "get_dependencies",
    "get_schema",
    "list_files",
    "run_command",
    "edit_file",
    "create_file",
    "run_tests",
    "git_status",
    "git_diff",
    "git_commit",
    "install_package",
    "task_complete",
];

const READ_ONLY_TOOLS: [&str; 7] = [
    "search_code",
    "get_entity",
    "get_file",
    "get_callers",
    "get_dependencies",
    "get_schema",
    "list_files",
];

const VERIFY_TOOLS: [&str; 7] = [
    "get_entity",
    "get_file",
    "git_status",
    "git_diff",
    "run_tests",
    "run_command",
    "task_complete",
];

/// Tools the model may call in this phase (TRL Stage 0 authorization).
pub fn authorized_tools(phase: Phase) -> &'static [&'static str] {
    match phase {
        Phase::Orient | Phase::Plan => &READ_ONLY_TOOLS,
        Phase::Execute => &ALL_TOOL_NAMES,
        Phase::Verify => &VERIFY_TOOLS,
    }
}

pub fn is_authorized(phase: Phase, tool_name: &str) -> bool {
    authorized_tools(phase).contains(&tool_name)
}

fn param(name: &str, ty: ParamType, description: &str) -> ToolParam {
    ToolParam::new(name, ty, description)
}

fn definition(
    name: &str,
    description: &str,
    properties: Vec<ToolParam>,
    required: &[&str],
) -> ToolDefinition {
    ToolDefinition::new(
        name,
        description,
        ToolParameters::new(properties, required.iter().map(|r| r.to_string()).collect()),
    )
}

fn all_definitions() -> Vec<ToolDefinition> {
    vec![
        definition(
            "search_code",
            "Search the codebase (hybrid BM25 + semantic).",
            vec![
                param("query", ParamType::String, "Search query text."),
                param(
                    "scope",
                    ParamType::String,
                    "Which layer to search: signatures, bodies, or files.",
                )
                .with_enum(vec![
                    "signatures".to_string(),
                    "bodies".to_string(),
                    "files".to_string(),
                ]),
                param("limit", ParamType::Integer, "Max results (1-30).").with_range(1, 30),
            ],
            &["query"],
        ),
        definition(
            "get_entity",
            "Fetch one entity (function/class/struct) by qualified name.",
            vec![param("name", ParamType::String, "Qualified entity name.")],
            &["name"],
        ),
        definition(
            "get_file",
            "Read a file's contents (optionally a line range).",
            vec![
                param("path", ParamType::String, "Project-relative path."),
                param("start_line", ParamType::Integer, "First line (1-based).")
                    .with_range(1, 1_000_000),
                param("end_line", ParamType::Integer, "Last line (inclusive).")
                    .with_range(1, 1_000_000),
            ],
            &["path"],
        ),
        definition(
            "get_callers",
            "List callers of an entity.",
            vec![param("entity", ParamType::String, "Qualified entity name.")],
            &["entity"],
        ),
        definition(
            "get_dependencies",
            "List dependencies of an entity.",
            vec![param("entity", ParamType::String, "Qualified entity name.")],
            &["entity"],
        ),
        definition(
            "get_schema",
            "Query the SAMI schema graph.",
            vec![param("query", ParamType::String, "Schema query text.")],
            &["query"],
        ),
        definition(
            "list_files",
            "List files under a directory.",
            vec![param("path", ParamType::String, "Directory path.")],
            &[],
        ),
        definition(
            "run_command",
            "Run a shell command in the project root.",
            vec![
                param("command", ParamType::String, "Executable or command line."),
                param("args", ParamType::Array, "Argument list."),
            ],
            &["command"],
        ),
        definition(
            "edit_file",
            "Replace old_text with new_text in a file.",
            vec![
                param("path", ParamType::String, "Project-relative path."),
                param("old_text", ParamType::String, "Exact text to replace."),
                param("new_text", ParamType::String, "Replacement text."),
            ],
            &["path", "old_text", "new_text"],
        ),
        definition(
            "create_file",
            "Create a new file with content.",
            vec![
                param("path", ParamType::String, "Project-relative path."),
                param("content", ParamType::String, "File content."),
            ],
            &["path", "content"],
        ),
        definition(
            "run_tests",
            "Run the test suite (optionally filtered).",
            vec![param("filter", ParamType::String, "Test name filter.")],
            &[],
        ),
        definition("git_status", "Show git working-tree status.", vec![], &[]),
        definition(
            "git_diff",
            "Show git diff (optionally staged only).",
            vec![param("staged", ParamType::Boolean, "Only staged changes.")],
            &[],
        ),
        definition(
            "git_commit",
            "Create a git commit.",
            vec![param("message", ParamType::String, "Commit message.")],
            &["message"],
        ),
        definition(
            "install_package",
            "Install a package via the ecosystem manager.",
            vec![
                param("package", ParamType::String, "Package name."),
                param("ecosystem", ParamType::String, "cargo, pip, or npm.").with_enum(vec![
                    "cargo".to_string(),
                    "pip".to_string(),
                    "npm".to_string(),
                ]),
            ],
            &["package"],
        ),
        definition(
            "task_complete",
            "Mark the task complete (VERIFY gate applies).",
            vec![
                param("summary", ParamType::String, "Completion summary."),
                param(
                    "entities_modified",
                    ParamType::Array,
                    "Qualified entity names modified this session (optional).",
                ),
            ],
            &["summary"],
        ),
    ]
}

/// Every catalog definition (wire format source).
pub fn all_tool_definitions() -> &'static Vec<ToolDefinition> {
    static DEFINITIONS: OnceLock<Vec<ToolDefinition>> = OnceLock::new();
    DEFINITIONS.get_or_init(all_definitions)
}

pub fn tool_definition(name: &str) -> Option<ToolDefinition> {
    all_tool_definitions()
        .iter()
        .find(|def| def.name == name)
        .cloned()
}

/// Definitions authorized for the phase — what goes on the wire.
pub fn tool_definitions_for(phase: Phase) -> Vec<ToolDefinition> {
    authorized_tools(phase)
        .iter()
        .filter_map(|name| tool_definition(name))
        .collect()
}
