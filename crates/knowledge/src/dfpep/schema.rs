//! Schema-graph integration (split from dfpep.rs): when a primary
//! is an ORM model or the intent is `SchemaChange`, pull in FK
//! impact, affected tables' ORM models, the migration-required
//! item, and query-ish code that may reference the tables.

use super::traverse::{load_entity, to_dfpep_entity};
use super::*;
use rusqlite::OptionalExtension;
use std::collections::HashSet;

fn table_row(
    conn: &rusqlite::Connection,
    table_name: &str,
) -> Result<Option<(String, bool)>, rusqlite::Error> {
    let row = conn
        .query_row(
            "SELECT table_id, has_drift FROM schema_tables WHERE name = ?1 \
             ORDER BY schema_name != 'public' LIMIT 1",
            [table_name],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? != 0)),
        )
        .optional()?;
    Ok(row)
}

fn orm_models_for_table(
    conn: &rusqlite::Connection,
    table_name: &str,
) -> Result<Vec<String>, rusqlite::Error> {
    let mut stmt = conn.prepare(
        "SELECT from_entity_id FROM entity_edges \
         WHERE edge_type = 'Migrates' AND to_qualified_name = ?1",
    )?;
    let rows = stmt.query_map([table_name], |r| r.get::<_, String>(0))?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

fn tables_for_model(
    conn: &rusqlite::Connection,
    entity_id: &str,
) -> Result<Vec<String>, rusqlite::Error> {
    let mut stmt = conn.prepare(
        "SELECT to_qualified_name FROM entity_edges \
         WHERE from_entity_id = ?1 AND edge_type = 'Migrates'",
    )?;
    let rows = stmt.query_map([entity_id], |r| r.get::<_, String>(0))?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

/// Entities in query-ish files whose signature references the table.
fn query_entities_for_table(
    conn: &rusqlite::Connection,
    table_name: &str,
) -> Result<Vec<String>, rusqlite::Error> {
    let pattern = format!("%{table_name}%");
    let mut stmt = conn.prepare(
        "SELECT entity_id FROM code_entities \
         WHERE (lower(file_path) LIKE '%quer%' OR lower(file_path) LIKE '%dao%' \
                OR lower(file_path) LIKE '%repositor%') \
         AND (signature LIKE ?1 OR qualified_name LIKE ?1) LIMIT 25",
    )?;
    let rows = stmt.query_map([&pattern], |r| r.get::<_, String>(0))?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

pub(super) fn integrate(
    conn: &rusqlite::Connection,
    seeds: &[Seed],
    entities: &mut Vec<DFPEPEntity>,
    warnings: &mut Vec<String>,
) -> Result<Vec<SchemaItem>, rusqlite::Error> {
    let mut items: Vec<SchemaItem> = Vec::new();
    let mut known: HashSet<String> = entities.iter().map(|e| e.entity_id.clone()).collect();
    let mut extras: Vec<DFPEPEntity> = Vec::new();
    // (table_name, requires_migration)
    let mut affected: Vec<(String, bool)> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for seed in seeds {
        let mut tables = tables_for_model(conn, &seed.entity_id)?;
        if tables.is_empty() && seed.intent == ChangeIntent::SchemaChange {
            if let Some(raw) = load_entity(conn, &seed.entity_id)? {
                let candidate = raw
                    .qualified_name
                    .rsplit("::")
                    .next()
                    .unwrap_or("")
                    .to_lowercase();
                if !candidate.is_empty() && table_row(conn, &candidate)?.is_some() {
                    tables.push(candidate);
                }
            }
        }
        for table in tables {
            if seen.insert(table.clone()) {
                affected.push((table, seed.intent == ChangeIntent::SchemaChange));
            }
        }
    }
    for (table, needs_migration) in &affected {
        let Some((table_id, has_drift)) = table_row(conn, table)? else {
            warnings.push(format!("Schema table not found: {table}"));
            continue;
        };
        if has_drift {
            warnings.push(format!(
                "Schema drift detected on table {table} — live database differs from composed schema"
            ));
        }
        if *needs_migration {
            items.push(SchemaItem {
                item_type: SchemaItemType::MigrationRequired,
                description: format!("Migration required for table {table}"),
                table_name: Some(table.clone()),
                migration_description: Some(format!(
                    "Schema change on {table} requires a migration file"
                )),
            });
            let synthetic_id = format!("migration:{table}");
            if known.insert(synthetic_id.clone()) {
                extras.push(DFPEPEntity {
                    entity_id: synthetic_id.clone(),
                    qualified_name: synthetic_id,
                    entity_type: "Migration".to_string(),
                    file_path: PathBuf::new(),
                    language: Language::Unknown,
                    community_id: 0,
                    community_name: "isolated".to_string(),
                    dependency_tier: DependencyTier::A,
                    must_edit: true,
                    change_reason: ChangeReason::MigrationRequired,
                    change_reason_description:
                        "A migration file must be created for this schema change".to_string(),
                    topological_position: 0,
                    parallel_group_id: 0,
                    depth_from_primary: 1,
                    leading_edge_type: EdgeType::Migrates,
                    leading_edge_confidence: 1.0,
                    signature: String::new(),
                    is_test: false,
                });
            }
        }
        // FK impact: tables referencing this one.
        let mut referencing: HashSet<String> = HashSet::new();
        for fk in crate::sami::foreign_keys_referencing(conn, &table_id)? {
            if fk.from_table_name != *table {
                referencing.insert(fk.from_table_name);
            }
        }
        for ref_table in &referencing {
            items.push(SchemaItem {
                item_type: SchemaItemType::TableAffected,
                description: format!(
                    "Table {ref_table} references {table} via foreign key — data and constraints may need migration"
                ),
                table_name: Some(ref_table.clone()),
                migration_description: None,
            });
            for model_id in orm_models_for_table(conn, ref_table)? {
                if known.contains(&model_id) {
                    continue;
                }
                if let Some(raw) = load_entity(conn, &model_id)? {
                    known.insert(model_id.clone());
                    extras.push(to_dfpep_entity(
                        &raw,
                        DependencyTier::B,
                        ChangeReason::SchemaOrmUpdate,
                        format!(
                            "{} maps table {ref_table} which references {table} — update model for the schema change",
                            raw.qualified_name
                        ),
                        1,
                        EdgeType::Migrates,
                        1.0,
                    ));
                }
            }
        }
        // Raw-SQL query code referencing the table.
        for entity_id in query_entities_for_table(conn, table)? {
            if known.contains(&entity_id) {
                continue;
            }
            if let Some(raw) = load_entity(conn, &entity_id)? {
                known.insert(entity_id.clone());
                extras.push(to_dfpep_entity(
                    &raw,
                    DependencyTier::C,
                    ChangeReason::QueryReviewUpdate,
                    format!(
                        "{} may contain queries referencing table {table} — review raw SQL",
                        raw.qualified_name
                    ),
                    1,
                    EdgeType::References,
                    0.5,
                ));
            }
        }
    }
    entities.extend(extras);
    Ok(items)
}
