//! Dependency/schema/listing tools (sub-phase 3.3; split from
//! knowledge.rs for the ≤400-line file rule): `get_dependencies`
//! and `get_schema` over direct SQL on the knowledge graph,
//! `list_files` over the Phase 1 walker. Handled failures return
//! Ok with guide-shaped error JSON.

use serde_json::{json, Value};
use tools::{Tool, ToolContext, ToolError, ToolOutput};

use super::{arg_bool, arg_str, error_output, json_output, ToolServices};

const GET_DEPENDENCIES: &str = "get_dependencies";

pub struct GetDependenciesTool {
    services: ToolServices,
}

impl GetDependenciesTool {
    pub fn new(services: ToolServices) -> Self {
        Self { services }
    }
}

impl Tool for GetDependenciesTool {
    fn name(&self) -> &str {
        GET_DEPENDENCIES
    }

    fn execute(&self, arguments: &Value, _ctx: &ToolContext) -> Result<ToolOutput, ToolError> {
        let Some(entity) = arg_str(arguments, &["entity", "name", "qualified_name"]) else {
            return Ok(error_output(
                GET_DEPENDENCIES,
                "validation",
                "get_dependencies requires an 'entity' argument",
                None,
            ));
        };
        let include_external = arg_bool(arguments, "include_external", false);
        let conn = self.services.lock_conn();
        let matches = knowledge::read_tools::find_entities(&conn, entity, None)
            .map_err(|e| ToolError::execution(e.to_string()))?;
        let target = match matches.len() {
            0 => {
                return Ok(error_output(
                    GET_DEPENDENCIES,
                    "not_found",
                    format!("No entity named '{entity}'"),
                    Some("Use search_code to find the exact name"),
                ));
            }
            1 => &matches[0],
            _ => {
                let qualified: Vec<&str> =
                    matches.iter().map(|m| m.qualified_name.as_str()).collect();
                return Ok(json_output(
                    GET_DEPENDENCIES,
                    json!({
                        "status": "error",
                        "error_type": "ambiguous",
                        "tool": GET_DEPENDENCIES,
                        "message": format!("{} entities match '{entity}'", matches.len()),
                        "matches": qualified,
                        "suggestion": "Pass a qualified name to disambiguate",
                    }),
                ));
            }
        };
        let sql = if include_external {
            "SELECT e.to_entity_id, e.to_qualified_name, e.edge_type \
             FROM entity_edges e WHERE e.from_entity_id = ?1 \
             ORDER BY e.to_qualified_name"
        } else {
            "SELECT e.to_entity_id, e.to_qualified_name, e.edge_type \
             FROM entity_edges e \
             JOIN code_entities c ON c.entity_id = e.to_entity_id \
             WHERE e.from_entity_id = ?1 ORDER BY e.to_qualified_name"
        };
        let dependencies = match conn.prepare(sql) {
            Ok(mut stmt) => stmt
                .query_map(rusqlite::params![target.entity_id], |row| {
                    Ok(json!({
                        "entity_id": row.get::<_, Option<String>>(0)?,
                        "qualified_name": row.get::<_, String>(1)?,
                        "edge_type": row.get::<_, String>(2)?,
                    }))
                })
                .and_then(|rows| rows.collect::<Result<Vec<Value>, _>>()),
            Err(error) => return Err(ToolError::execution(error.to_string())),
        };
        let community_id: Option<i64> = target.community_id;
        let community_name: Option<String> = community_id.and_then(|id| {
            conn.query_row(
                "SELECT name FROM communities WHERE community_id = ?1",
                rusqlite::params![id],
                |row| row.get(0),
            )
            .ok()
        });
        match dependencies {
            Ok(deps) => Ok(json_output(
                GET_DEPENDENCIES,
                json!({
                    "entity": target.qualified_name,
                    "direct_dependencies": deps,
                    "community_id": community_id,
                    "community_name": community_name,
                }),
            )),
            Err(error) => Err(ToolError::execution(error.to_string())),
        }
    }
}

const GET_SCHEMA: &str = "get_schema";

pub struct GetSchemaTool {
    services: ToolServices,
}

impl GetSchemaTool {
    pub fn new(services: ToolServices) -> Self {
        Self { services }
    }
}

fn migration_history(conn: &rusqlite::Connection) -> Vec<Value> {
    // schema_migrations has no per-table linkage (schema.sql):
    // return the recent migration list.
    let migrations = conn
        .prepare(
            "SELECT migration_id, file_path, version_string, version_order, checksum \
             FROM schema_migrations ORDER BY version_order LIMIT 20",
        )
        .and_then(|mut stmt| {
            let rows = stmt.query_map([], |row| {
                Ok(json!({
                    "migration_id": row.get::<_, String>(0)?,
                    "file_path": row.get::<_, String>(1)?,
                    "version_string": row.get::<_, String>(2)?,
                    "version_order": row.get::<_, i64>(3)?,
                    "checksum": row.get::<_, String>(4)?,
                }))
            })?;
            rows.collect::<Result<Vec<Value>, _>>()
        });
    migrations.unwrap_or_default()
}

impl Tool for GetSchemaTool {
    fn name(&self) -> &str {
        GET_SCHEMA
    }

    fn execute(&self, arguments: &Value, _ctx: &ToolContext) -> Result<ToolOutput, ToolError> {
        let Some(query) = arg_str(arguments, &["query", "table", "name"]) else {
            return Ok(error_output(
                GET_SCHEMA,
                "validation",
                "get_schema requires a 'query' argument",
                None,
            ));
        };
        let conn = self.services.lock_conn();
        let lower = query.to_ascii_lowercase();
        if lower.contains("migration") {
            return Ok(json_output(
                GET_SCHEMA,
                json!({ "migration_history": migration_history(&conn) }),
            ));
        }
        let table_detail = arg_str(arguments, &["detail"]).unwrap_or_default();
        let found: Option<(i64, String)> = conn
            .query_row(
                "SELECT table_id, name FROM schema_tables \
                 WHERE name = ?1 COLLATE NOCASE ORDER BY name LIMIT 1",
                rusqlite::params![query],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .or_else(|_| {
                conn.query_row(
                    "SELECT table_id, name FROM schema_tables \
                     WHERE name LIKE ?1 ORDER BY name LIMIT 1",
                    rusqlite::params![format!("%{query}%")],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
            })
            .ok();
        let Some((table_id, table_name)) = found else {
            // Overview: every known table with its column count.
            let overview = conn
                .prepare(
                    "SELECT t.name, t.schema_name, COUNT(c.column_id) \
                     FROM schema_tables t \
                     LEFT JOIN schema_columns c ON c.table_id = t.table_id \
                     GROUP BY t.table_id ORDER BY t.name",
                )
                .and_then(|mut stmt| {
                    stmt.query_map([], |row| {
                        Ok(json!({
                            "name": row.get::<_, String>(0)?,
                            "schema": row.get::<_, String>(1)?,
                            "column_count": row.get::<_, i64>(2)?,
                        }))
                    })
                    .and_then(|rows| rows.collect::<Result<Vec<Value>, _>>())
                });
            return match overview {
                Ok(tables) => Ok(json_output(GET_SCHEMA, json!({ "tables": tables }))),
                Err(error) => Err(ToolError::execution(error.to_string())),
            };
        };
        let columns = conn
            .prepare(
                "SELECT name, data_type, nullable, is_primary_key, position \
                 FROM schema_columns WHERE table_id = ?1 ORDER BY position",
            )
            .and_then(|mut stmt| {
                stmt.query_map(rusqlite::params![table_id], |row| {
                    Ok(json!({
                        "name": row.get::<_, String>(0)?,
                        "data_type": row.get::<_, String>(1)?,
                        "nullable": row.get::<_, i64>(2)? != 0,
                        "is_primary_key": row.get::<_, i64>(3)? != 0,
                        "position": row.get::<_, i64>(4)?,
                    }))
                })
                .and_then(|rows| rows.collect::<Result<Vec<Value>, _>>())
            })
            .map_err(|e| ToolError::execution(e.to_string()))?;
        let mut result = json!({
            "table": table_name,
            "columns": columns,
        });
        if table_detail != "summary" {
            let constraints = conn
                .prepare(
                    "SELECT name, constraint_type, column_ids FROM schema_constraints \
                     WHERE table_id = ?1 ORDER BY name",
                )
                .and_then(|mut stmt| {
                    stmt.query_map(rusqlite::params![table_id], |row| {
                        Ok(json!({
                            "name": row.get::<_, String>(0)?,
                            "constraint_type": row.get::<_, String>(1)?,
                            "column_ids": row.get::<_, String>(2)?,
                        }))
                    })
                    .and_then(|rows| rows.collect::<Result<Vec<Value>, _>>())
                })
                .map_err(|e| ToolError::execution(e.to_string()))?;
            result["constraints"] = json!(constraints);
        }
        Ok(json_output(GET_SCHEMA, result))
    }
}

const LIST_FILES: &str = "list_files";
/// Cap on returned entries (walker results on huge repos).
const LIST_FILES_CAP: usize = 1_000;

pub struct ListFilesTool;

impl ListFilesTool {
    /// Uniform construction with the other tools (the walker
    /// needs no held services).
    pub fn new(_services: ToolServices) -> Self {
        Self
    }
}

impl Tool for ListFilesTool {
    fn name(&self) -> &str {
        LIST_FILES
    }

    fn execute(&self, arguments: &Value, ctx: &ToolContext) -> Result<ToolOutput, ToolError> {
        let subdir = arg_str(arguments, &["path"]).unwrap_or(".");
        let pattern = arg_str(arguments, &["pattern"]);
        let (items, _stats) = knowledge::walker::walk(&ctx.project_root);
        let prefix = if subdir == "." {
            String::new()
        } else {
            format!("{}/", subdir.trim_matches('/'))
        };
        let mut files: Vec<Value> = Vec::new();
        let mut truncated = false;
        for item in items {
            let rel = item.rel_path.to_string_lossy().replace('\\', "/");
            if !prefix.is_empty() && !rel.starts_with(&prefix) {
                continue;
            }
            if let Some(pattern) = pattern {
                if !rel.contains(pattern) {
                    continue;
                }
            }
            if files.len() >= LIST_FILES_CAP {
                truncated = true;
                break;
            }
            let language = knowledge::read_tools::language_for_path(&rel);
            files.push(json!({ "path": rel, "language": language }));
        }
        let count = files.len();
        Ok(json_output(
            LIST_FILES,
            json!({ "files": files, "count": count, "truncated": truncated }),
        ))
    }
}
