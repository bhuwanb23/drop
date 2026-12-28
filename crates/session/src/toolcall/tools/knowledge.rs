//! Knowledge query tools (sub-phase 3.3): thin adapters over the
//! Phase 1 implementations — hybrid search ([`HybridSearcher`])
//! and read tools (`get_entity`/`get_file`/`get_callers` in
//! knowledge::read_tools). Dependencies/schema/listings live in
//! `schema.rs`. Handled failures (not-found, ambiguous, bad args)
//! come back as Ok with guide-shaped error JSON; only
//! infrastructure failures become `Err(ToolError)`.
//!
//! Argument names follow the 2.4 wire catalog in schemas.rs
//! (`entity`, `old_text`-style minimal params); guide aliases
//! (`entity_name`, `include_body`, …) are accepted leniently.

use knowledge::hybrid::{GcdScope, HybridOptions};
use knowledge::read_tools::{self, GetCallersOutcome, GetEntityOutcome};
use serde_json::{json, Value};
use tools::{Tool, ToolContext, ToolError, ToolOutput};

use super::{arg_bool, arg_str, arg_u32, error_output, json_output, ToolServices};

const TOOL: &str = "search_code";

pub struct SearchCodeTool {
    services: ToolServices,
}

impl SearchCodeTool {
    pub fn new(services: ToolServices) -> Self {
        Self { services }
    }
}

impl Tool for SearchCodeTool {
    fn name(&self) -> &str {
        TOOL
    }

    fn execute(&self, arguments: &Value, _ctx: &ToolContext) -> Result<ToolOutput, ToolError> {
        let Some(query) = arg_str(arguments, &["query"]) else {
            return Ok(error_output(
                TOOL,
                "validation",
                "search_code requires a 'query' argument",
                None,
            ));
        };
        let scope = match arg_str(arguments, &["scope"]) {
            Some("bodies") => GcdScope::Bodies,
            Some("files") => GcdScope::Files,
            _ => GcdScope::Signatures,
        };
        let options = HybridOptions {
            limit: arg_u32(arguments, "limit", 10),
            scope,
            ..HybridOptions::default()
        };
        let conn = self.services.lock_conn();
        match self.services.searcher.search(&conn, query, &options) {
            Ok(response) => {
                let results: Vec<Value> = response
                    .results
                    .iter()
                    .map(|r| {
                        json!({
                            "rank": r.rank,
                            "entity_id": r.entity_id,
                            "name": r.name,
                            "qualified_name": r.qualified_name,
                            "entity_type": r.entity_type,
                            "file_path": r.file_path,
                            "line_start": r.line_start,
                            "signature": r.signature,
                            "bm25_score": r.bm25_score,
                            "semantic_score": r.semantic_score,
                            "rrf_score": r.rrf_score,
                            "match_reason": serde_json::to_value(r.match_reason)
                                .unwrap_or(Value::Null),
                        })
                    })
                    .collect();
                Ok(json_output(
                    TOOL,
                    json!({
                        "query": response.query,
                        "total_pool_size": response.total_pool_size,
                        "results": results,
                    }),
                ))
            }
            Err(error) => Err(ToolError::execution(format!("search failed: {error:?}"))),
        }
    }
}

const GET_ENTITY: &str = "get_entity";

pub struct GetEntityTool {
    services: ToolServices,
}

impl GetEntityTool {
    pub fn new(services: ToolServices) -> Self {
        Self { services }
    }
}

impl Tool for GetEntityTool {
    fn name(&self) -> &str {
        GET_ENTITY
    }

    fn execute(&self, arguments: &Value, ctx: &ToolContext) -> Result<ToolOutput, ToolError> {
        let Some(name) = arg_str(arguments, &["name", "entity", "qualified_name"]) else {
            return Ok(error_output(
                GET_ENTITY,
                "validation",
                "get_entity requires a 'name' argument",
                None,
            ));
        };
        let file_path = arg_str(arguments, &["file_path"]);
        let include_body = arg_bool(arguments, "include_body", false);
        let conn = self.services.lock_conn();
        match read_tools::get_entity(
            &conn,
            &ctx.project_root,
            name,
            file_path,
            include_body,
            Some(&self.services.read_cache),
        ) {
            Ok(GetEntityOutcome::One(detail)) => Ok(json_output(
                GET_ENTITY,
                serde_json::to_value(&*detail).unwrap_or(Value::Null),
            )),
            Ok(GetEntityOutcome::Many(matches)) => {
                let qualified: Vec<&str> =
                    matches.iter().map(|m| m.qualified_name.as_str()).collect();
                Ok(json_output(
                    GET_ENTITY,
                    json!({
                        "status": "error",
                        "error_type": "ambiguous",
                        "tool": GET_ENTITY,
                        "message": format!("{} entities match '{name}'", matches.len()),
                        "matches": qualified,
                        "suggestion": "Pass a qualified name or file_path to disambiguate",
                    }),
                ))
            }
            Ok(GetEntityOutcome::NotFound) => Ok(error_output(
                GET_ENTITY,
                "not_found",
                format!("Entity '{name}' not found"),
                Some("Use search_code to locate the entity first"),
            )),
            Err(error) => Err(ToolError::execution(error.to_string())),
        }
    }
}

const GET_FILE: &str = "get_file";

pub struct GetFileTool {
    services: ToolServices,
}

impl GetFileTool {
    pub fn new(services: ToolServices) -> Self {
        Self { services }
    }
}

impl Tool for GetFileTool {
    fn name(&self) -> &str {
        GET_FILE
    }

    fn execute(&self, arguments: &Value, _ctx: &ToolContext) -> Result<ToolOutput, ToolError> {
        let Some(path) = arg_str(arguments, &["path"]) else {
            return Ok(error_output(
                GET_FILE,
                "validation",
                "get_file requires a 'path' argument",
                None,
            ));
        };
        let full = arg_bool(arguments, "full", false);
        let lines = if let (Some(start), Some(end)) = (
            arguments.get("start_line").and_then(Value::as_u64),
            arguments.get("end_line").and_then(Value::as_u64),
        ) {
            Some((
                u32::try_from(start).unwrap_or(u32::MAX),
                u32::try_from(end).unwrap_or(u32::MAX),
            ))
        } else {
            arguments.get("lines").and_then(|range| {
                let start = u32::try_from(range.get("start")?.as_u64()?).ok()?;
                let end = u32::try_from(range.get("end")?.as_u64()?).ok()?;
                Some((start, end))
            })
        };
        let conn = self.services.lock_conn();
        match read_tools::get_file(
            &conn,
            &self.services.read_cache,
            path,
            full,
            lines,
            self.services.file_max_tokens,
        ) {
            Ok(response) => Ok(json_output(
                GET_FILE,
                json!({
                    "path": response.path,
                    "language": response.language,
                    "total_lines": response.total_lines,
                    "content_type": response.content_returned,
                    "content": response.content,
                    "entities":
                        serde_json::to_value(&response.entities_in_file)
                            .unwrap_or(Value::Null),
                    "hash": response.hash,
                }),
            )),
            Err(error) => Ok(error_output(
                GET_FILE,
                "read_error",
                error.to_string(),
                Some("Check the path is relative to the project root"),
            )),
        }
    }
}

const GET_CALLERS: &str = "get_callers";

pub struct GetCallersTool {
    services: ToolServices,
}

impl GetCallersTool {
    pub fn new(services: ToolServices) -> Self {
        Self { services }
    }
}

impl Tool for GetCallersTool {
    fn name(&self) -> &str {
        GET_CALLERS
    }

    fn execute(&self, arguments: &Value, _ctx: &ToolContext) -> Result<ToolOutput, ToolError> {
        let Some(entity) = arg_str(arguments, &["entity", "entity_name", "name"]) else {
            return Ok(error_output(
                GET_CALLERS,
                "validation",
                "get_callers requires an 'entity' argument",
                None,
            ));
        };
        let file_path = arg_str(arguments, &["file_path"]);
        let depth = arg_u32(arguments, "depth", 1);
        let conn = self.services.lock_conn();
        match read_tools::get_callers_tool(&conn, entity, file_path, depth) {
            Ok(GetCallersOutcome::Found(response)) => Ok(json_output(
                GET_CALLERS,
                serde_json::to_value(&response).unwrap_or(Value::Null),
            )),
            Ok(GetCallersOutcome::NotFound) => Ok(error_output(
                GET_CALLERS,
                "not_found",
                format!("Entity '{entity}' not found"),
                Some("Use search_code to locate the entity first"),
            )),
            Ok(GetCallersOutcome::Ambiguous(qualified)) => Ok(json_output(
                GET_CALLERS,
                json!({
                    "status": "error",
                    "error_type": "ambiguous",
                    "tool": GET_CALLERS,
                    "message": format!("{} entities match '{entity}'", qualified.len()),
                    "matches": qualified,
                    "suggestion": "Pass a qualified name or file_path to disambiguate",
                }),
            )),
            Err(error) => Err(ToolError::execution(error.to_string())),
        }
    }
}
