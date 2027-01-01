//! Schema migrations that run before the current schema is re-applied.

use rusqlite::Connection;

use super::{DbError, SCHEMA_VERSION};

/// Bring an older database up to `SCHEMA_VERSION`.
pub fn migrate(conn: &Connection, from: i64) -> Result<(), DbError> {
    if from == SCHEMA_VERSION {
        return Ok(());
    }
    if from == 1 {
        migrate_v1_to_v2(conn)?;
        migrate_v2_to_v3(conn)?;
        migrate_v3_to_v4(conn)?;
        migrate_v4_to_v5(conn)?;
        migrate_v5_to_v6(conn)?;
        migrate_v6_to_v7(conn)?;
        migrate_v7_to_v8(conn)?;
        migrate_v8_to_v9(conn)?;
        migrate_v9_to_v10(conn)?;
        migrate_v10_to_v11(conn)?;
        migrate_v11_to_v12(conn)?;
        migrate_v12_to_v13(conn)?;
        migrate_v13_to_v14(conn)?;
        migrate_v14_to_v15(conn)?;
        migrate_v15_to_v16(conn)?;
        migrate_v16_to_v17(conn)?;
        migrate_v17_to_v18(conn)?;
        migrate_v18_to_v19(conn)?;
        return Ok(());
    }
    if from == 2 {
        migrate_v2_to_v3(conn)?;
        migrate_v3_to_v4(conn)?;
        migrate_v4_to_v5(conn)?;
        migrate_v5_to_v6(conn)?;
        migrate_v6_to_v7(conn)?;
        migrate_v7_to_v8(conn)?;
        migrate_v8_to_v9(conn)?;
        migrate_v9_to_v10(conn)?;
        migrate_v10_to_v11(conn)?;
        migrate_v11_to_v12(conn)?;
        migrate_v12_to_v13(conn)?;
        migrate_v13_to_v14(conn)?;
        migrate_v14_to_v15(conn)?;
        migrate_v15_to_v16(conn)?;
        migrate_v16_to_v17(conn)?;
        migrate_v17_to_v18(conn)?;
        migrate_v18_to_v19(conn)?;
        return Ok(());
    }
    if from == 3 {
        migrate_v3_to_v4(conn)?;
        migrate_v4_to_v5(conn)?;
        migrate_v5_to_v6(conn)?;
        migrate_v6_to_v7(conn)?;
        migrate_v7_to_v8(conn)?;
        migrate_v8_to_v9(conn)?;
        migrate_v9_to_v10(conn)?;
        migrate_v10_to_v11(conn)?;
        migrate_v11_to_v12(conn)?;
        migrate_v12_to_v13(conn)?;
        migrate_v13_to_v14(conn)?;
        migrate_v14_to_v15(conn)?;
        migrate_v15_to_v16(conn)?;
        migrate_v16_to_v17(conn)?;
        migrate_v17_to_v18(conn)?;
        migrate_v18_to_v19(conn)?;
        return Ok(());
    }
    if from == 4 {
        migrate_v4_to_v5(conn)?;
        migrate_v5_to_v6(conn)?;
        migrate_v6_to_v7(conn)?;
        migrate_v7_to_v8(conn)?;
        migrate_v8_to_v9(conn)?;
        migrate_v9_to_v10(conn)?;
        migrate_v10_to_v11(conn)?;
        migrate_v11_to_v12(conn)?;
        migrate_v12_to_v13(conn)?;
        migrate_v13_to_v14(conn)?;
        migrate_v14_to_v15(conn)?;
        migrate_v15_to_v16(conn)?;
        migrate_v16_to_v17(conn)?;
        migrate_v17_to_v18(conn)?;
        migrate_v18_to_v19(conn)?;
        return Ok(());
    }
    if from == 5 {
        migrate_v5_to_v6(conn)?;
        migrate_v6_to_v7(conn)?;
        migrate_v7_to_v8(conn)?;
        migrate_v8_to_v9(conn)?;
        migrate_v9_to_v10(conn)?;
        migrate_v10_to_v11(conn)?;
        migrate_v11_to_v12(conn)?;
        migrate_v12_to_v13(conn)?;
        migrate_v13_to_v14(conn)?;
        migrate_v14_to_v15(conn)?;
        migrate_v15_to_v16(conn)?;
        migrate_v16_to_v17(conn)?;
        migrate_v17_to_v18(conn)?;
        migrate_v18_to_v19(conn)?;
        return Ok(());
    }
    if from == 6 {
        migrate_v6_to_v7(conn)?;
        migrate_v7_to_v8(conn)?;
        migrate_v8_to_v9(conn)?;
        migrate_v9_to_v10(conn)?;
        migrate_v10_to_v11(conn)?;
        migrate_v11_to_v12(conn)?;
        migrate_v12_to_v13(conn)?;
        migrate_v13_to_v14(conn)?;
        migrate_v14_to_v15(conn)?;
        migrate_v15_to_v16(conn)?;
        migrate_v16_to_v17(conn)?;
        migrate_v17_to_v18(conn)?;
        migrate_v18_to_v19(conn)?;
        return Ok(());
    }
    if from == 7 {
        migrate_v7_to_v8(conn)?;
        migrate_v8_to_v9(conn)?;
        migrate_v9_to_v10(conn)?;
        migrate_v10_to_v11(conn)?;
        migrate_v11_to_v12(conn)?;
        migrate_v12_to_v13(conn)?;
        migrate_v13_to_v14(conn)?;
        migrate_v14_to_v15(conn)?;
        migrate_v15_to_v16(conn)?;
        migrate_v16_to_v17(conn)?;
        migrate_v17_to_v18(conn)?;
        migrate_v18_to_v19(conn)?;
        return Ok(());
    }
    if from == 8 {
        migrate_v8_to_v9(conn)?;
        migrate_v9_to_v10(conn)?;
        migrate_v10_to_v11(conn)?;
        migrate_v11_to_v12(conn)?;
        migrate_v12_to_v13(conn)?;
        migrate_v13_to_v14(conn)?;
        migrate_v14_to_v15(conn)?;
        migrate_v15_to_v16(conn)?;
        migrate_v16_to_v17(conn)?;
        migrate_v17_to_v18(conn)?;
        migrate_v18_to_v19(conn)?;
        return Ok(());
    }
    if from == 9 {
        migrate_v9_to_v10(conn)?;
        migrate_v10_to_v11(conn)?;
        migrate_v11_to_v12(conn)?;
        migrate_v12_to_v13(conn)?;
        migrate_v13_to_v14(conn)?;
        migrate_v14_to_v15(conn)?;
        migrate_v15_to_v16(conn)?;
        migrate_v16_to_v17(conn)?;
        migrate_v17_to_v18(conn)?;
        migrate_v18_to_v19(conn)?;
        return Ok(());
    }
    if from == 10 {
        migrate_v10_to_v11(conn)?;
        migrate_v11_to_v12(conn)?;
        migrate_v12_to_v13(conn)?;
        migrate_v13_to_v14(conn)?;
        migrate_v14_to_v15(conn)?;
        migrate_v15_to_v16(conn)?;
        migrate_v16_to_v17(conn)?;
        migrate_v17_to_v18(conn)?;
        migrate_v18_to_v19(conn)?;
        return Ok(());
    }
    if from == 11 {
        migrate_v11_to_v12(conn)?;
        migrate_v12_to_v13(conn)?;
        migrate_v13_to_v14(conn)?;
        migrate_v14_to_v15(conn)?;
        migrate_v15_to_v16(conn)?;
        migrate_v16_to_v17(conn)?;
        migrate_v17_to_v18(conn)?;
        migrate_v18_to_v19(conn)?;
        return Ok(());
    }
    if from == 12 {
        migrate_v12_to_v13(conn)?;
        migrate_v13_to_v14(conn)?;
        migrate_v14_to_v15(conn)?;
        migrate_v15_to_v16(conn)?;
        migrate_v16_to_v17(conn)?;
        migrate_v17_to_v18(conn)?;
        migrate_v18_to_v19(conn)?;
        return Ok(());
    }
    if from == 13 {
        migrate_v13_to_v14(conn)?;
        migrate_v14_to_v15(conn)?;
        migrate_v15_to_v16(conn)?;
        migrate_v16_to_v17(conn)?;
        migrate_v17_to_v18(conn)?;
        migrate_v18_to_v19(conn)?;
        return Ok(());
    }
    if from == 14 {
        migrate_v14_to_v15(conn)?;
        migrate_v15_to_v16(conn)?;
        migrate_v16_to_v17(conn)?;
        migrate_v17_to_v18(conn)?;
        migrate_v18_to_v19(conn)?;
        return Ok(());
    }
    if from == 15 {
        migrate_v15_to_v16(conn)?;
        migrate_v16_to_v17(conn)?;
        migrate_v17_to_v18(conn)?;
        migrate_v18_to_v19(conn)?;
        return Ok(());
    }
    if from == 16 {
        migrate_v16_to_v17(conn)?;
        migrate_v17_to_v18(conn)?;
        migrate_v18_to_v19(conn)?;
        return Ok(());
    }
    if from == 17 {
        migrate_v17_to_v18(conn)?;
        migrate_v18_to_v19(conn)?;
        return Ok(());
    }
    if from == 18 {
        migrate_v18_to_v19(conn)?;
        return Ok(());
    }
    if from == 19 {
        migrate_v19_to_v20(conn)?;
        return Ok(());
    }
    if from == 20 {
        migrate_v20_to_v21(conn)?;
        return Ok(());
    }
    if from == 21 {
        migrate_v21_to_v22(conn)?;
        migrate_v22_to_v23(conn)?;
        migrate_v23_to_v24(conn)?;
        migrate_v24_to_v25(conn)?;
        return Ok(());
    }
    if from == 22 {
        migrate_v22_to_v23(conn)?;
        migrate_v23_to_v24(conn)?;
        migrate_v24_to_v25(conn)?;
        return Ok(());
    }
    if from == 23 {
        migrate_v23_to_v24(conn)?;
        migrate_v24_to_v25(conn)?;
        return Ok(());
    }
    if from == 24 {
        migrate_v24_to_v25(conn)?;
        return Ok(());
    }
    if from == 25 {
        migrate_v25_to_v26(conn)?;
        return Ok(());
    }
    if from == 26 {
        migrate_v26_to_v27(conn)?;
        migrate_v27_to_v28(conn)?;
        return Ok(());
    }
    if from == 27 {
        migrate_v27_to_v28(conn)?;
        return Ok(());
    }
    Err(DbError::OlderSchema {
        found: from,
        expected: SCHEMA_VERSION,
    })
}

/// Version 2 rebuilds `action_trace` with the extra columns and action types.
/// SQLite cannot alter a CHECK constraint, so the table is copied and swapped.
fn migrate_v1_to_v2(conn: &Connection) -> Result<(), DbError> {
    conn.execute_batch("PRAGMA foreign_keys = OFF;")?;
    let result = (|| -> Result<(), DbError> {
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(
            "ALTER TABLE action_trace RENAME TO action_trace_v1;
             CREATE TABLE action_trace (
                trace_id          TEXT PRIMARY KEY,
                session_id        TEXT    NOT NULL REFERENCES sessions(session_id),
                turn_number       INTEGER NOT NULL,
                sequence_number   INTEGER NOT NULL DEFAULT 0,
                phase             TEXT    NOT NULL,
                action_type       TEXT    NOT NULL CHECK (action_type IN (
                                    'TOOL_CALL', 'TOOL_RESULT', 'MODEL_RESPONSE', 'SIM_CHECK',
                                    'EIL_FINDING', 'VIS_FINDING', 'BUDGET_EVENT', 'PHASE_TRANSITION',
                                    'COMPACTION', 'CHECKPOINT', 'IMPOSSIBILITY_DECLARATION',
                                    'USER_OVERRIDE', 'SESSION_START', 'SESSION_END')),
                tool_name         TEXT,
                tool_call_id      TEXT,
                tool_input        TEXT,
                tool_output       TEXT,
                payload           TEXT,
                evidence_hash     TEXT,
                esce_layer        TEXT    CHECK (esce_layer IN ('C', 'D', 'E', 'N')),
                sim_check         TEXT,
                sim_verdict       TEXT    CHECK (sim_verdict IN ('PASS', 'WARN', 'BLOCK', 'CHECKPOINT')),
                pevg_score        REAL,
                forward_signals   INTEGER,
                backward_signals  INTEGER,
                tokens_this_turn  INTEGER,
                duration_ms       INTEGER,
                created_at        INTEGER NOT NULL,
                notes             TEXT
             );
             INSERT INTO action_trace (
                trace_id, session_id, turn_number, sequence_number, phase, action_type,
                tool_name, tool_call_id, tool_input, tool_output, payload, evidence_hash,
                esce_layer, sim_check, sim_verdict, pevg_score, forward_signals,
                backward_signals, tokens_this_turn, duration_ms, created_at, notes
             )
             SELECT trace_id, session_id, turn_number, 0, phase, action_type,
                tool_name, NULL, tool_input, tool_output, NULL, evidence_hash,
                esce_layer, sim_check, sim_verdict, pevg_score, forward_signals,
                backward_signals, tokens_this_turn, duration_ms, created_at, notes
             FROM action_trace_v1;
             DROP TABLE action_trace_v1;
             UPDATE _schema_meta SET schema_version = 2 WHERE id = 1;",
        )?;
        tx.commit()?;
        Ok(())
    })();
    let _ = conn.execute_batch("PRAGMA foreign_keys = ON;");
    result
}

/// Version 3 widens the `code_entities.entity_type` CHECK from 9 to all 15
/// `EntityType` strings. SQLite cannot alter a CHECK constraint, so the table
/// is rebuilt. `legacy_alter_table` keeps `entity_edges`/`entity_embeddings`/
/// `tig_snapshots` FKs pointing at the name `code_entities` while it is swapped.
fn migrate_v2_to_v3(conn: &Connection) -> Result<(), DbError> {
    conn.execute_batch("PRAGMA foreign_keys = OFF; PRAGMA legacy_alter_table = ON;")?;
    let result = (|| -> Result<(), DbError> {
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(
            "DROP TRIGGER IF EXISTS code_entities_ai;
             DROP TRIGGER IF EXISTS code_entities_ad;
             DROP TRIGGER IF EXISTS code_entities_au;
             ALTER TABLE code_entities RENAME TO code_entities_v2;
             CREATE TABLE code_entities (
                entity_id      TEXT PRIMARY KEY,
                name           TEXT    NOT NULL,
                qualified_name TEXT    NOT NULL,
                entity_type    TEXT    NOT NULL CHECK (entity_type IN (
                                 'Function', 'Method', 'Struct', 'Enum', 'Trait', 'Impl',
                                 'Module', 'Const', 'Static', 'TypeAlias', 'Macro',
                                 'Class', 'Interface', 'Property', 'Constructor')),
                file_path      TEXT    NOT NULL,
                line_start     INTEGER NOT NULL,
                line_end       INTEGER NOT NULL,
                language       TEXT    NOT NULL,
                signature      TEXT    NOT NULL,
                body_hash      TEXT,
                community_id   INTEGER,
                is_test        INTEGER NOT NULL DEFAULT 0,
                is_derived     INTEGER NOT NULL DEFAULT 0,
                is_public      INTEGER NOT NULL DEFAULT 1,
                doc_comment    TEXT,
                indexed_at     INTEGER NOT NULL,
                git_commit     TEXT    NOT NULL,
                UNIQUE (qualified_name, git_commit)
             );
             INSERT INTO code_entities (
                entity_id, name, qualified_name, entity_type, file_path, line_start,
                line_end, language, signature, body_hash, community_id, is_test,
                is_derived, is_public, doc_comment, indexed_at, git_commit
             )
             SELECT entity_id, name, qualified_name, entity_type, file_path, line_start,
                line_end, language, signature, body_hash, community_id, is_test,
                is_derived, is_public, doc_comment, indexed_at, git_commit
             FROM code_entities_v2;
             DROP TABLE code_entities_v2;
             CREATE INDEX IF NOT EXISTS idx_code_entities_file ON code_entities(file_path);
             CREATE INDEX IF NOT EXISTS idx_code_entities_name ON code_entities(name);
             CREATE INDEX IF NOT EXISTS idx_code_entities_type ON code_entities(entity_type);
             CREATE INDEX IF NOT EXISTS idx_code_entities_community ON code_entities(community_id);
             CREATE INDEX IF NOT EXISTS idx_code_entities_test_lang ON code_entities(is_test, language);
             CREATE INDEX IF NOT EXISTS idx_code_entities_derived ON code_entities(is_derived);
             INSERT INTO code_entities_fts(code_entities_fts) VALUES('rebuild');
             CREATE TRIGGER IF NOT EXISTS code_entities_ai AFTER INSERT ON code_entities BEGIN
                INSERT INTO code_entities_fts(rowid, name, qualified_name, signature, doc_comment)
                VALUES (new.rowid, new.name, new.qualified_name, new.signature, new.doc_comment);
             END;
             CREATE TRIGGER IF NOT EXISTS code_entities_ad AFTER DELETE ON code_entities BEGIN
                INSERT INTO code_entities_fts(code_entities_fts, rowid, name, qualified_name, signature, doc_comment)
                VALUES ('delete', old.rowid, old.name, old.qualified_name, old.signature, old.doc_comment);
             END;
             CREATE TRIGGER IF NOT EXISTS code_entities_au AFTER UPDATE ON code_entities BEGIN
                INSERT INTO code_entities_fts(code_entities_fts, rowid, name, qualified_name, signature, doc_comment)
                VALUES ('delete', old.rowid, old.name, old.qualified_name, old.signature, old.doc_comment);
                INSERT INTO code_entities_fts(rowid, name, qualified_name, signature, doc_comment)
                VALUES (new.rowid, new.name, new.qualified_name, new.signature, new.doc_comment);
             END;
             UPDATE _schema_meta SET schema_version = 3 WHERE id = 1;",
        )?;
        tx.commit()?;
        Ok(())
    })();
    let _ = conn.execute_batch("PRAGMA legacy_alter_table = OFF; PRAGMA foreign_keys = ON;");
    result
}

/// Version 4 adds the incremental indexer's tables (sub-phase 1.2):
/// `file_index_cache` and `unresolved_edges`. Pure additions — no rebuild.
fn migrate_v3_to_v4(conn: &Connection) -> Result<(), DbError> {
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS file_index_cache (
            file_path    TEXT PRIMARY KEY,
            file_hash    TEXT    NOT NULL,
            git_commit   TEXT    NOT NULL,
            entity_count INTEGER NOT NULL,
            edge_count   INTEGER NOT NULL,
            language     TEXT    NOT NULL,
            indexed_at   INTEGER NOT NULL
         );
         CREATE TABLE IF NOT EXISTS unresolved_edges (
            edge_id        TEXT PRIMARY KEY,
            from_entity_id TEXT REFERENCES code_entities(entity_id),
            source_module  TEXT,
            target_name    TEXT    NOT NULL,
            edge_type      TEXT    NOT NULL CHECK (edge_type IN (
                             'Calls', 'Imports', 'Implements', 'Tests', 'Extends', 'Uses', 'References')),
            weight         REAL    NOT NULL DEFAULT 1.0,
            git_commit     TEXT    NOT NULL,
            file_path      TEXT    NOT NULL
         );
         CREATE INDEX IF NOT EXISTS idx_unresolved_edges_from ON unresolved_edges(from_entity_id);
         CREATE INDEX IF NOT EXISTS idx_unresolved_edges_file ON unresolved_edges(file_path);
         CREATE INDEX IF NOT EXISTS idx_unresolved_edges_target ON unresolved_edges(target_name);
         UPDATE _schema_meta SET schema_version = 4 WHERE id = 1;",
    )?;
    tx.commit()?;
    Ok(())
}

/// Version 5 rebuilds `entity_edges` for sub-phase 1.3 resolution: nullable
/// `to_entity_id` (external targets), `from/to_qualified_name`, `confidence`,
/// and `UNIQUE(from_entity_id, to_qualified_name, edge_type)`. Existing rows
/// (all internal by the old NOT NULL FK) get qnames backfilled by join.
fn migrate_v4_to_v5(conn: &Connection) -> Result<(), DbError> {
    // Minimal/partial DBs (e.g. older test fixtures) may not have the table
    // yet; `init_schema` would create the v5 shape right after migration.
    let has_edges: bool = conn
        .query_row(
            "SELECT COUNT(*) > 0 FROM sqlite_master WHERE type = 'table' AND name = 'entity_edges'",
            [],
            |r| r.get(0),
        )
        .unwrap_or(false);
    if !has_edges {
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS entity_edges (
                edge_id              TEXT PRIMARY KEY,
                from_entity_id       TEXT    NOT NULL REFERENCES code_entities(entity_id),
                to_entity_id         TEXT    REFERENCES code_entities(entity_id),
                from_qualified_name  TEXT    NOT NULL,
                to_qualified_name    TEXT    NOT NULL,
                edge_type            TEXT    NOT NULL,
                weight               REAL    NOT NULL DEFAULT 1.0,
                confidence           REAL    NOT NULL DEFAULT 1.0,
                git_commit           TEXT    NOT NULL,
                UNIQUE (from_entity_id, to_qualified_name, edge_type)
             );
             UPDATE _schema_meta SET schema_version = 5 WHERE id = 1;",
        )?;
        tx.commit()?;
        return Ok(());
    }
    conn.execute_batch("PRAGMA foreign_keys = OFF; PRAGMA legacy_alter_table = ON;")?;
    let result = (|| -> Result<(), DbError> {
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(
            "ALTER TABLE entity_edges RENAME TO entity_edges_v4;
             CREATE TABLE entity_edges (
                edge_id              TEXT PRIMARY KEY,
                from_entity_id       TEXT    NOT NULL REFERENCES code_entities(entity_id),
                to_entity_id         TEXT    REFERENCES code_entities(entity_id),
                from_qualified_name  TEXT    NOT NULL,
                to_qualified_name    TEXT    NOT NULL,
                edge_type            TEXT    NOT NULL CHECK (edge_type IN (
                                     'Calls', 'Imports', 'Implements', 'Tests', 'Extends', 'Uses', 'References')),
                weight               REAL    NOT NULL DEFAULT 1.0,
                confidence           REAL    NOT NULL DEFAULT 1.0,
                git_commit           TEXT    NOT NULL,
                UNIQUE (from_entity_id, to_qualified_name, edge_type)
             );
             INSERT INTO entity_edges (
                edge_id, from_entity_id, to_entity_id, from_qualified_name,
                to_qualified_name, edge_type, weight, confidence, git_commit)
             SELECT e.edge_id, e.from_entity_id, e.to_entity_id,
                COALESCE(f.qualified_name, 'unknown'),
                COALESCE(t.qualified_name, 'unknown'),
                e.edge_type, e.weight, 1.0, e.git_commit
             FROM entity_edges_v4 e
             LEFT JOIN code_entities f ON f.entity_id = e.from_entity_id
             LEFT JOIN code_entities t ON t.entity_id = e.to_entity_id;
             DROP TABLE entity_edges_v4;
             CREATE INDEX IF NOT EXISTS idx_entity_edges_from ON entity_edges(from_entity_id);
             CREATE INDEX IF NOT EXISTS idx_entity_edges_to ON entity_edges(to_entity_id);
             CREATE INDEX IF NOT EXISTS idx_entity_edges_type ON entity_edges(edge_type);
             CREATE INDEX IF NOT EXISTS idx_entity_edges_from_type ON entity_edges(from_entity_id, edge_type);
             UPDATE _schema_meta SET schema_version = 5 WHERE id = 1;",
        )?;
        tx.commit()?;
        Ok(())
    })();
    let _ = conn.execute_batch("PRAGMA legacy_alter_table = OFF; PRAGMA foreign_keys = ON;");
    result
}

/// Version 6 adds `_schema_meta.tantivy_schema_hash` (sub-phase 1.4):
/// the BM25/Tantivy schema fingerprint used by the search-index open
/// lifecycle (NULL until an index is first built).
fn migrate_v5_to_v6(conn: &Connection) -> Result<(), DbError> {
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch(
        "ALTER TABLE _schema_meta ADD COLUMN tantivy_schema_hash TEXT;
         UPDATE _schema_meta SET schema_version = 6 WHERE id = 1;",
    )?;
    tx.commit()?;
    Ok(())
}

/// Version 7 completes `entity_embeddings` for the semantic index
/// (sub-phase 1.5): `source_hash` (the `code_entities.body_hash` at
/// embedding time; `''` default marks pre-existing rows stale) and
/// `dimensions` (vector length, 0 = unknown/legacy).
fn migrate_v6_to_v7(conn: &Connection) -> Result<(), DbError> {
    // init_schema runs before migrate: a DB without entity_embeddings
    // already got the v7-shaped table from CREATE IF NOT EXISTS.
    let has_table: bool = conn.query_row(
        "SELECT COUNT(*) > 0 FROM sqlite_master
         WHERE type = 'table' AND name = 'entity_embeddings'",
        [],
        |r| r.get(0),
    )?;
    let tx = conn.unchecked_transaction()?;
    if has_table {
        tx.execute_batch(
            "ALTER TABLE entity_embeddings ADD COLUMN source_hash TEXT NOT NULL DEFAULT '';
             ALTER TABLE entity_embeddings ADD COLUMN dimensions INTEGER NOT NULL DEFAULT 0;",
        )?;
    }
    tx.execute(
        "UPDATE _schema_meta SET schema_version = 7 WHERE id = 1",
        [],
    )?;
    tx.commit()?;
    Ok(())
}

/// Version 8 adds the `communities` table for Louvain community
/// detection (sub-phase 1.7). `init_schema` may already have created it
/// (fresh/minimal DBs); CREATE IF NOT EXISTS keeps this idempotent.
fn migrate_v7_to_v8(conn: &Connection) -> Result<(), DbError> {
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS communities (
            community_id            INTEGER PRIMARY KEY,
            name                    TEXT    NOT NULL,
            entity_count            INTEGER NOT NULL,
            hub_entity_id           TEXT,
            hub_entity_name         TEXT,
            modularity_contribution REAL,
            internal_edge_weight    REAL,
            external_edge_weight    REAL,
            dominant_language       TEXT,
            git_commit              TEXT    NOT NULL,
            detected_at             INTEGER NOT NULL
         );
         UPDATE _schema_meta SET schema_version = 8 WHERE id = 1;",
    )?;
    tx.commit()?;
    Ok(())
}

/// Version 9 adds stat/stale columns to `read_cache` (sub-phase 1.9).
/// `init_schema` may already have created them (fresh/minimal DBs);
/// each ADD COLUMN is guarded by a PRAGMA table_info check.
fn migrate_v8_to_v9(conn: &Connection) -> Result<(), DbError> {
    let tx = conn.unchecked_transaction()?;
    // Old DBs may not have read_cache at all (it arrived via init_schema);
    // create the full v9 shape first, then PRAGMA-guard the ALTERs for
    // DBs that carry the older shape.
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS read_cache (
            file_path TEXT PRIMARY KEY,
            content_hash TEXT NOT NULL,
            last_read_at INTEGER NOT NULL,
            session_id TEXT NOT NULL REFERENCES sessions(session_id),
            line_count INTEGER NOT NULL,
            stat_mtime_secs INTEGER,
            stat_mtime_nanos INTEGER,
            stat_size INTEGER,
            is_stale INTEGER NOT NULL DEFAULT 0
         );
         CREATE INDEX IF NOT EXISTS idx_read_cache_session
            ON read_cache(session_id, last_read_at);",
    )?;
    let mut cols: Vec<String> = Vec::new();
    {
        let mut stmt = tx.prepare("PRAGMA table_info(read_cache)")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(1))?;
        for row in rows {
            cols.push(row?);
        }
    }
    for (name, ddl) in [
        ("stat_mtime_secs", "INTEGER"),
        ("stat_mtime_nanos", "INTEGER"),
        ("stat_size", "INTEGER"),
        ("is_stale", "INTEGER NOT NULL DEFAULT 0"),
    ] {
        if !cols.iter().any(|c| c == name) {
            tx.execute(
                &format!("ALTER TABLE read_cache ADD COLUMN {name} {ddl}"),
                [],
            )?;
        }
    }
    tx.execute(
        "UPDATE _schema_meta SET schema_version = 9 WHERE id = 1",
        [],
    )?;
    tx.commit()?;
    Ok(())
}

/// Version 10 adds schema-graph columns (sub-phase 1.10):
/// `data_type_category`/`is_definition` on `schema_columns`,
/// `has_drift` on `schema_tables`, `database_dialect` on
/// `_schema_meta`, and widens the `schema_constraints` CHECK to
/// allow 'EXCLUSION' (requires a table rebuild — SQLite cannot
/// ALTER a CHECK). Tables are first created IF NOT EXISTS in
/// their v10 shape (very old/minimal DBs may lack them), then
/// each ADD COLUMN is PRAGMA-guarded.
fn migrate_v9_to_v10(conn: &Connection) -> Result<(), DbError> {
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_tables (
            table_id TEXT PRIMARY KEY, name TEXT NOT NULL,
            schema_name TEXT NOT NULL DEFAULT 'public',
            row_count_estimate INTEGER DEFAULT 0,
            has_data INTEGER NOT NULL DEFAULT 1,
            indexed_at INTEGER NOT NULL, git_commit TEXT NOT NULL,
            has_drift INTEGER NOT NULL DEFAULT 0
         );
         CREATE TABLE IF NOT EXISTS schema_columns (
            column_id TEXT PRIMARY KEY,
            table_id TEXT NOT NULL REFERENCES schema_tables(table_id),
            name TEXT NOT NULL, data_type TEXT NOT NULL,
            nullable INTEGER NOT NULL, default_value TEXT,
            position INTEGER NOT NULL,
            is_primary_key INTEGER NOT NULL DEFAULT 0,
            data_type_category TEXT NOT NULL DEFAULT 'OTHER',
            is_definition INTEGER NOT NULL DEFAULT 1
         );
         CREATE TABLE IF NOT EXISTS schema_constraints (
            constraint_id TEXT PRIMARY KEY,
            table_id TEXT NOT NULL REFERENCES schema_tables(table_id),
            name TEXT NOT NULL,
            constraint_type TEXT NOT NULL
                CHECK (constraint_type IN ('PK', 'FK', 'UNIQUE', 'CHECK', 'EXCLUSION')),
            column_ids TEXT NOT NULL,
            ref_table_id TEXT REFERENCES schema_tables(table_id),
            ref_column_ids TEXT, cascade_delete TEXT, cascade_update TEXT,
            is_deferrable INTEGER NOT NULL DEFAULT 0
         );
         CREATE INDEX IF NOT EXISTS idx_schema_constraints_table_type
            ON schema_constraints(table_id, constraint_type);
         CREATE INDEX IF NOT EXISTS idx_schema_constraints_ref
            ON schema_constraints(ref_table_id, constraint_type);",
    )?;
    for (table, name, ddl) in [
        ("_schema_meta", "database_dialect", "TEXT"),
        ("schema_tables", "has_drift", "INTEGER NOT NULL DEFAULT 0"),
        (
            "schema_columns",
            "data_type_category",
            "TEXT NOT NULL DEFAULT 'OTHER'",
        ),
        (
            "schema_columns",
            "is_definition",
            "INTEGER NOT NULL DEFAULT 1",
        ),
    ] {
        let mut cols: Vec<String> = Vec::new();
        {
            let mut stmt = tx.prepare(&format!("PRAGMA table_info({table})"))?;
            let rows = stmt.query_map([], |r| r.get::<_, String>(1))?;
            for row in rows {
                cols.push(row?);
            }
        }
        if !cols.iter().any(|c| c == name) {
            tx.execute(&format!("ALTER TABLE {table} ADD COLUMN {name} {ddl}"), [])?;
        }
    }
    let widened: i64 = tx.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table'
         AND name = 'schema_constraints' AND sql LIKE '%EXCLUSION%'",
        [],
        |r| r.get(0),
    )?;
    if widened == 0 {
        tx.execute_batch(
            "CREATE TABLE schema_constraints_new (
                constraint_id TEXT PRIMARY KEY,
                table_id TEXT NOT NULL REFERENCES schema_tables(table_id),
                name TEXT NOT NULL,
                constraint_type TEXT NOT NULL
                    CHECK (constraint_type IN ('PK', 'FK', 'UNIQUE', 'CHECK', 'EXCLUSION')),
                column_ids TEXT NOT NULL,
                ref_table_id TEXT REFERENCES schema_tables(table_id),
                ref_column_ids TEXT, cascade_delete TEXT, cascade_update TEXT,
                is_deferrable INTEGER NOT NULL DEFAULT 0
             );
             INSERT INTO schema_constraints_new (constraint_id, table_id, name,
                    constraint_type, column_ids, ref_table_id, ref_column_ids,
                    cascade_delete, cascade_update, is_deferrable)
             SELECT constraint_id, table_id, name, constraint_type, column_ids,
                    ref_table_id, ref_column_ids, cascade_delete, cascade_update,
                    is_deferrable FROM schema_constraints;
             DROP TABLE schema_constraints;
             ALTER TABLE schema_constraints_new RENAME TO schema_constraints;
             CREATE INDEX IF NOT EXISTS idx_schema_constraints_table_type
                ON schema_constraints(table_id, constraint_type);
             CREATE INDEX IF NOT EXISTS idx_schema_constraints_ref
                ON schema_constraints(ref_table_id, constraint_type);",
        )?;
    }
    tx.execute(
        "UPDATE _schema_meta SET schema_version = 10 WHERE id = 1",
        [],
    )?;
    tx.commit()?;
    Ok(())
}

/// Version 11 widens the `entity_edges.edge_type` CHECK to allow
/// 'Migrates' (sub-phase 1.10 ORM→schema links; the Rust EdgeType
/// existed since 1.3 but the DB constraint never did). Table
/// rebuild, skipped when the widened CHECK is already present.
fn migrate_v10_to_v11(conn: &Connection) -> Result<(), DbError> {
    // FK enforcement must be off during the copy (minimal DBs may
    // lack the referenced code_entities table); pragmas only apply
    // outside a transaction, so toggle around it.
    conn.execute_batch("PRAGMA foreign_keys = OFF")?;
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS entity_edges (
            edge_id TEXT PRIMARY KEY,
            from_entity_id TEXT NOT NULL REFERENCES code_entities(entity_id),
            to_entity_id TEXT REFERENCES code_entities(entity_id),
            from_qualified_name TEXT NOT NULL,
            to_qualified_name TEXT NOT NULL,
            edge_type TEXT NOT NULL CHECK (edge_type IN (
                'Calls', 'Imports', 'Implements', 'Tests', 'Extends', 'Uses', 'References')),
            weight REAL NOT NULL DEFAULT 1.0,
            confidence REAL NOT NULL DEFAULT 1.0,
            git_commit TEXT NOT NULL,
            UNIQUE (from_entity_id, to_qualified_name, edge_type)
         );",
    )?;
    let widened: i64 = tx.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table'
         AND name = 'entity_edges' AND sql LIKE '%Migrates%'",
        [],
        |r| r.get(0),
    )?;
    if widened == 0 {
        tx.execute_batch(
            "CREATE TABLE entity_edges_new (
                edge_id TEXT PRIMARY KEY,
                from_entity_id TEXT NOT NULL REFERENCES code_entities(entity_id),
                to_entity_id TEXT REFERENCES code_entities(entity_id),
                from_qualified_name TEXT NOT NULL,
                to_qualified_name TEXT NOT NULL,
                edge_type TEXT NOT NULL CHECK (edge_type IN (
                    'Calls', 'Imports', 'Implements', 'Tests', 'Extends',
                    'Uses', 'References', 'Migrates')),
                weight REAL NOT NULL DEFAULT 1.0,
                confidence REAL NOT NULL DEFAULT 1.0,
                git_commit TEXT NOT NULL,
                UNIQUE (from_entity_id, to_qualified_name, edge_type)
             );
             INSERT INTO entity_edges_new (edge_id, from_entity_id, to_entity_id,
                    from_qualified_name, to_qualified_name, edge_type, weight,
                    confidence, git_commit)
             SELECT edge_id, from_entity_id, to_entity_id, from_qualified_name,
                    to_qualified_name, edge_type, weight, confidence, git_commit
             FROM entity_edges;
             DROP TABLE entity_edges;
             ALTER TABLE entity_edges_new RENAME TO entity_edges;
             CREATE INDEX IF NOT EXISTS idx_entity_edges_from
                ON entity_edges(from_entity_id);
             CREATE INDEX IF NOT EXISTS idx_entity_edges_to
                ON entity_edges(to_entity_id);
             CREATE INDEX IF NOT EXISTS idx_entity_edges_type
                ON entity_edges(edge_type);
             CREATE INDEX IF NOT EXISTS idx_entity_edges_from_type
                ON entity_edges(from_entity_id, edge_type);",
        )?;
    }
    tx.execute(
        "UPDATE _schema_meta SET schema_version = 11 WHERE id = 1",
        [],
    )?;
    tx.commit()?;
    conn.execute_batch("PRAGMA foreign_keys = ON")?;
    Ok(())
}

/// Version 12 adds the DFPEP composite edge index and the
/// `dfpep_cache` table (sub-phase 1.11). Additive only — a partial
/// index plus a new table, so no rebuild is needed.
fn migrate_v11_to_v12(conn: &Connection) -> Result<(), DbError> {
    let tx = conn.unchecked_transaction()?;
    // Guard: minimal DBs may lack entity_edges at migrate time.
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS entity_edges (
            edge_id TEXT PRIMARY KEY,
            from_entity_id TEXT NOT NULL REFERENCES code_entities(entity_id),
            to_entity_id TEXT REFERENCES code_entities(entity_id),
            from_qualified_name TEXT NOT NULL,
            to_qualified_name TEXT NOT NULL,
            edge_type TEXT NOT NULL CHECK (edge_type IN (
                'Calls', 'Imports', 'Implements', 'Tests', 'Extends',
                'Uses', 'References', 'Migrates')),
            weight REAL NOT NULL DEFAULT 1.0,
            confidence REAL NOT NULL DEFAULT 1.0,
            git_commit TEXT NOT NULL,
            UNIQUE (from_entity_id, to_qualified_name, edge_type)
         );",
    )?;
    tx.execute_batch(
        "CREATE INDEX IF NOT EXISTS idx_entity_edges_to_type
            ON entity_edges(to_entity_id, edge_type)
            WHERE to_entity_id IS NOT NULL;
         CREATE TABLE IF NOT EXISTS dfpep_cache (
            cache_id TEXT PRIMARY KEY,
            primary_entity_ids TEXT NOT NULL,
            change_intent TEXT NOT NULL,
            git_commit TEXT NOT NULL,
            result_json TEXT NOT NULL,
            created_at INTEGER NOT NULL
         );",
    )?;
    tx.execute(
        "UPDATE _schema_meta SET schema_version = 12 WHERE id = 1",
        [],
    )?;
    tx.commit()?;
    Ok(())
}

/// Version 16 widens the `action_trace.action_type` CHECK with
/// 'MODEL_CALL_STARTED' and 'MODEL_CALL_COMPLETED' (sub-phase 2.3).
/// Same rebuild recipe as v15.
fn migrate_v15_to_v16(conn: &Connection) -> Result<(), DbError> {
    // Guard: minimal/old databases may not have action_trace yet (open()
    // creates missing tables from schema.sql right after migrating).
    let trace_exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'action_trace')",
        [],
        |r| r.get(0),
    )?;
    if !trace_exists {
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch("UPDATE _schema_meta SET schema_version = 16 WHERE id = 1;")?;
        tx.commit()?;
        return Ok(());
    }
    conn.execute_batch("PRAGMA foreign_keys = OFF; PRAGMA legacy_alter_table = ON;")?;
    let result = (|| -> Result<(), DbError> {
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(
            "ALTER TABLE action_trace RENAME TO action_trace_v15;
             CREATE TABLE action_trace (
                trace_id          TEXT PRIMARY KEY,
                session_id        TEXT    NOT NULL REFERENCES sessions(session_id),
                turn_number       INTEGER NOT NULL,
                sequence_number   INTEGER NOT NULL DEFAULT 0,
                phase             TEXT    NOT NULL,
                action_type       TEXT    NOT NULL CHECK (action_type IN (
                                    'TOOL_CALL', 'TOOL_RESULT', 'MODEL_RESPONSE', 'SIM_CHECK',
                                    'EIL_FINDING', 'VIS_FINDING', 'BUDGET_EVENT', 'PHASE_TRANSITION',
                                    'COMPACTION', 'CHECKPOINT', 'IMPOSSIBILITY_DECLARATION',
                                    'USER_OVERRIDE', 'SESSION_START', 'SESSION_END',
                                    'OLLAMA_HEALTH_CHECK', 'TIER_ASSIGNMENT',
                                    'MODEL_CALL_STARTED', 'MODEL_CALL_COMPLETED')),
                tool_name         TEXT,
                tool_call_id      TEXT,
                tool_input        TEXT,
                tool_output       TEXT,
                payload           TEXT,
                evidence_hash     TEXT,
                esce_layer        TEXT    CHECK (esce_layer IN ('C', 'D', 'E', 'N')),
                sim_check         TEXT,
                sim_verdict       TEXT    CHECK (sim_verdict IN ('PASS', 'WARN', 'BLOCK', 'CHECKPOINT')),
                pevg_score        REAL,
                forward_signals   INTEGER,
                backward_signals  INTEGER,
                tokens_this_turn  INTEGER,
                duration_ms       INTEGER,
                created_at        INTEGER NOT NULL,
                notes             TEXT
             );
             INSERT INTO action_trace (
                trace_id, session_id, turn_number, sequence_number, phase, action_type,
                tool_name, tool_call_id, tool_input, tool_output, payload, evidence_hash,
                esce_layer, sim_check, sim_verdict, pevg_score, forward_signals,
                backward_signals, tokens_this_turn, duration_ms, created_at, notes
             )
             SELECT trace_id, session_id, turn_number, sequence_number, phase, action_type,
                tool_name, tool_call_id, tool_input, tool_output, payload, evidence_hash,
                esce_layer, sim_check, sim_verdict, pevg_score, forward_signals,
                backward_signals, tokens_this_turn, duration_ms, created_at, notes
             FROM action_trace_v15;
             DROP TABLE action_trace_v15;
             CREATE INDEX IF NOT EXISTS idx_action_trace_session_turn ON action_trace(session_id, turn_number);
             CREATE INDEX IF NOT EXISTS idx_action_trace_session_type ON action_trace(session_id, action_type);
             CREATE INDEX IF NOT EXISTS idx_action_trace_session_tool ON action_trace(session_id, tool_name);
             CREATE INDEX IF NOT EXISTS idx_action_trace_session_pevg ON action_trace(session_id, turn_number, action_type, forward_signals, backward_signals);
             CREATE INDEX IF NOT EXISTS idx_action_trace_tool_dedup ON action_trace(session_id, tool_name, evidence_hash);
             CREATE INDEX IF NOT EXISTS idx_action_trace_sequence ON action_trace(session_id, turn_number, sequence_number);
             UPDATE _schema_meta SET schema_version = 16 WHERE id = 1;",
        )?;
        tx.commit()?;
        Ok(())
    })();
    let _ = conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA legacy_alter_table = OFF;");
    result
}

/// Version 17 widens the `action_trace.action_type` CHECK with
/// 'PLAN_CORRECTION_ATTEMPT' and 'PLAN_PHASE_COMPLETED' (sub-phase 2.5)
/// and adds `task_plans.schema_version` (plan-output schema tracking).
/// Same rebuild recipe as v16.
fn migrate_v16_to_v17(conn: &Connection) -> Result<(), DbError> {
    // Guard: minimal/old databases may not have the tables yet (open()
    // creates missing tables from schema.sql right after migrating).
    let trace_exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'action_trace')",
        [],
        |r| r.get(0),
    )?;
    let plans_exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'task_plans')",
        [],
        |r| r.get(0),
    )?;
    let plans_alter = if plans_exists {
        "ALTER TABLE task_plans ADD COLUMN schema_version INTEGER NOT NULL DEFAULT 1;"
    } else {
        ""
    };
    if !trace_exists {
        let tx = conn.unchecked_transaction()?;
        if !plans_alter.is_empty() {
            tx.execute_batch(plans_alter)?;
        }
        tx.execute_batch("UPDATE _schema_meta SET schema_version = 17 WHERE id = 1;")?;
        tx.commit()?;
        return Ok(());
    }
    conn.execute_batch("PRAGMA foreign_keys = OFF; PRAGMA legacy_alter_table = ON;")?;
    let result = (|| -> Result<(), DbError> {
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(&format!(
            "ALTER TABLE action_trace RENAME TO action_trace_v16;
             CREATE TABLE action_trace (
                trace_id          TEXT PRIMARY KEY,
                session_id        TEXT    NOT NULL REFERENCES sessions(session_id),
                turn_number       INTEGER NOT NULL,
                sequence_number   INTEGER NOT NULL DEFAULT 0,
                phase             TEXT    NOT NULL,
                action_type       TEXT    NOT NULL CHECK (action_type IN (
                                    'TOOL_CALL', 'TOOL_RESULT', 'MODEL_RESPONSE', 'SIM_CHECK',
                                    'EIL_FINDING', 'VIS_FINDING', 'BUDGET_EVENT', 'PHASE_TRANSITION',
                                    'COMPACTION', 'CHECKPOINT', 'IMPOSSIBILITY_DECLARATION',
                                    'USER_OVERRIDE', 'SESSION_START', 'SESSION_END',
                                    'OLLAMA_HEALTH_CHECK', 'TIER_ASSIGNMENT',
                                    'MODEL_CALL_STARTED', 'MODEL_CALL_COMPLETED',
                                    'PLAN_CORRECTION_ATTEMPT', 'PLAN_PHASE_COMPLETED')),
                tool_name         TEXT,
                tool_call_id      TEXT,
                tool_input        TEXT,
                tool_output       TEXT,
                payload           TEXT,
                evidence_hash     TEXT,
                esce_layer        TEXT    CHECK (esce_layer IN ('C', 'D', 'E', 'N')),
                sim_check         TEXT,
                sim_verdict       TEXT    CHECK (sim_verdict IN ('PASS', 'WARN', 'BLOCK', 'CHECKPOINT')),
                pevg_score        REAL,
                forward_signals   INTEGER,
                backward_signals  INTEGER,
                tokens_this_turn  INTEGER,
                duration_ms       INTEGER,
                created_at        INTEGER NOT NULL,
                notes             TEXT
             );
             INSERT INTO action_trace (
                trace_id, session_id, turn_number, sequence_number, phase, action_type,
                tool_name, tool_call_id, tool_input, tool_output, payload, evidence_hash,
                esce_layer, sim_check, sim_verdict, pevg_score, forward_signals,
                backward_signals, tokens_this_turn, duration_ms, created_at, notes
             )
             SELECT trace_id, session_id, turn_number, sequence_number, phase, action_type,
                tool_name, tool_call_id, tool_input, tool_output, payload, evidence_hash,
                esce_layer, sim_check, sim_verdict, pevg_score, forward_signals,
                backward_signals, tokens_this_turn, duration_ms, created_at, notes
             FROM action_trace_v16;
             DROP TABLE action_trace_v16;
             CREATE INDEX IF NOT EXISTS idx_action_trace_session_turn ON action_trace(session_id, turn_number);
             CREATE INDEX IF NOT EXISTS idx_action_trace_session_type ON action_trace(session_id, action_type);
             CREATE INDEX IF NOT EXISTS idx_action_trace_session_tool ON action_trace(session_id, tool_name);
             CREATE INDEX IF NOT EXISTS idx_action_trace_session_pevg ON action_trace(session_id, turn_number, action_type, forward_signals, backward_signals);
             CREATE INDEX IF NOT EXISTS idx_action_trace_tool_dedup ON action_trace(session_id, tool_name, evidence_hash);
             CREATE INDEX IF NOT EXISTS idx_action_trace_sequence ON action_trace(session_id, turn_number, sequence_number);
             {plans_alter}
             UPDATE _schema_meta SET schema_version = 17 WHERE id = 1;"
        ))?;
        tx.commit()?;
        Ok(())
    })();
    let _ = conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA legacy_alter_table = OFF;");
    result
}

/// Version 18 widens the `action_trace.action_type` CHECK with
/// 'EMBEDDING_BATCH_COMPLETED' (sub-phase 2.6) and adds
/// `sessions.overhead_tokens` for embedding overhead accounting.
/// Same rebuild recipe as v17.
fn migrate_v17_to_v18(conn: &Connection) -> Result<(), DbError> {
    // Guard: minimal/old databases may not have the tables yet (open()
    // creates missing tables from schema.sql right after migrating).
    let trace_exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'action_trace')",
        [],
        |r| r.get(0),
    )?;
    let sessions_exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'sessions')",
        [],
        |r| r.get(0),
    )?;
    let sessions_alter = if sessions_exists {
        "ALTER TABLE sessions ADD COLUMN overhead_tokens INTEGER NOT NULL DEFAULT 0;"
    } else {
        ""
    };
    if !trace_exists {
        let tx = conn.unchecked_transaction()?;
        if !sessions_alter.is_empty() {
            tx.execute_batch(sessions_alter)?;
        }
        tx.execute_batch("UPDATE _schema_meta SET schema_version = 18 WHERE id = 1;")?;
        tx.commit()?;
        return Ok(());
    }
    conn.execute_batch("PRAGMA foreign_keys = OFF; PRAGMA legacy_alter_table = ON;")?;
    let result = (|| -> Result<(), DbError> {
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(&format!(
            "ALTER TABLE action_trace RENAME TO action_trace_v17;
             CREATE TABLE action_trace (
                trace_id          TEXT PRIMARY KEY,
                session_id        TEXT    NOT NULL REFERENCES sessions(session_id),
                turn_number       INTEGER NOT NULL,
                sequence_number   INTEGER NOT NULL DEFAULT 0,
                phase             TEXT    NOT NULL,
                action_type       TEXT    NOT NULL CHECK (action_type IN (
                                    'TOOL_CALL', 'TOOL_RESULT', 'MODEL_RESPONSE', 'SIM_CHECK',
                                    'EIL_FINDING', 'VIS_FINDING', 'BUDGET_EVENT', 'PHASE_TRANSITION',
                                    'COMPACTION', 'CHECKPOINT', 'IMPOSSIBILITY_DECLARATION',
                                    'USER_OVERRIDE', 'SESSION_START', 'SESSION_END',
                                    'OLLAMA_HEALTH_CHECK', 'TIER_ASSIGNMENT',
                                    'MODEL_CALL_STARTED', 'MODEL_CALL_COMPLETED',
                                    'PLAN_CORRECTION_ATTEMPT', 'PLAN_PHASE_COMPLETED',
                                    'EMBEDDING_BATCH_COMPLETED')),
                tool_name         TEXT,
                tool_call_id      TEXT,
                tool_input        TEXT,
                tool_output       TEXT,
                payload           TEXT,
                evidence_hash     TEXT,
                esce_layer        TEXT    CHECK (esce_layer IN ('C', 'D', 'E', 'N')),
                sim_check         TEXT,
                sim_verdict       TEXT    CHECK (sim_verdict IN ('PASS', 'WARN', 'BLOCK', 'CHECKPOINT')),
                pevg_score        REAL,
                forward_signals   INTEGER,
                backward_signals  INTEGER,
                tokens_this_turn  INTEGER,
                duration_ms       INTEGER,
                created_at        INTEGER NOT NULL,
                notes             TEXT
             );
             INSERT INTO action_trace (
                trace_id, session_id, turn_number, sequence_number, phase, action_type,
                tool_name, tool_call_id, tool_input, tool_output, payload, evidence_hash,
                esce_layer, sim_check, sim_verdict, pevg_score, forward_signals,
                backward_signals, tokens_this_turn, duration_ms, created_at, notes
             )
             SELECT trace_id, session_id, turn_number, sequence_number, phase, action_type,
                tool_name, tool_call_id, tool_input, tool_output, payload, evidence_hash,
                esce_layer, sim_check, sim_verdict, pevg_score, forward_signals,
                backward_signals, tokens_this_turn, duration_ms, created_at, notes
             FROM action_trace_v17;
             DROP TABLE action_trace_v17;
             CREATE INDEX IF NOT EXISTS idx_action_trace_session_turn ON action_trace(session_id, turn_number);
             CREATE INDEX IF NOT EXISTS idx_action_trace_session_type ON action_trace(session_id, action_type);
             CREATE INDEX IF NOT EXISTS idx_action_trace_session_tool ON action_trace(session_id, tool_name);
             CREATE INDEX IF NOT EXISTS idx_action_trace_session_pevg ON action_trace(session_id, turn_number, action_type, forward_signals, backward_signals);
             CREATE INDEX IF NOT EXISTS idx_action_trace_tool_dedup ON action_trace(session_id, tool_name, evidence_hash);
             CREATE INDEX IF NOT EXISTS idx_action_trace_sequence ON action_trace(session_id, turn_number, sequence_number);
             {sessions_alter}
             UPDATE _schema_meta SET schema_version = 18 WHERE id = 1;"
        ))?;
        tx.commit()?;
        Ok(())
    })();
    let _ = conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA legacy_alter_table = OFF;");
    result
}

/// Version 19 widens the `action_trace.action_type` CHECK with
/// 'TURN_STARTED' (sub-phase 3.1 PHA loop). Same rebuild recipe
/// as v18, without the sessions alteration.
fn migrate_v18_to_v19(conn: &Connection) -> Result<(), DbError> {
    // Guard: minimal/old databases may not have the table yet (open()
    // creates missing tables from schema.sql right after migrating).
    let trace_exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'action_trace')",
        [],
        |r| r.get(0),
    )?;
    if !trace_exists {
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch("UPDATE _schema_meta SET schema_version = 19 WHERE id = 1;")?;
        tx.commit()?;
        return migrate_v19_to_v20(conn);
    }
    conn.execute_batch("PRAGMA foreign_keys = OFF; PRAGMA legacy_alter_table = ON;")?;
    let result = (|| -> Result<(), DbError> {
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(
            "ALTER TABLE action_trace RENAME TO action_trace_v18;
             CREATE TABLE action_trace (
                trace_id          TEXT PRIMARY KEY,
                session_id        TEXT    NOT NULL REFERENCES sessions(session_id),
                turn_number       INTEGER NOT NULL,
                sequence_number   INTEGER NOT NULL DEFAULT 0,
                phase             TEXT    NOT NULL,
                action_type       TEXT    NOT NULL CHECK (action_type IN (
                                    'TOOL_CALL', 'TOOL_RESULT', 'MODEL_RESPONSE', 'SIM_CHECK',
                                    'EIL_FINDING', 'VIS_FINDING', 'BUDGET_EVENT', 'PHASE_TRANSITION',
                                    'COMPACTION', 'CHECKPOINT', 'IMPOSSIBILITY_DECLARATION',
                                    'USER_OVERRIDE', 'SESSION_START', 'SESSION_END',
                                    'OLLAMA_HEALTH_CHECK', 'TIER_ASSIGNMENT',
                                    'MODEL_CALL_STARTED', 'MODEL_CALL_COMPLETED',
                                    'PLAN_CORRECTION_ATTEMPT', 'PLAN_PHASE_COMPLETED',
                                    'EMBEDDING_BATCH_COMPLETED', 'TURN_STARTED')),
                tool_name         TEXT,
                tool_call_id      TEXT,
                tool_input        TEXT,
                tool_output       TEXT,
                payload           TEXT,
                evidence_hash     TEXT,
                esce_layer        TEXT    CHECK (esce_layer IN ('C', 'D', 'E', 'N')),
                sim_check         TEXT,
                sim_verdict       TEXT    CHECK (sim_verdict IN ('PASS', 'WARN', 'BLOCK', 'CHECKPOINT')),
                pevg_score        REAL,
                forward_signals   INTEGER,
                backward_signals  INTEGER,
                tokens_this_turn  INTEGER,
                duration_ms       INTEGER,
                created_at        INTEGER NOT NULL,
                notes             TEXT
             );
             INSERT INTO action_trace (
                trace_id, session_id, turn_number, sequence_number, phase, action_type,
                tool_name, tool_call_id, tool_input, tool_output, payload, evidence_hash,
                esce_layer, sim_check, sim_verdict, pevg_score, forward_signals,
                backward_signals, tokens_this_turn, duration_ms, created_at, notes
             )
             SELECT trace_id, session_id, turn_number, sequence_number, phase, action_type,
                tool_name, tool_call_id, tool_input, tool_output, payload, evidence_hash,
                esce_layer, sim_check, sim_verdict, pevg_score, forward_signals,
                backward_signals, tokens_this_turn, duration_ms, created_at, notes
             FROM action_trace_v18;
             DROP TABLE action_trace_v18;
             CREATE INDEX IF NOT EXISTS idx_action_trace_session_turn ON action_trace(session_id, turn_number);
             CREATE INDEX IF NOT EXISTS idx_action_trace_session_type ON action_trace(session_id, action_type);
             CREATE INDEX IF NOT EXISTS idx_action_trace_session_tool ON action_trace(session_id, tool_name);
             CREATE INDEX IF NOT EXISTS idx_action_trace_session_pevg ON action_trace(session_id, turn_number, action_type, forward_signals, backward_signals);
             CREATE INDEX IF NOT EXISTS idx_action_trace_tool_dedup ON action_trace(session_id, tool_name, evidence_hash);
             CREATE INDEX IF NOT EXISTS idx_action_trace_sequence ON action_trace(session_id, turn_number, sequence_number);
             UPDATE _schema_meta SET schema_version = 19 WHERE id = 1;",
        )?;
        tx.commit()?;
        Ok(())
    })();
    let _ = conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA legacy_alter_table = OFF;");
    result?;
    migrate_v19_to_v20(conn)
}

/// Version 20 adds `sessions.prompt_version` (sub-phase 3.2): the
/// prompt-set version the session was created under. Existing rows
/// default to 0 (pre-3.2, unknown). Chained at the end of
/// `migrate_v18_to_v19` (both return paths) and dispatched directly
/// for `from == 19`.
fn migrate_v19_to_v20(conn: &Connection) -> Result<(), DbError> {
    // Guard: minimal/old databases may not have the table yet (open()
    // creates missing tables from schema.sql right after migrating,
    // and schema.sql already carries the column).
    let sessions_exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'sessions')",
        [],
        |r| r.get(0),
    )?;
    let tx = conn.unchecked_transaction()?;
    if sessions_exists {
        tx.execute(
            "ALTER TABLE sessions ADD COLUMN prompt_version INTEGER NOT NULL DEFAULT 0",
            [],
        )?;
    }
    tx.execute_batch("UPDATE _schema_meta SET schema_version = 20 WHERE id = 1;")?;
    tx.commit()?;
    migrate_v20_to_v21(conn)
}

/// Version 21 widens the `action_trace.action_type` CHECK with the
/// three ORIENT events (sub-phase 3.4). Same rebuild recipe as v19,
/// without the sessions alteration. Chained at the end of
/// `migrate_v19_to_v20` and dispatched directly for `from == 20`.
fn migrate_v20_to_v21(conn: &Connection) -> Result<(), DbError> {
    // Guard: minimal/old databases may not have the table yet (open()
    // creates missing tables from schema.sql right after migrating).
    let trace_exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'action_trace')",
        [],
        |r| r.get(0),
    )?;
    if !trace_exists {
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch("UPDATE _schema_meta SET schema_version = 21 WHERE id = 1;")?;
        tx.commit()?;
        migrate_v21_to_v22(conn)?;
        migrate_v22_to_v23(conn)?;
        migrate_v23_to_v24(conn)?;
        return migrate_v24_to_v25(conn);
    }
    conn.execute_batch("PRAGMA foreign_keys = OFF; PRAGMA legacy_alter_table = ON;")?;
    let result = (|| -> Result<(), DbError> {
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(
            "ALTER TABLE action_trace RENAME TO action_trace_v20;
             CREATE TABLE action_trace (
                trace_id          TEXT PRIMARY KEY,
                session_id        TEXT    NOT NULL REFERENCES sessions(session_id),
                turn_number       INTEGER NOT NULL,
                sequence_number   INTEGER NOT NULL DEFAULT 0,
                phase             TEXT    NOT NULL,
                action_type       TEXT    NOT NULL CHECK (action_type IN (
                                    'TOOL_CALL', 'TOOL_RESULT', 'MODEL_RESPONSE', 'SIM_CHECK',
                                    'EIL_FINDING', 'VIS_FINDING', 'BUDGET_EVENT', 'PHASE_TRANSITION',
                                    'COMPACTION', 'CHECKPOINT', 'IMPOSSIBILITY_DECLARATION',
                                    'USER_OVERRIDE', 'SESSION_START', 'SESSION_END',
                                    'OLLAMA_HEALTH_CHECK', 'TIER_ASSIGNMENT',
                                    'MODEL_CALL_STARTED', 'MODEL_CALL_COMPLETED',
                                    'PLAN_CORRECTION_ATTEMPT', 'PLAN_PHASE_COMPLETED',
                                    'EMBEDDING_BATCH_COMPLETED', 'TURN_STARTED',
                                    'ORIENT_TURN_STARTED', 'ORIENT_EXTRACTION_ATTEMPTED', 'ORIENT_COMPLETE')),
                tool_name         TEXT,
                tool_call_id      TEXT,
                tool_input        TEXT,
                tool_output       TEXT,
                payload           TEXT,
                evidence_hash     TEXT,
                esce_layer        TEXT    CHECK (esce_layer IN ('C', 'D', 'E', 'N')),
                sim_check         TEXT,
                sim_verdict       TEXT    CHECK (sim_verdict IN ('PASS', 'WARN', 'BLOCK', 'CHECKPOINT')),
                pevg_score        REAL,
                forward_signals   INTEGER,
                backward_signals  INTEGER,
                tokens_this_turn  INTEGER,
                duration_ms       INTEGER,
                created_at        INTEGER NOT NULL,
                notes             TEXT
             );
             INSERT INTO action_trace (
                trace_id, session_id, turn_number, sequence_number, phase, action_type,
                tool_name, tool_call_id, tool_input, tool_output, payload, evidence_hash,
                esce_layer, sim_check, sim_verdict, pevg_score, forward_signals,
                backward_signals, tokens_this_turn, duration_ms, created_at, notes
             )
             SELECT trace_id, session_id, turn_number, sequence_number, phase, action_type,
                tool_name, tool_call_id, tool_input, tool_output, payload, evidence_hash,
                esce_layer, sim_check, sim_verdict, pevg_score, forward_signals,
                backward_signals, tokens_this_turn, duration_ms, created_at, notes
             FROM action_trace_v20;
             DROP TABLE action_trace_v20;
             CREATE INDEX IF NOT EXISTS idx_action_trace_session_turn ON action_trace(session_id, turn_number);
             CREATE INDEX IF NOT EXISTS idx_action_trace_session_type ON action_trace(session_id, action_type);
             CREATE INDEX IF NOT EXISTS idx_action_trace_session_tool ON action_trace(session_id, tool_name);
             CREATE INDEX IF NOT EXISTS idx_action_trace_session_pevg ON action_trace(session_id, turn_number, action_type, forward_signals, backward_signals);
             CREATE INDEX IF NOT EXISTS idx_action_trace_tool_dedup ON action_trace(session_id, tool_name, evidence_hash);
             CREATE INDEX IF NOT EXISTS idx_action_trace_sequence ON action_trace(session_id, turn_number, sequence_number);
             UPDATE _schema_meta SET schema_version = 21 WHERE id = 1;",
        )?;
        tx.commit()?;
        Ok(())
    })();
    let _ = conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA legacy_alter_table = OFF;");
    result?;
    migrate_v21_to_v22(conn)?;
    migrate_v22_to_v23(conn)?;
    migrate_v23_to_v24(conn)?;
    migrate_v24_to_v25(conn)
}

/// Version 22 widens the `action_trace.action_type` CHECK with the
/// five PLAN events and adds `task_plans.constraint_document`
/// (sub-phase 3.5). Same rebuild recipe as v21, plus a guarded
/// column add. Chained at both exits of `migrate_v20_to_v21` and
/// dispatched directly for `from == 21`.
fn migrate_v21_to_v22(conn: &Connection) -> Result<(), DbError> {
    // Guard: minimal/old databases may not have the tables yet (open()
    // creates missing tables from schema.sql right after migrating).
    let trace_exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'action_trace')",
        [],
        |r| r.get(0),
    )?;
    let plans_exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'task_plans')",
        [],
        |r| r.get(0),
    )?;
    let has_column = if plans_exists {
        let mut stmt = conn.prepare("PRAGMA table_info(task_plans)")?;
        let cols: Vec<String> = stmt
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<Result<_, _>>()?;
        cols.iter().any(|c| c == "constraint_document")
    } else {
        false
    };
    if !trace_exists {
        let tx = conn.unchecked_transaction()?;
        if plans_exists && !has_column {
            tx.execute(
                "ALTER TABLE task_plans ADD COLUMN constraint_document TEXT",
                [],
            )?;
        }
        tx.execute_batch("UPDATE _schema_meta SET schema_version = 22 WHERE id = 1;")?;
        tx.commit()?;
        return Ok(());
    }
    conn.execute_batch("PRAGMA foreign_keys = OFF; PRAGMA legacy_alter_table = ON;")?;
    let result = (|| -> Result<(), DbError> {
        let tx = conn.unchecked_transaction()?;
        if plans_exists && !has_column {
            tx.execute(
                "ALTER TABLE task_plans ADD COLUMN constraint_document TEXT",
                [],
            )?;
        }
        tx.execute_batch(
            "ALTER TABLE action_trace RENAME TO action_trace_v21;
             CREATE TABLE action_trace (
                trace_id          TEXT PRIMARY KEY,
                session_id        TEXT    NOT NULL REFERENCES sessions(session_id),
                turn_number       INTEGER NOT NULL,
                sequence_number   INTEGER NOT NULL DEFAULT 0,
                phase             TEXT    NOT NULL,
                action_type       TEXT    NOT NULL CHECK (action_type IN (
                                    'TOOL_CALL', 'TOOL_RESULT', 'MODEL_RESPONSE', 'SIM_CHECK',
                                    'EIL_FINDING', 'VIS_FINDING', 'BUDGET_EVENT', 'PHASE_TRANSITION',
                                    'COMPACTION', 'CHECKPOINT', 'IMPOSSIBILITY_DECLARATION',
                                    'USER_OVERRIDE', 'SESSION_START', 'SESSION_END',
                                    'OLLAMA_HEALTH_CHECK', 'TIER_ASSIGNMENT',
                                    'MODEL_CALL_STARTED', 'MODEL_CALL_COMPLETED',
                                    'PLAN_CORRECTION_ATTEMPT', 'PLAN_PHASE_COMPLETED',
                                    'EMBEDDING_BATCH_COMPLETED', 'TURN_STARTED',
                                    'ORIENT_TURN_STARTED', 'ORIENT_EXTRACTION_ATTEMPTED', 'ORIENT_COMPLETE',
                                    'PLAN_STEP_STARTED', 'PLAN_A_CONSTRAINTS_EXTRACTED',
                                    'PLAN_B_VALIDATION_RESULT', 'PLAN_C_STRUCTURED_OUTPUT_RESULT',
                                    'PLAN_COMPLETE')),
                tool_name         TEXT,
                tool_call_id      TEXT,
                tool_input        TEXT,
                tool_output       TEXT,
                payload           TEXT,
                evidence_hash     TEXT,
                esce_layer        TEXT    CHECK (esce_layer IN ('C', 'D', 'E', 'N')),
                sim_check         TEXT,
                sim_verdict       TEXT    CHECK (sim_verdict IN ('PASS', 'WARN', 'BLOCK', 'CHECKPOINT')),
                pevg_score        REAL,
                forward_signals   INTEGER,
                backward_signals  INTEGER,
                tokens_this_turn  INTEGER,
                duration_ms       INTEGER,
                created_at        INTEGER NOT NULL,
                notes             TEXT
             );
             INSERT INTO action_trace (
                trace_id, session_id, turn_number, sequence_number, phase, action_type,
                tool_name, tool_call_id, tool_input, tool_output, payload, evidence_hash,
                esce_layer, sim_check, sim_verdict, pevg_score, forward_signals,
                backward_signals, tokens_this_turn, duration_ms, created_at, notes
             )
             SELECT trace_id, session_id, turn_number, sequence_number, phase, action_type,
                tool_name, tool_call_id, tool_input, tool_output, payload, evidence_hash,
                esce_layer, sim_check, sim_verdict, pevg_score, forward_signals,
                backward_signals, tokens_this_turn, duration_ms, created_at, notes
             FROM action_trace_v21;
             DROP TABLE action_trace_v21;
             CREATE INDEX IF NOT EXISTS idx_action_trace_session_turn ON action_trace(session_id, turn_number);
             CREATE INDEX IF NOT EXISTS idx_action_trace_session_type ON action_trace(session_id, action_type);
             CREATE INDEX IF NOT EXISTS idx_action_trace_session_tool ON action_trace(session_id, tool_name);
             CREATE INDEX IF NOT EXISTS idx_action_trace_session_pevg ON action_trace(session_id, turn_number, action_type, forward_signals, backward_signals);
             CREATE INDEX IF NOT EXISTS idx_action_trace_tool_dedup ON action_trace(session_id, tool_name, evidence_hash);
             CREATE INDEX IF NOT EXISTS idx_action_trace_sequence ON action_trace(session_id, turn_number, sequence_number);
             UPDATE _schema_meta SET schema_version = 22 WHERE id = 1;",
        )?;
        tx.commit()?;
        Ok(())
    })();
    let _ = conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA legacy_alter_table = OFF;");
    result
}

/// Version 23 widens the `action_trace.action_type` CHECK with the
/// four EXECUTE events and adds `task_plans.checkpoint` /
/// `checkpoint_count` (sub-phase 3.6; the CHECKPOINT action type
/// already exists via CheckpointSaved). Same rebuild recipe as
/// v22, plus guarded column adds. Chained at both exits of
/// `migrate_v21_to_v22` and dispatched directly for `from == 22`.
fn migrate_v22_to_v23(conn: &Connection) -> Result<(), DbError> {
    let trace_exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'action_trace')",
        [],
        |r| r.get(0),
    )?;
    let plans_exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'task_plans')",
        [],
        |r| r.get(0),
    )?;
    let (has_checkpoint, has_count) = if plans_exists {
        let mut stmt = conn.prepare("PRAGMA table_info(task_plans)")?;
        let cols: Vec<String> = stmt
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<Result<_, _>>()?;
        (
            cols.iter().any(|c| c == "checkpoint"),
            cols.iter().any(|c| c == "checkpoint_count"),
        )
    } else {
        (false, false)
    };
    if !trace_exists {
        let tx = conn.unchecked_transaction()?;
        if plans_exists && !has_checkpoint {
            tx.execute("ALTER TABLE task_plans ADD COLUMN checkpoint TEXT", [])?;
        }
        if plans_exists && !has_count {
            tx.execute(
                "ALTER TABLE task_plans ADD COLUMN checkpoint_count INTEGER NOT NULL DEFAULT 0",
                [],
            )?;
        }
        tx.execute_batch("UPDATE _schema_meta SET schema_version = 23 WHERE id = 1;")?;
        tx.commit()?;
        return Ok(());
    }
    conn.execute_batch("PRAGMA foreign_keys = OFF; PRAGMA legacy_alter_table = ON;")?;
    let result = (|| -> Result<(), DbError> {
        let tx = conn.unchecked_transaction()?;
        if plans_exists && !has_checkpoint {
            tx.execute("ALTER TABLE task_plans ADD COLUMN checkpoint TEXT", [])?;
        }
        if plans_exists && !has_count {
            tx.execute(
                "ALTER TABLE task_plans ADD COLUMN checkpoint_count INTEGER NOT NULL DEFAULT 0",
                [],
            )?;
        }
        tx.execute_batch(
            "ALTER TABLE action_trace RENAME TO action_trace_v22;
             CREATE TABLE action_trace (
                trace_id          TEXT PRIMARY KEY,
                session_id        TEXT    NOT NULL REFERENCES sessions(session_id),
                turn_number       INTEGER NOT NULL,
                sequence_number   INTEGER NOT NULL DEFAULT 0,
                phase             TEXT    NOT NULL,
                action_type       TEXT    NOT NULL CHECK (action_type IN (
                                    'TOOL_CALL', 'TOOL_RESULT', 'MODEL_RESPONSE', 'SIM_CHECK',
                                    'EIL_FINDING', 'VIS_FINDING', 'BUDGET_EVENT', 'PHASE_TRANSITION',
                                    'COMPACTION', 'CHECKPOINT', 'IMPOSSIBILITY_DECLARATION',
                                    'USER_OVERRIDE', 'SESSION_START', 'SESSION_END',
                                    'OLLAMA_HEALTH_CHECK', 'TIER_ASSIGNMENT',
                                    'MODEL_CALL_STARTED', 'MODEL_CALL_COMPLETED',
                                    'PLAN_CORRECTION_ATTEMPT', 'PLAN_PHASE_COMPLETED',
                                    'EMBEDDING_BATCH_COMPLETED', 'TURN_STARTED',
                                    'ORIENT_TURN_STARTED', 'ORIENT_EXTRACTION_ATTEMPTED', 'ORIENT_COMPLETE',
                                    'PLAN_STEP_STARTED', 'PLAN_A_CONSTRAINTS_EXTRACTED',
                                    'PLAN_B_VALIDATION_RESULT', 'PLAN_C_STRUCTURED_OUTPUT_RESULT',
                                    'PLAN_COMPLETE', 'EXECUTE_TURN_STARTED', 'NODE_COMPLETION_DETECTED',
                                    'NODE_ADVANCED', 'EXECUTE_COMPLETE')),
                tool_name         TEXT,
                tool_call_id      TEXT,
                tool_input        TEXT,
                tool_output       TEXT,
                payload           TEXT,
                evidence_hash     TEXT,
                esce_layer        TEXT    CHECK (esce_layer IN ('C', 'D', 'E', 'N')),
                sim_check         TEXT,
                sim_verdict       TEXT    CHECK (sim_verdict IN ('PASS', 'WARN', 'BLOCK', 'CHECKPOINT')),
                pevg_score        REAL,
                forward_signals   INTEGER,
                backward_signals  INTEGER,
                tokens_this_turn  INTEGER,
                duration_ms       INTEGER,
                created_at        INTEGER NOT NULL,
                notes             TEXT
             );
             INSERT INTO action_trace (
                trace_id, session_id, turn_number, sequence_number, phase, action_type,
                tool_name, tool_call_id, tool_input, tool_output, payload, evidence_hash,
                esce_layer, sim_check, sim_verdict, pevg_score, forward_signals,
                backward_signals, tokens_this_turn, duration_ms, created_at, notes
             )
             SELECT trace_id, session_id, turn_number, sequence_number, phase, action_type,
                tool_name, tool_call_id, tool_input, tool_output, payload, evidence_hash,
                esce_layer, sim_check, sim_verdict, pevg_score, forward_signals,
                backward_signals, tokens_this_turn, duration_ms, created_at, notes
             FROM action_trace_v22;
             DROP TABLE action_trace_v22;
             CREATE INDEX IF NOT EXISTS idx_action_trace_session_turn ON action_trace(session_id, turn_number);
             CREATE INDEX IF NOT EXISTS idx_action_trace_session_type ON action_trace(session_id, action_type);
             CREATE INDEX IF NOT EXISTS idx_action_trace_session_tool ON action_trace(session_id, tool_name);
             CREATE INDEX IF NOT EXISTS idx_action_trace_session_pevg ON action_trace(session_id, turn_number, action_type, forward_signals, backward_signals);
             CREATE INDEX IF NOT EXISTS idx_action_trace_tool_dedup ON action_trace(session_id, tool_name, evidence_hash);
             CREATE INDEX IF NOT EXISTS idx_action_trace_sequence ON action_trace(session_id, turn_number, sequence_number);
             UPDATE _schema_meta SET schema_version = 23 WHERE id = 1;",
        )?;
        tx.commit()?;
        Ok(())
    })();
    let _ = conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA legacy_alter_table = OFF;");
    result
}

/// Version 24 widens the `action_trace.action_type` CHECK with the
/// four VERIFY events and adds `task_plans.completion_evidence`
/// (sub-phase 3.7). Same rebuild recipe as v23, plus a guarded
/// column add. Chained at both exits of `migrate_v20_to_v21` and
/// dispatched directly for `from == 23`.
fn migrate_v23_to_v24(conn: &Connection) -> Result<(), DbError> {
    let trace_exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'action_trace')",
        [],
        |r| r.get(0),
    )?;
    let plans_exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'task_plans')",
        [],
        |r| r.get(0),
    )?;
    let has_evidence = if plans_exists {
        let mut stmt = conn.prepare("PRAGMA table_info(task_plans)")?;
        let cols: Vec<String> = stmt
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<Result<_, _>>()?;
        cols.iter().any(|c| c == "completion_evidence")
    } else {
        false
    };
    if !trace_exists {
        let tx = conn.unchecked_transaction()?;
        if plans_exists && !has_evidence {
            tx.execute(
                "ALTER TABLE task_plans ADD COLUMN completion_evidence TEXT",
                [],
            )?;
        }
        tx.execute_batch("UPDATE _schema_meta SET schema_version = 24 WHERE id = 1;")?;
        tx.commit()?;
        return Ok(());
    }
    conn.execute_batch("PRAGMA foreign_keys = OFF; PRAGMA legacy_alter_table = ON;")?;
    let result = (|| -> Result<(), DbError> {
        let tx = conn.unchecked_transaction()?;
        if plans_exists && !has_evidence {
            tx.execute(
                "ALTER TABLE task_plans ADD COLUMN completion_evidence TEXT",
                [],
            )?;
        }
        tx.execute_batch(
            "ALTER TABLE action_trace RENAME TO action_trace_v23;
             CREATE TABLE action_trace (
                trace_id          TEXT PRIMARY KEY,
                session_id        TEXT    NOT NULL REFERENCES sessions(session_id),
                turn_number       INTEGER NOT NULL,
                sequence_number   INTEGER NOT NULL DEFAULT 0,
                phase             TEXT    NOT NULL,
                action_type       TEXT    NOT NULL CHECK (action_type IN (
                                    'TOOL_CALL', 'TOOL_RESULT', 'MODEL_RESPONSE', 'SIM_CHECK',
                                    'EIL_FINDING', 'VIS_FINDING', 'BUDGET_EVENT', 'PHASE_TRANSITION',
                                    'COMPACTION', 'CHECKPOINT', 'IMPOSSIBILITY_DECLARATION',
                                    'USER_OVERRIDE', 'SESSION_START', 'SESSION_END',
                                    'OLLAMA_HEALTH_CHECK', 'TIER_ASSIGNMENT',
                                    'MODEL_CALL_STARTED', 'MODEL_CALL_COMPLETED',
                                    'PLAN_CORRECTION_ATTEMPT', 'PLAN_PHASE_COMPLETED',
                                    'EMBEDDING_BATCH_COMPLETED', 'TURN_STARTED',
                                    'ORIENT_TURN_STARTED', 'ORIENT_EXTRACTION_ATTEMPTED', 'ORIENT_COMPLETE',
                                    'PLAN_STEP_STARTED', 'PLAN_A_CONSTRAINTS_EXTRACTED',
                                    'PLAN_B_VALIDATION_RESULT', 'PLAN_C_STRUCTURED_OUTPUT_RESULT',
                                    'PLAN_COMPLETE', 'EXECUTE_TURN_STARTED', 'NODE_COMPLETION_DETECTED',
                                    'NODE_ADVANCED', 'EXECUTE_COMPLETE',
                                    'VERIFY_TURN_STARTED', 'DDE_CHECK_COMPLETED',
                                    'TASK_COMPLETE_ACCEPTED', 'TASK_COMPLETE_REJECTED')),
                tool_name         TEXT,
                tool_call_id      TEXT,
                tool_input        TEXT,
                tool_output       TEXT,
                payload           TEXT,
                evidence_hash     TEXT,
                esce_layer        TEXT    CHECK (esce_layer IN ('C', 'D', 'E', 'N')),
                sim_check         TEXT,
                sim_verdict       TEXT    CHECK (sim_verdict IN ('PASS', 'WARN', 'BLOCK', 'CHECKPOINT')),
                pevg_score        REAL,
                forward_signals   INTEGER,
                backward_signals  INTEGER,
                tokens_this_turn  INTEGER,
                duration_ms       INTEGER,
                created_at        INTEGER NOT NULL,
                notes             TEXT
             );
             INSERT INTO action_trace (
                trace_id, session_id, turn_number, sequence_number, phase, action_type,
                tool_name, tool_call_id, tool_input, tool_output, payload, evidence_hash,
                esce_layer, sim_check, sim_verdict, pevg_score, forward_signals,
                backward_signals, tokens_this_turn, duration_ms, created_at, notes
             )
             SELECT trace_id, session_id, turn_number, sequence_number, phase, action_type,
                tool_name, tool_call_id, tool_input, tool_output, payload, evidence_hash,
                esce_layer, sim_check, sim_verdict, pevg_score, forward_signals,
                backward_signals, tokens_this_turn, duration_ms, created_at, notes
             FROM action_trace_v23;
             DROP TABLE action_trace_v23;
             CREATE INDEX IF NOT EXISTS idx_action_trace_session_turn ON action_trace(session_id, turn_number);
             CREATE INDEX IF NOT EXISTS idx_action_trace_session_type ON action_trace(session_id, action_type);
             CREATE INDEX IF NOT EXISTS idx_action_trace_session_tool ON action_trace(session_id, tool_name);
             CREATE INDEX IF NOT EXISTS idx_action_trace_session_pevg ON action_trace(session_id, turn_number, action_type, forward_signals, backward_signals);
             CREATE INDEX IF NOT EXISTS idx_action_trace_tool_dedup ON action_trace(session_id, tool_name, evidence_hash);
             CREATE INDEX IF NOT EXISTS idx_action_trace_sequence ON action_trace(session_id, turn_number, sequence_number);
             UPDATE _schema_meta SET schema_version = 24 WHERE id = 1;",
        )?;
        tx.commit()?;
        Ok(())
    })();
    let _ = conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA legacy_alter_table = OFF;");
    result
}

/// Version 15 widens the `action_trace.action_type` CHECK with
/// 'TIER_ASSIGNMENT' (sub-phase 2.2). Same rebuild recipe as v14.
fn migrate_v14_to_v15(conn: &Connection) -> Result<(), DbError> {
    // Guard: minimal/old databases may not have action_trace yet (open()
    // creates missing tables from schema.sql right after migrating).
    let trace_exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'action_trace')",
        [],
        |r| r.get(0),
    )?;
    if !trace_exists {
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch("UPDATE _schema_meta SET schema_version = 15 WHERE id = 1;")?;
        tx.commit()?;
        return Ok(());
    }
    conn.execute_batch("PRAGMA foreign_keys = OFF; PRAGMA legacy_alter_table = ON;")?;
    let result = (|| -> Result<(), DbError> {
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(
            "ALTER TABLE action_trace RENAME TO action_trace_v14;
             CREATE TABLE action_trace (
                trace_id          TEXT PRIMARY KEY,
                session_id        TEXT    NOT NULL REFERENCES sessions(session_id),
                turn_number       INTEGER NOT NULL,
                sequence_number   INTEGER NOT NULL DEFAULT 0,
                phase             TEXT    NOT NULL,
                action_type       TEXT    NOT NULL CHECK (action_type IN (
                                    'TOOL_CALL', 'TOOL_RESULT', 'MODEL_RESPONSE', 'SIM_CHECK',
                                    'EIL_FINDING', 'VIS_FINDING', 'BUDGET_EVENT', 'PHASE_TRANSITION',
                                    'COMPACTION', 'CHECKPOINT', 'IMPOSSIBILITY_DECLARATION',
                                    'USER_OVERRIDE', 'SESSION_START', 'SESSION_END',
                                    'OLLAMA_HEALTH_CHECK', 'TIER_ASSIGNMENT')),
                tool_name         TEXT,
                tool_call_id      TEXT,
                tool_input        TEXT,
                tool_output       TEXT,
                payload           TEXT,
                evidence_hash     TEXT,
                esce_layer        TEXT    CHECK (esce_layer IN ('C', 'D', 'E', 'N')),
                sim_check         TEXT,
                sim_verdict       TEXT    CHECK (sim_verdict IN ('PASS', 'WARN', 'BLOCK', 'CHECKPOINT')),
                pevg_score        REAL,
                forward_signals   INTEGER,
                backward_signals  INTEGER,
                tokens_this_turn  INTEGER,
                duration_ms       INTEGER,
                created_at        INTEGER NOT NULL,
                notes             TEXT
             );
             INSERT INTO action_trace (
                trace_id, session_id, turn_number, sequence_number, phase, action_type,
                tool_name, tool_call_id, tool_input, tool_output, payload, evidence_hash,
                esce_layer, sim_check, sim_verdict, pevg_score, forward_signals,
                backward_signals, tokens_this_turn, duration_ms, created_at, notes
             )
             SELECT trace_id, session_id, turn_number, sequence_number, phase, action_type,
                tool_name, tool_call_id, tool_input, tool_output, payload, evidence_hash,
                esce_layer, sim_check, sim_verdict, pevg_score, forward_signals,
                backward_signals, tokens_this_turn, duration_ms, created_at, notes
             FROM action_trace_v14;
             DROP TABLE action_trace_v14;
             CREATE INDEX IF NOT EXISTS idx_action_trace_session_turn ON action_trace(session_id, turn_number);
             CREATE INDEX IF NOT EXISTS idx_action_trace_session_type ON action_trace(session_id, action_type);
             CREATE INDEX IF NOT EXISTS idx_action_trace_session_tool ON action_trace(session_id, tool_name);
             CREATE INDEX IF NOT EXISTS idx_action_trace_session_pevg ON action_trace(session_id, turn_number, action_type, forward_signals, backward_signals);
             CREATE INDEX IF NOT EXISTS idx_action_trace_tool_dedup ON action_trace(session_id, tool_name, evidence_hash);
             CREATE INDEX IF NOT EXISTS idx_action_trace_sequence ON action_trace(session_id, turn_number, sequence_number);
             UPDATE _schema_meta SET schema_version = 15 WHERE id = 1;",
        )?;
        tx.commit()?;
        Ok(())
    })();
    let _ = conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA legacy_alter_table = OFF;");
    result
}

/// Version 14 widens the `action_trace.action_type` CHECK with
/// 'OLLAMA_HEALTH_CHECK' (sub-phase 2.1). SQLite cannot alter a CHECK
/// constraint, so the table is rebuilt; `legacy_alter_table` keeps
/// `trace_payloads`' FK pointing at the name `action_trace` while swapped.
fn migrate_v13_to_v14(conn: &Connection) -> Result<(), DbError> {
    // Guard: minimal/old databases may not have action_trace yet (open()
    // creates missing tables from schema.sql right after migrating).
    let trace_exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'action_trace')",
        [],
        |r| r.get(0),
    )?;
    if !trace_exists {
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch("UPDATE _schema_meta SET schema_version = 14 WHERE id = 1;")?;
        tx.commit()?;
        return Ok(());
    }
    conn.execute_batch("PRAGMA foreign_keys = OFF; PRAGMA legacy_alter_table = ON;")?;
    let result = (|| -> Result<(), DbError> {
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(
            "ALTER TABLE action_trace RENAME TO action_trace_v13;
             CREATE TABLE action_trace (
                trace_id          TEXT PRIMARY KEY,
                session_id        TEXT    NOT NULL REFERENCES sessions(session_id),
                turn_number       INTEGER NOT NULL,
                sequence_number   INTEGER NOT NULL DEFAULT 0,
                phase             TEXT    NOT NULL,
                action_type       TEXT    NOT NULL CHECK (action_type IN (
                                    'TOOL_CALL', 'TOOL_RESULT', 'MODEL_RESPONSE', 'SIM_CHECK',
                                    'EIL_FINDING', 'VIS_FINDING', 'BUDGET_EVENT', 'PHASE_TRANSITION',
                                    'COMPACTION', 'CHECKPOINT', 'IMPOSSIBILITY_DECLARATION',
                                    'USER_OVERRIDE', 'SESSION_START', 'SESSION_END',
                                    'OLLAMA_HEALTH_CHECK')),
                tool_name         TEXT,
                tool_call_id      TEXT,
                tool_input        TEXT,
                tool_output       TEXT,
                payload           TEXT,
                evidence_hash     TEXT,
                esce_layer        TEXT    CHECK (esce_layer IN ('C', 'D', 'E', 'N')),
                sim_check         TEXT,
                sim_verdict       TEXT    CHECK (sim_verdict IN ('PASS', 'WARN', 'BLOCK', 'CHECKPOINT')),
                pevg_score        REAL,
                forward_signals   INTEGER,
                backward_signals  INTEGER,
                tokens_this_turn  INTEGER,
                duration_ms       INTEGER,
                created_at        INTEGER NOT NULL,
                notes             TEXT
             );
             INSERT INTO action_trace (
                trace_id, session_id, turn_number, sequence_number, phase, action_type,
                tool_name, tool_call_id, tool_input, tool_output, payload, evidence_hash,
                esce_layer, sim_check, sim_verdict, pevg_score, forward_signals,
                backward_signals, tokens_this_turn, duration_ms, created_at, notes
             )
             SELECT trace_id, session_id, turn_number, sequence_number, phase, action_type,
                tool_name, tool_call_id, tool_input, tool_output, payload, evidence_hash,
                esce_layer, sim_check, sim_verdict, pevg_score, forward_signals,
                backward_signals, tokens_this_turn, duration_ms, created_at, notes
             FROM action_trace_v13;
             DROP TABLE action_trace_v13;
             CREATE INDEX IF NOT EXISTS idx_action_trace_session_turn ON action_trace(session_id, turn_number);
             CREATE INDEX IF NOT EXISTS idx_action_trace_session_type ON action_trace(session_id, action_type);
             CREATE INDEX IF NOT EXISTS idx_action_trace_session_tool ON action_trace(session_id, tool_name);
             CREATE INDEX IF NOT EXISTS idx_action_trace_session_pevg ON action_trace(session_id, turn_number, action_type, forward_signals, backward_signals);
             CREATE INDEX IF NOT EXISTS idx_action_trace_tool_dedup ON action_trace(session_id, tool_name, evidence_hash);
             CREATE INDEX IF NOT EXISTS idx_action_trace_sequence ON action_trace(session_id, turn_number, sequence_number);
             UPDATE _schema_meta SET schema_version = 14 WHERE id = 1;",
        )?;
        tx.commit()?;
        Ok(())
    })();
    let _ = conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA legacy_alter_table = OFF;");
    result
}

/// Version 13 adds `_schema_meta.index_metadata` (sub-phase 1.12
/// rebuild record: stage durations, counts, verification summary).
fn migrate_v12_to_v13(conn: &Connection) -> Result<(), DbError> {
    let tx = conn.unchecked_transaction()?;
    let has_col: bool = {
        let mut stmt = tx.prepare("PRAGMA table_info(_schema_meta)")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(1))?;
        let mut found = false;
        for row in rows {
            if row? == "index_metadata" {
                found = true;
            }
        }
        found
    };
    if !has_col {
        tx.execute_batch("ALTER TABLE _schema_meta ADD COLUMN index_metadata TEXT")?;
    }
    tx.execute(
        "UPDATE _schema_meta SET schema_version = 13 WHERE id = 1",
        [],
    )?;
    tx.commit()?;
    Ok(())
}

/// Version 25 adds the session-resume columns on `sessions` and
/// the `session_state` KV table (sub-phase 3.8). Guarded column
/// adds only — no table rebuilds. Chained at both exits of
/// `migrate_v20_to_v21` (via the v23->v24 tails) and dispatched
/// directly for `from == 24`.
fn migrate_v24_to_v25(conn: &Connection) -> Result<(), DbError> {
    let sessions_exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'sessions')",
        [],
        |r| r.get(0),
    )?;
    let tx = conn.unchecked_transaction()?;
    if sessions_exists {
        let existing: Vec<String> = {
            let mut stmt = tx.prepare("PRAGMA table_info(sessions)")?;
            let cols = stmt.query_map([], |row| row.get::<_, String>(1))?;
            cols.collect::<Result<_, _>>()?
        };
        for (name, ddl) in [
            ("last_checkpoint_turn", "INTEGER"),
            ("resume_count", "INTEGER NOT NULL DEFAULT 0"),
            ("interrupted_at", "INTEGER"),
            ("interruption_reason", "TEXT"),
            ("resume_phase", "TEXT"),
            ("resume_node_index", "INTEGER"),
        ] {
            if !existing.iter().any(|c| c == name) {
                tx.execute(&format!("ALTER TABLE sessions ADD COLUMN {name} {ddl}"), [])?;
            }
        }
    }
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS session_state (
            state_id        TEXT PRIMARY KEY,
            session_id      TEXT    NOT NULL REFERENCES sessions(session_id),
            state_key       TEXT    NOT NULL,
            state_value     TEXT    NOT NULL,
            written_at      INTEGER NOT NULL,
            checkpoint_turn INTEGER NOT NULL,
            UNIQUE (session_id, state_key)
        );
        CREATE INDEX IF NOT EXISTS idx_session_state_session
            ON session_state(session_id);
        UPDATE _schema_meta SET schema_version = 25 WHERE id = 1;",
    )?;
    tx.commit()?;
    migrate_v25_to_v26(conn)
}

/// Version 26 widens the `action_trace.action_type` CHECK with
/// `SIM_RUN_COMPLETED` (sub-phase 4.1 aggregate SIM row). Same
/// rebuild recipe as v23. Chained at the end of
/// `migrate_v24_to_v25` and dispatched directly for `from == 25`.
fn migrate_v25_to_v26(conn: &Connection) -> Result<(), DbError> {
    let trace_exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'action_trace')",
        [],
        |r| r.get(0),
    )?;
    if !trace_exists {
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch("UPDATE _schema_meta SET schema_version = 26 WHERE id = 1;")?;
        tx.commit()?;
        migrate_v26_to_v27(conn)?;
        return migrate_v27_to_v28(conn);
    }
    conn.execute_batch("PRAGMA foreign_keys = OFF; PRAGMA legacy_alter_table = ON;")?;
    let result = (|| -> Result<(), DbError> {
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(
            "ALTER TABLE action_trace RENAME TO action_trace_v25;
             CREATE TABLE action_trace (
                trace_id          TEXT PRIMARY KEY,
                session_id        TEXT    NOT NULL REFERENCES sessions(session_id),
                turn_number       INTEGER NOT NULL,
                sequence_number   INTEGER NOT NULL DEFAULT 0,
                phase             TEXT    NOT NULL,
                action_type       TEXT    NOT NULL CHECK (action_type IN (
                                    'TOOL_CALL', 'TOOL_RESULT', 'MODEL_RESPONSE', 'SIM_CHECK',
                                    'SIM_RUN_COMPLETED',
                                    'EIL_FINDING', 'VIS_FINDING', 'BUDGET_EVENT', 'PHASE_TRANSITION',
                                    'COMPACTION', 'CHECKPOINT', 'IMPOSSIBILITY_DECLARATION',
                                    'USER_OVERRIDE', 'SESSION_START', 'SESSION_END',
                                    'OLLAMA_HEALTH_CHECK', 'TIER_ASSIGNMENT',
                                    'MODEL_CALL_STARTED', 'MODEL_CALL_COMPLETED',
                                    'PLAN_CORRECTION_ATTEMPT', 'PLAN_PHASE_COMPLETED',
                                    'EMBEDDING_BATCH_COMPLETED', 'TURN_STARTED',
                                    'ORIENT_TURN_STARTED', 'ORIENT_EXTRACTION_ATTEMPTED', 'ORIENT_COMPLETE',
                                    'PLAN_STEP_STARTED', 'PLAN_A_CONSTRAINTS_EXTRACTED',
                                    'PLAN_B_VALIDATION_RESULT', 'PLAN_C_STRUCTURED_OUTPUT_RESULT',
                                    'PLAN_COMPLETE',
                                    'EXECUTE_TURN_STARTED', 'NODE_COMPLETION_DETECTED',
                                    'NODE_ADVANCED', 'EXECUTE_COMPLETE',
                                    'VERIFY_TURN_STARTED', 'DDE_CHECK_COMPLETED',
                                    'TASK_COMPLETE_ACCEPTED', 'TASK_COMPLETE_REJECTED')),
                tool_name         TEXT,
                tool_call_id      TEXT,
                tool_input        TEXT,
                tool_output       TEXT,
                payload           TEXT,
                evidence_hash     TEXT,
                esce_layer        TEXT    CHECK (esce_layer IN ('C', 'D', 'E', 'N')),
                sim_check         TEXT,
                sim_verdict       TEXT    CHECK (sim_verdict IN ('PASS', 'WARN', 'BLOCK', 'CHECKPOINT')),
                pevg_score        REAL,
                forward_signals   INTEGER,
                backward_signals  INTEGER,
                tokens_this_turn  INTEGER,
                duration_ms       INTEGER,
                created_at        INTEGER NOT NULL,
                notes             TEXT
             );
             INSERT INTO action_trace (
                trace_id, session_id, turn_number, sequence_number, phase, action_type,
                tool_name, tool_call_id, tool_input, tool_output, payload, evidence_hash,
                esce_layer, sim_check, sim_verdict, pevg_score, forward_signals,
                backward_signals, tokens_this_turn, duration_ms, created_at, notes
             )
             SELECT trace_id, session_id, turn_number, sequence_number, phase, action_type,
                tool_name, tool_call_id, tool_input, tool_output, payload, evidence_hash,
                esce_layer, sim_check, sim_verdict, pevg_score, forward_signals,
                backward_signals, tokens_this_turn, duration_ms, created_at, notes
             FROM action_trace_v25;
             DROP TABLE action_trace_v25;
             CREATE INDEX IF NOT EXISTS idx_action_trace_session_turn ON action_trace(session_id, turn_number);
             CREATE INDEX IF NOT EXISTS idx_action_trace_session_type ON action_trace(session_id, action_type);
             CREATE INDEX IF NOT EXISTS idx_action_trace_session_tool ON action_trace(session_id, tool_name);
             CREATE INDEX IF NOT EXISTS idx_action_trace_session_pevg ON action_trace(session_id, turn_number, action_type, forward_signals, backward_signals);
             CREATE INDEX IF NOT EXISTS idx_action_trace_tool_dedup ON action_trace(session_id, tool_name, evidence_hash);
             CREATE INDEX IF NOT EXISTS idx_action_trace_sequence ON action_trace(session_id, turn_number, sequence_number);
             UPDATE _schema_meta SET schema_version = 26 WHERE id = 1;",
        )?;
        tx.commit()?;
        Ok(())
    })();
    let _ = conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA legacy_alter_table = OFF;");
    result?;
    migrate_v26_to_v27(conn)?;
    migrate_v27_to_v28(conn)
}

/// Version 27 widens the `action_trace.action_type` CHECK with
/// `MODEL_TIER_ESCALATION` (sub-phase 4.4 FLAE retry-rule row).
/// Same rebuild recipe as v26. Chained at the end of
/// `migrate_v25_to_v26` and dispatched directly for `from == 26`.
fn migrate_v26_to_v27(conn: &Connection) -> Result<(), DbError> {
    let trace_exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'action_trace')",
        [],
        |r| r.get(0),
    )?;
    if !trace_exists {
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch("UPDATE _schema_meta SET schema_version = 27 WHERE id = 1;")?;
        tx.commit()?;
        return Ok(());
    }
    conn.execute_batch("PRAGMA foreign_keys = OFF; PRAGMA legacy_alter_table = ON;")?;
    let result = (|| -> Result<(), DbError> {
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(
            "ALTER TABLE action_trace RENAME TO action_trace_v26;
             CREATE TABLE action_trace (
                trace_id          TEXT PRIMARY KEY,
                session_id        TEXT    NOT NULL REFERENCES sessions(session_id),
                turn_number       INTEGER NOT NULL,
                sequence_number   INTEGER NOT NULL DEFAULT 0,
                phase             TEXT    NOT NULL,
                action_type       TEXT    NOT NULL CHECK (action_type IN (
                                    'TOOL_CALL', 'TOOL_RESULT', 'MODEL_RESPONSE', 'SIM_CHECK',
                                    'SIM_RUN_COMPLETED', 'MODEL_TIER_ESCALATION',
                                    'EIL_FINDING', 'VIS_FINDING', 'BUDGET_EVENT', 'PHASE_TRANSITION',
                                    'COMPACTION', 'CHECKPOINT', 'IMPOSSIBILITY_DECLARATION',
                                    'USER_OVERRIDE', 'SESSION_START', 'SESSION_END',
                                    'OLLAMA_HEALTH_CHECK', 'TIER_ASSIGNMENT',
                                    'MODEL_CALL_STARTED', 'MODEL_CALL_COMPLETED',
                                    'PLAN_CORRECTION_ATTEMPT', 'PLAN_PHASE_COMPLETED',
                                    'EMBEDDING_BATCH_COMPLETED', 'TURN_STARTED',
                                    'ORIENT_TURN_STARTED', 'ORIENT_EXTRACTION_ATTEMPTED', 'ORIENT_COMPLETE',
                                    'PLAN_STEP_STARTED', 'PLAN_A_CONSTRAINTS_EXTRACTED',
                                    'PLAN_B_VALIDATION_RESULT', 'PLAN_C_STRUCTURED_OUTPUT_RESULT',
                                    'PLAN_COMPLETE',
                                    'EXECUTE_TURN_STARTED', 'NODE_COMPLETION_DETECTED',
                                    'NODE_ADVANCED', 'EXECUTE_COMPLETE',
                                    'VERIFY_TURN_STARTED', 'DDE_CHECK_COMPLETED',
                                    'TASK_COMPLETE_ACCEPTED', 'TASK_COMPLETE_REJECTED')),
                tool_name         TEXT,
                tool_call_id      TEXT,
                tool_input        TEXT,
                tool_output       TEXT,
                payload           TEXT,
                evidence_hash     TEXT,
                esce_layer        TEXT    CHECK (esce_layer IN ('C', 'D', 'E', 'N')),
                sim_check         TEXT,
                sim_verdict       TEXT    CHECK (sim_verdict IN ('PASS', 'WARN', 'BLOCK', 'CHECKPOINT')),
                pevg_score        REAL,
                forward_signals   INTEGER,
                backward_signals  INTEGER,
                tokens_this_turn  INTEGER,
                duration_ms       INTEGER,
                created_at        INTEGER NOT NULL,
                notes             TEXT
             );
             INSERT INTO action_trace (
                trace_id, session_id, turn_number, sequence_number, phase, action_type,
                tool_name, tool_call_id, tool_input, tool_output, payload, evidence_hash,
                esce_layer, sim_check, sim_verdict, pevg_score, forward_signals,
                backward_signals, tokens_this_turn, duration_ms, created_at, notes
             )
             SELECT trace_id, session_id, turn_number, sequence_number, phase, action_type,
                tool_name, tool_call_id, tool_input, tool_output, payload, evidence_hash,
                esce_layer, sim_check, sim_verdict, pevg_score, forward_signals,
                backward_signals, tokens_this_turn, duration_ms, created_at, notes
             FROM action_trace_v26;
             DROP TABLE action_trace_v26;
             CREATE INDEX IF NOT EXISTS idx_action_trace_session_turn ON action_trace(session_id, turn_number);
             CREATE INDEX IF NOT EXISTS idx_action_trace_session_type ON action_trace(session_id, action_type);
             CREATE INDEX IF NOT EXISTS idx_action_trace_session_tool ON action_trace(session_id, tool_name);
             CREATE INDEX IF NOT EXISTS idx_action_trace_session_pevg ON action_trace(session_id, turn_number, action_type, forward_signals, backward_signals);
             CREATE INDEX IF NOT EXISTS idx_action_trace_tool_dedup ON action_trace(session_id, tool_name, evidence_hash);
             CREATE INDEX IF NOT EXISTS idx_action_trace_sequence ON action_trace(session_id, turn_number, sequence_number);
             UPDATE _schema_meta SET schema_version = 27 WHERE id = 1;",
        )?;
        tx.commit()?;
        Ok(())
    })();
    let _ = conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA legacy_alter_table = OFF;");
    result
}

/// Version 28 widens the `action_trace.action_type` CHECK with
/// `CONTEXT_TRIMMED` (sub-phase 4.5 plan-anchor trim row).
/// Same rebuild recipe as v27. Chained at the end of
/// `migrate_v26_to_v27` and dispatched directly for `from == 27`.
fn migrate_v27_to_v28(conn: &Connection) -> Result<(), DbError> {
    let trace_exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'action_trace')",
        [],
        |r| r.get(0),
    )?;
    if !trace_exists {
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch("UPDATE _schema_meta SET schema_version = 28 WHERE id = 1;")?;
        tx.commit()?;
        return Ok(());
    }
    conn.execute_batch("PRAGMA foreign_keys = OFF; PRAGMA legacy_alter_table = ON;")?;
    let result = (|| -> Result<(), DbError> {
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(
            "ALTER TABLE action_trace RENAME TO action_trace_v27;
             CREATE TABLE action_trace (
                trace_id          TEXT PRIMARY KEY,
                session_id        TEXT    NOT NULL REFERENCES sessions(session_id),
                turn_number       INTEGER NOT NULL,
                sequence_number   INTEGER NOT NULL DEFAULT 0,
                phase             TEXT    NOT NULL,
                action_type       TEXT    NOT NULL CHECK (action_type IN (
                                    'TOOL_CALL', 'TOOL_RESULT', 'MODEL_RESPONSE', 'SIM_CHECK',
                                    'SIM_RUN_COMPLETED', 'MODEL_TIER_ESCALATION',
                                    'CONTEXT_TRIMMED',
                                    'EIL_FINDING', 'VIS_FINDING', 'BUDGET_EVENT', 'PHASE_TRANSITION',
                                    'COMPACTION', 'CHECKPOINT', 'IMPOSSIBILITY_DECLARATION',
                                    'USER_OVERRIDE', 'SESSION_START', 'SESSION_END',
                                    'OLLAMA_HEALTH_CHECK', 'TIER_ASSIGNMENT',
                                    'MODEL_CALL_STARTED', 'MODEL_CALL_COMPLETED',
                                    'PLAN_CORRECTION_ATTEMPT', 'PLAN_PHASE_COMPLETED',
                                    'EMBEDDING_BATCH_COMPLETED', 'TURN_STARTED',
                                    'ORIENT_TURN_STARTED', 'ORIENT_EXTRACTION_ATTEMPTED', 'ORIENT_COMPLETE',
                                    'PLAN_STEP_STARTED', 'PLAN_A_CONSTRAINTS_EXTRACTED',
                                    'PLAN_B_VALIDATION_RESULT', 'PLAN_C_STRUCTURED_OUTPUT_RESULT',
                                    'PLAN_COMPLETE',
                                    'EXECUTE_TURN_STARTED', 'NODE_COMPLETION_DETECTED',
                                    'NODE_ADVANCED', 'EXECUTE_COMPLETE',
                                    'VERIFY_TURN_STARTED', 'DDE_CHECK_COMPLETED',
                                    'TASK_COMPLETE_ACCEPTED', 'TASK_COMPLETE_REJECTED')),
                tool_name         TEXT,
                tool_call_id      TEXT,
                tool_input        TEXT,
                tool_output       TEXT,
                payload           TEXT,
                evidence_hash     TEXT,
                esce_layer        TEXT    CHECK (esce_layer IN ('C', 'D', 'E', 'N')),
                sim_check         TEXT,
                sim_verdict       TEXT    CHECK (sim_verdict IN ('PASS', 'WARN', 'BLOCK', 'CHECKPOINT')),
                pevg_score        REAL,
                forward_signals   INTEGER,
                backward_signals  INTEGER,
                tokens_this_turn  INTEGER,
                duration_ms       INTEGER,
                created_at        INTEGER NOT NULL,
                notes             TEXT
             );
             INSERT INTO action_trace (
                trace_id, session_id, turn_number, sequence_number, phase, action_type,
                tool_name, tool_call_id, tool_input, tool_output, payload, evidence_hash,
                esce_layer, sim_check, sim_verdict, pevg_score, forward_signals,
                backward_signals, tokens_this_turn, duration_ms, created_at, notes
             )
             SELECT trace_id, session_id, turn_number, sequence_number, phase, action_type,
                tool_name, tool_call_id, tool_input, tool_output, payload, evidence_hash,
                esce_layer, sim_check, sim_verdict, pevg_score, forward_signals,
                backward_signals, tokens_this_turn, duration_ms, created_at, notes
             FROM action_trace_v27;
             DROP TABLE action_trace_v27;
             CREATE INDEX IF NOT EXISTS idx_action_trace_session_turn ON action_trace(session_id, turn_number);
             CREATE INDEX IF NOT EXISTS idx_action_trace_session_type ON action_trace(session_id, action_type);
             CREATE INDEX IF NOT EXISTS idx_action_trace_session_tool ON action_trace(session_id, tool_name);
             CREATE INDEX IF NOT EXISTS idx_action_trace_session_pevg ON action_trace(session_id, turn_number, action_type, forward_signals, backward_signals);
             CREATE INDEX IF NOT EXISTS idx_action_trace_tool_dedup ON action_trace(session_id, tool_name, evidence_hash);
             CREATE INDEX IF NOT EXISTS idx_action_trace_sequence ON action_trace(session_id, turn_number, sequence_number);
             UPDATE _schema_meta SET schema_version = 28 WHERE id = 1;",
        )?;
        tx.commit()?;
        Ok(())
    })();
    let _ = conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA legacy_alter_table = OFF;");
    result
}

#[cfg(test)]
mod tests {
    use super::super::{open, SCHEMA_VERSION};

    /// A v2-shaped DB (9-value CHECK, meta=2, one row + FTS entry) opens,
    /// migrates to v3, keeps its row searchable, and accepts new entity types.
    #[test]
    fn v2_database_migrates_to_v3_preserving_rows_and_fts() {
        let path =
            std::env::temp_dir().join(format!("agent-schema-v3-test-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        {
            let conn = rusqlite::Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE _schema_meta (
                    id INTEGER PRIMARY KEY CHECK (id = 1),
                    schema_version INTEGER NOT NULL,
                    created_at INTEGER NOT NULL,
                    agent_version TEXT NOT NULL
                 );
                 INSERT INTO _schema_meta VALUES (1, 2, 0, '0.1.0');
                 CREATE TABLE code_entities (
                    entity_id TEXT PRIMARY KEY,
                    name TEXT NOT NULL,
                    qualified_name TEXT NOT NULL,
                    entity_type TEXT NOT NULL CHECK (entity_type IN (
                        'Function', 'Struct', 'Enum', 'Trait', 'Impl',
                        'Module', 'Const', 'TypeAlias', 'Macro')),
                    file_path TEXT NOT NULL,
                    line_start INTEGER NOT NULL,
                    line_end INTEGER NOT NULL,
                    language TEXT NOT NULL,
                    signature TEXT NOT NULL,
                    body_hash TEXT,
                    community_id INTEGER,
                    is_test INTEGER NOT NULL DEFAULT 0,
                    is_derived INTEGER NOT NULL DEFAULT 0,
                    is_public INTEGER NOT NULL DEFAULT 1,
                    doc_comment TEXT,
                    indexed_at INTEGER NOT NULL,
                    git_commit TEXT NOT NULL,
                    UNIQUE (qualified_name, git_commit)
                 );
                 CREATE VIRTUAL TABLE code_entities_fts USING fts5(
                    name, qualified_name, signature, doc_comment,
                    content='code_entities', content_rowid='rowid');
                 CREATE TRIGGER code_entities_ai AFTER INSERT ON code_entities BEGIN
                    INSERT INTO code_entities_fts(rowid, name, qualified_name, signature, doc_comment)
                    VALUES (new.rowid, new.name, new.qualified_name, new.signature, new.doc_comment);
                 END;
                 INSERT INTO code_entities VALUES (
                    'ent-1', 'legacy_fn', 'legacy_fn', 'Function', 'src/legacy.rs',
                    1, 3, 'Rust', 'fn legacy_fn()', NULL, NULL, 0, 0, 1, NULL, 0, 'abc');",
            )
            .unwrap();
        }
        let conn = open(&path).unwrap();
        let version: i64 = conn
            .query_row(
                "SELECT schema_version FROM _schema_meta WHERE id = 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
        let kept: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM code_entities WHERE entity_id = 'ent-1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(kept, 1);
        conn.execute(
            "INSERT INTO code_entities VALUES (
                'ent-2', 'Widget', 'Widget', 'Class', 'src/widget.py',
                1, 5, 'Python', 'class Widget:', NULL, NULL, 0, 0, 1, NULL, 0, 'abc')",
            [],
        )
        .unwrap();
        let hits: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM code_entities_fts WHERE code_entities_fts MATCH 'legacy_fn'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(hits, 1);
        drop(conn);
        let _ = std::fs::remove_file(&path);
    }

    /// A v3-shaped DB (meta=3, one Class row) migrates to v4: row preserved,
    /// `file_index_cache` and `unresolved_edges` accept rows.
    #[test]
    fn v3_database_migrates_to_v4_adding_indexer_tables() {
        let path =
            std::env::temp_dir().join(format!("agent-schema-v4-test-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        {
            let conn = rusqlite::Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE _schema_meta (
                    id INTEGER PRIMARY KEY CHECK (id = 1),
                    schema_version INTEGER NOT NULL,
                    created_at INTEGER NOT NULL,
                    agent_version TEXT NOT NULL
                 );
                 INSERT INTO _schema_meta VALUES (1, 3, 0, '0.1.0');
                 CREATE TABLE code_entities (
                    entity_id TEXT PRIMARY KEY,
                    name TEXT NOT NULL,
                    qualified_name TEXT NOT NULL,
                    entity_type TEXT NOT NULL CHECK (entity_type IN (
                        'Function', 'Method', 'Struct', 'Enum', 'Trait', 'Impl',
                        'Module', 'Const', 'Static', 'TypeAlias', 'Macro',
                        'Class', 'Interface', 'Property', 'Constructor')),
                    file_path TEXT NOT NULL,
                    line_start INTEGER NOT NULL,
                    line_end INTEGER NOT NULL,
                    language TEXT NOT NULL,
                    signature TEXT NOT NULL,
                    body_hash TEXT,
                    community_id INTEGER,
                    is_test INTEGER NOT NULL DEFAULT 0,
                    is_derived INTEGER NOT NULL DEFAULT 0,
                    is_public INTEGER NOT NULL DEFAULT 1,
                    doc_comment TEXT,
                    indexed_at INTEGER NOT NULL,
                    git_commit TEXT NOT NULL,
                    UNIQUE (qualified_name, git_commit)
                 );
                 INSERT INTO code_entities VALUES (
                    'ent-9', 'Widget', 'Widget', 'Class', 'src/widget.py',
                    1, 5, 'python', 'class Widget:', NULL, NULL, 0, 0, 1, NULL, 0, 'abc');",
            )
            .unwrap();
        }
        let conn = open(&path).unwrap();
        let version: i64 = conn
            .query_row(
                "SELECT schema_version FROM _schema_meta WHERE id = 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
        let kept: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM code_entities WHERE entity_id = 'ent-9'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(kept, 1);
        conn.execute(
            "INSERT INTO file_index_cache VALUES ('src/widget.py', 'deadbeef', 'abc', 1, 0, 'python', 0)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO unresolved_edges VALUES ('edge-1', NULL, 'src.widget', 'helper', 'Imports', 1.0, 'abc', 'src/widget.py')",
            [],
        )
        .unwrap();
        drop(conn);
        let _ = std::fs::remove_file(&path);
    }

    /// A v4-shaped DB migrates to v5: edge preserved with backfilled
    /// qualified names, NULL targets accepted, uniqueness enforced.
    #[test]
    fn v4_database_migrates_to_v5_rebuilding_entity_edges() {
        let path =
            std::env::temp_dir().join(format!("agent-schema-v5-test-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        {
            let conn = rusqlite::Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE _schema_meta (
                    id INTEGER PRIMARY KEY CHECK (id = 1),
                    schema_version INTEGER NOT NULL,
                    created_at INTEGER NOT NULL,
                    agent_version TEXT NOT NULL
                 );
                 INSERT INTO _schema_meta VALUES (1, 4, 0, '0.1.0');
                 CREATE TABLE code_entities (
                    entity_id TEXT PRIMARY KEY,
                    name TEXT NOT NULL,
                    qualified_name TEXT NOT NULL,
                    entity_type TEXT NOT NULL,
                    file_path TEXT NOT NULL,
                    line_start INTEGER NOT NULL,
                    line_end INTEGER NOT NULL,
                    language TEXT NOT NULL,
                    signature TEXT NOT NULL,
                    body_hash TEXT,
                    community_id INTEGER,
                    is_test INTEGER NOT NULL DEFAULT 0,
                    is_derived INTEGER NOT NULL DEFAULT 0,
                    is_public INTEGER NOT NULL DEFAULT 1,
                    doc_comment TEXT,
                    indexed_at INTEGER NOT NULL,
                    git_commit TEXT NOT NULL,
                    UNIQUE (qualified_name, git_commit)
                 );
                 CREATE TABLE entity_edges (
                    edge_id TEXT PRIMARY KEY,
                    from_entity_id TEXT NOT NULL REFERENCES code_entities(entity_id),
                    to_entity_id TEXT NOT NULL REFERENCES code_entities(entity_id),
                    edge_type TEXT NOT NULL,
                    weight REAL NOT NULL DEFAULT 1.0,
                    git_commit TEXT NOT NULL
                 );
                 INSERT INTO code_entities VALUES
                    ('e1', 'a', 'a', 'Function', 'src/a.rs', 1, 1, 'rust', 'fn a()', NULL, NULL, 0, 0, 1, NULL, 0, 'abc'),
                    ('e2', 'b', 'b', 'Function', 'src/b.rs', 1, 1, 'rust', 'fn b()', NULL, NULL, 0, 0, 1, NULL, 0, 'abc');
                 INSERT INTO entity_edges VALUES ('edge-1', 'e1', 'e2', 'Calls', 1.0, 'abc');",
            )
            .unwrap();
        }
        let conn = open(&path).unwrap();
        let version: i64 = conn
            .query_row(
                "SELECT schema_version FROM _schema_meta WHERE id = 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
        let (from_q, to_q): (String, String) = conn
            .query_row(
                "SELECT from_qualified_name, to_qualified_name FROM entity_edges WHERE edge_id = 'edge-1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!((from_q.as_str(), to_q.as_str()), ("a", "b"));
        // External (NULL target) edge accepted.
        conn.execute(
            "INSERT INTO entity_edges VALUES ('edge-2', 'e1', NULL, 'a', 'std::fmt::Display', 'Implements', 2.0, 1.0, 'abc')",
            [],
        )
        .unwrap();
        // Duplicate (from, to_qname, type) rejected.
        let dup = conn.execute(
            "INSERT INTO entity_edges VALUES ('edge-3', 'e1', NULL, 'a', 'std::fmt::Display', 'Implements', 2.0, 1.0, 'abc')",
            [],
        );
        assert!(
            dup.is_err(),
            "UNIQUE(from,to_qname,type) must reject duplicates"
        );
        drop(conn);
        let _ = std::fs::remove_file(&path);
    }

    /// A v5-shaped DB migrates to v6: meta gains the NULL tantivy hash
    /// column, version bumped, existing rows untouched.
    #[test]
    fn v5_database_migrates_to_v6_adding_tantivy_hash_column() {
        let path =
            std::env::temp_dir().join(format!("agent-schema-v6-test-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        {
            let conn = rusqlite::Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE _schema_meta (
                    id INTEGER PRIMARY KEY CHECK (id = 1),
                    schema_version INTEGER NOT NULL,
                    created_at INTEGER NOT NULL,
                    agent_version TEXT NOT NULL
                 );
                 INSERT INTO _schema_meta VALUES (1, 5, 0, '0.1.0');",
            )
            .unwrap();
        }
        let conn = open(&path).unwrap();
        let version: i64 = conn
            .query_row(
                "SELECT schema_version FROM _schema_meta WHERE id = 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
        let hash: Option<String> = conn
            .query_row(
                "SELECT tantivy_schema_hash FROM _schema_meta WHERE id = 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(hash, None);
        drop(conn);
        let _ = std::fs::remove_file(&path);
    }

    /// A v6-shaped DB migrates to v7: entity_embeddings gains
    /// source_hash/dimensions with stale-marking defaults.
    #[test]
    fn v6_database_migrates_to_v7_completing_entity_embeddings() {
        let path =
            std::env::temp_dir().join(format!("agent-schema-v7-test-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        {
            let conn = rusqlite::Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE _schema_meta (
                    id INTEGER PRIMARY KEY CHECK (id = 1),
                    schema_version INTEGER NOT NULL,
                    created_at INTEGER NOT NULL,
                    agent_version TEXT NOT NULL,
                    tantivy_schema_hash TEXT
                 );
                 INSERT INTO _schema_meta VALUES (1, 6, 0, '0.1.0', 'abc12345');
                 CREATE TABLE entity_embeddings (
                    entity_id TEXT PRIMARY KEY,
                    embedding BLOB NOT NULL,
                    model_name TEXT NOT NULL,
                    created_at INTEGER NOT NULL
                 );
                 INSERT INTO entity_embeddings VALUES ('e1', X'0000803F', 'legacy-model', 7);",
            )
            .unwrap();
        }
        let conn = open(&path).unwrap();
        let version: i64 = conn
            .query_row(
                "SELECT schema_version FROM _schema_meta WHERE id = 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
        // Pre-existing row preserved, defaults mark it stale/unknown-dim.
        let (src_hash, dims): (String, i64) = conn
            .query_row(
                "SELECT source_hash, dimensions FROM entity_embeddings WHERE entity_id = 'e1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(src_hash, "");
        assert_eq!(dims, 0);
        drop(conn);
        let _ = std::fs::remove_file(&path);
    }

    /// A v7-shaped DB migrates to v8: communities table appears.
    #[test]
    fn v7_database_migrates_to_v8_adding_communities_table() {
        let path =
            std::env::temp_dir().join(format!("agent-schema-v8-test-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        {
            let conn = rusqlite::Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE _schema_meta (
                    id INTEGER PRIMARY KEY CHECK (id = 1),
                    schema_version INTEGER NOT NULL,
                    created_at INTEGER NOT NULL,
                    agent_version TEXT NOT NULL,
                    tantivy_schema_hash TEXT
                 );
                 INSERT INTO _schema_meta VALUES (1, 7, 0, '0.1.0', 'abc12345');",
            )
            .unwrap();
        }
        let conn = open(&path).unwrap();
        let version: i64 = conn
            .query_row(
                "SELECT schema_version FROM _schema_meta WHERE id = 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
        let has_table: bool = conn
            .query_row(
                "SELECT COUNT(*) > 0 FROM sqlite_master
                 WHERE type = 'table' AND name = 'communities'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(has_table, "communities table must exist after v8 migration");
        conn.execute(
            "INSERT INTO communities (community_id, name, entity_count, git_commit, detected_at)
             VALUES (0, 'isolated', 0, 'test', 0)",
            [],
        )
        .unwrap();
        drop(conn);
        let _ = std::fs::remove_file(&path);
    }

    /// A v8-shaped DB migrates to v9: read_cache gains stat/stale columns.
    #[test]
    fn v8_database_migrates_to_v9_adding_read_cache_columns() {
        let path =
            std::env::temp_dir().join(format!("agent-schema-v9-test-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        {
            let conn = rusqlite::Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE _schema_meta (
                    id INTEGER PRIMARY KEY CHECK (id = 1),
                    schema_version INTEGER NOT NULL,
                    created_at INTEGER NOT NULL,
                    agent_version TEXT NOT NULL,
                    tantivy_schema_hash TEXT
                 );
                 INSERT INTO _schema_meta VALUES (1, 8, 0, '0.1.0', 'abc12345');
                 CREATE TABLE read_cache (
                    file_path TEXT PRIMARY KEY,
                    content_hash TEXT NOT NULL,
                    last_read_at INTEGER NOT NULL,
                    session_id TEXT NOT NULL,
                    line_count INTEGER NOT NULL
                 );
                 INSERT INTO read_cache VALUES ('src/lib.rs', 'hash1', 100, 'sess1', 42);",
            )
            .unwrap();
        }
        let conn = open(&path).unwrap();
        let version: i64 = conn
            .query_row(
                "SELECT schema_version FROM _schema_meta WHERE id = 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
        let names: Vec<String> = {
            let mut stmt = conn.prepare("PRAGMA table_info(read_cache)").unwrap();
            stmt.query_map([], |r| r.get::<_, String>(1))
                .unwrap()
                .map(|r| r.unwrap())
                .collect()
        };
        for col in [
            "stat_mtime_secs",
            "stat_mtime_nanos",
            "stat_size",
            "is_stale",
        ] {
            assert!(names.iter().any(|n| n == col), "missing column {col}");
        }
        let stale: i64 = conn
            .query_row(
                "SELECT is_stale FROM read_cache WHERE file_path = 'src/lib.rs'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(stale, 0, "pre-existing rows default to not-stale");
        conn.execute(
            "UPDATE read_cache SET stat_size = 123 WHERE file_path = 'src/lib.rs'",
            [],
        )
        .unwrap();
        drop(conn);
        let _ = std::fs::remove_file(&path);
    }

    /// A v9-shaped DB migrates to v10: schema-graph columns added,
    /// schema_constraints rebuilt with EXCLUSION allowed, rows kept.
    #[test]
    fn v9_database_migrates_to_v10_adding_schema_graph_columns() {
        let path =
            std::env::temp_dir().join(format!("agent-schema-v10-test-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        {
            let conn = rusqlite::Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE _schema_meta (
                    id INTEGER PRIMARY KEY CHECK (id = 1),
                    schema_version INTEGER NOT NULL,
                    created_at INTEGER NOT NULL,
                    agent_version TEXT NOT NULL,
                    tantivy_schema_hash TEXT
                 );
                 INSERT INTO _schema_meta VALUES (1, 9, 0, '0.1.0', 'abc12345');
                 CREATE TABLE schema_tables (
                    table_id TEXT PRIMARY KEY, name TEXT NOT NULL,
                    schema_name TEXT NOT NULL DEFAULT 'public',
                    row_count_estimate INTEGER DEFAULT 0,
                    has_data INTEGER NOT NULL DEFAULT 1,
                    indexed_at INTEGER NOT NULL, git_commit TEXT NOT NULL
                 );
                 INSERT INTO schema_tables VALUES ('t1', 'users', 'public', 0, 1, 0, 'c1');
                 CREATE TABLE schema_columns (
                    column_id TEXT PRIMARY KEY,
                    table_id TEXT NOT NULL REFERENCES schema_tables(table_id),
                    name TEXT NOT NULL, data_type TEXT NOT NULL,
                    nullable INTEGER NOT NULL, default_value TEXT,
                    position INTEGER NOT NULL,
                    is_primary_key INTEGER NOT NULL DEFAULT 0
                 );
                 INSERT INTO schema_columns VALUES ('col1', 't1', 'id', 'INTEGER', 0, NULL, 1, 1);
                 CREATE TABLE schema_constraints (
                    constraint_id TEXT PRIMARY KEY,
                    table_id TEXT NOT NULL REFERENCES schema_tables(table_id),
                    name TEXT NOT NULL,
                    constraint_type TEXT NOT NULL
                        CHECK (constraint_type IN ('PK', 'FK', 'UNIQUE', 'CHECK')),
                    column_ids TEXT NOT NULL,
                    ref_table_id TEXT REFERENCES schema_tables(table_id),
                    ref_column_ids TEXT, cascade_delete TEXT, cascade_update TEXT,
                    is_deferrable INTEGER NOT NULL DEFAULT 0
                 );
                 INSERT INTO schema_constraints VALUES
                    ('k1', 't1', 'users_pkey', 'PK', '[\"col1\"]', NULL, NULL, NULL, NULL, 0);",
            )
            .unwrap();
        }
        let conn = open(&path).unwrap();
        let version: i64 = conn
            .query_row(
                "SELECT schema_version FROM _schema_meta WHERE id = 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
        let names = |table: &str| -> Vec<String> {
            let mut stmt = conn
                .prepare(&format!("PRAGMA table_info({table})"))
                .unwrap();
            stmt.query_map([], |r| r.get::<_, String>(1))
                .unwrap()
                .map(|r| r.unwrap())
                .collect()
        };
        assert!(names("_schema_meta")
            .iter()
            .any(|n| n == "database_dialect"));
        assert!(names("schema_tables").iter().any(|n| n == "has_drift"));
        let col_names = names("schema_columns");
        assert!(col_names.iter().any(|n| n == "data_type_category"));
        assert!(col_names.iter().any(|n| n == "is_definition"));
        let kept: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM schema_constraints WHERE constraint_id = 'k1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(kept, 1, "rebuild must preserve existing constraint rows");
        conn.execute(
            "INSERT INTO schema_constraints VALUES
                ('k2', 't1', 'users_excl', 'EXCLUSION', '[\"col1\"]', NULL, NULL, NULL, NULL, 0)",
            [],
        )
        .unwrap();
        conn.execute(
            "UPDATE _schema_meta SET database_dialect = 'postgresql' WHERE id = 1",
            [],
        )
        .unwrap();
        drop(conn);
        let _ = std::fs::remove_file(&path);
    }

    /// A v10-shaped DB migrates to v11: entity_edges rebuilt with
    /// 'Migrates' allowed, existing edges preserved.
    #[test]
    fn v10_database_migrates_to_v11_allowing_migrates_edges() {
        let path =
            std::env::temp_dir().join(format!("agent-schema-v11-test-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        {
            let conn = rusqlite::Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE _schema_meta (
                    id INTEGER PRIMARY KEY CHECK (id = 1),
                    schema_version INTEGER NOT NULL,
                    created_at INTEGER NOT NULL,
                    agent_version TEXT NOT NULL,
                    tantivy_schema_hash TEXT,
                    database_dialect TEXT
                 );
                 INSERT INTO _schema_meta VALUES (1, 10, 0, '0.1.0', 'abc12345', NULL);
                 CREATE TABLE code_entities (
                    entity_id TEXT PRIMARY KEY, file_path TEXT, name TEXT,
                    entity_type TEXT, community_id INTEGER, is_test INTEGER,
                    language TEXT, is_derived INTEGER
                 );
                 INSERT INTO code_entities (entity_id) VALUES ('e1');
                 CREATE TABLE entity_edges (
                    edge_id TEXT PRIMARY KEY,
                    from_entity_id TEXT NOT NULL REFERENCES code_entities(entity_id),
                    to_entity_id TEXT REFERENCES code_entities(entity_id),
                    from_qualified_name TEXT NOT NULL,
                    to_qualified_name TEXT NOT NULL,
                    edge_type TEXT NOT NULL CHECK (edge_type IN (
                        'Calls', 'Imports', 'Implements', 'Tests', 'Extends', 'Uses', 'References')),
                    weight REAL NOT NULL DEFAULT 1.0,
                    confidence REAL NOT NULL DEFAULT 1.0,
                    git_commit TEXT NOT NULL,
                    UNIQUE (from_entity_id, to_qualified_name, edge_type)
                 );
                 INSERT INTO entity_edges VALUES
                    ('x1', 'e1', NULL, 'mod::f', 'mod::g', 'Calls', 1.0, 1.0, 'c1');",
            )
            .unwrap();
        }
        let conn = open(&path).unwrap();
        let version: i64 = conn
            .query_row(
                "SELECT schema_version FROM _schema_meta WHERE id = 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
        let kept: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM entity_edges WHERE edge_id = 'x1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(kept, 1, "rebuild must preserve existing edges");
        conn.execute(
            "INSERT INTO entity_edges VALUES
                ('x2', 'e1', NULL, 'mod::User', 'custom_users', 'Migrates', 1.0, 1.0, 'c1')",
            [],
        )
        .unwrap();
        drop(conn);
        let _ = std::fs::remove_file(&path);
    }

    /// A v11-shaped DB migrates to v12: composite edge index and
    /// dfpep_cache table created, existing edges preserved.
    #[test]
    fn v11_database_migrates_to_v12_dfpep_index_and_cache() {
        let path =
            std::env::temp_dir().join(format!("agent-schema-v12-test-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        {
            let conn = rusqlite::Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE _schema_meta (
                    id INTEGER PRIMARY KEY CHECK (id = 1),
                    schema_version INTEGER NOT NULL,
                    created_at INTEGER NOT NULL,
                    agent_version TEXT NOT NULL,
                    tantivy_schema_hash TEXT,
                    database_dialect TEXT
                 );
                 INSERT INTO _schema_meta VALUES (1, 11, 0, '0.1.0', 'abc12345', NULL);
                 CREATE TABLE code_entities (
                    entity_id TEXT PRIMARY KEY, file_path TEXT, name TEXT,
                    entity_type TEXT, community_id INTEGER, is_test INTEGER,
                    language TEXT, is_derived INTEGER
                 );
                 INSERT INTO code_entities (entity_id) VALUES ('e1');
                 CREATE TABLE entity_edges (
                    edge_id TEXT PRIMARY KEY,
                    from_entity_id TEXT NOT NULL REFERENCES code_entities(entity_id),
                    to_entity_id TEXT REFERENCES code_entities(entity_id),
                    from_qualified_name TEXT NOT NULL,
                    to_qualified_name TEXT NOT NULL,
                    edge_type TEXT NOT NULL CHECK (edge_type IN (
                        'Calls', 'Imports', 'Implements', 'Tests', 'Extends',
                        'Uses', 'References', 'Migrates')),
                    weight REAL NOT NULL DEFAULT 1.0,
                    confidence REAL NOT NULL DEFAULT 1.0,
                    git_commit TEXT NOT NULL,
                    UNIQUE (from_entity_id, to_qualified_name, edge_type)
                 );
                 INSERT INTO entity_edges VALUES
                    ('x1', 'e1', NULL, 'mod::User', 'custom_users', 'Migrates', 1.0, 1.0, 'c1');",
            )
            .unwrap();
        }
        let conn = open(&path).unwrap();
        let version: i64 = conn
            .query_row(
                "SELECT schema_version FROM _schema_meta WHERE id = 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
        let kept: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM entity_edges WHERE edge_id = 'x1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(kept, 1, "index creation must preserve existing edges");
        let idx: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index'
                 AND name = 'idx_entity_edges_to_type'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(idx, 1, "composite edge index must exist");
        conn.execute(
            "INSERT INTO dfpep_cache VALUES ('c1', '[\"e1\"]', '[]', 'abc', '{}', 0)",
            [],
        )
        .unwrap();
        drop(conn);
        let _ = std::fs::remove_file(&path);
    }

    /// A v12-shaped DB migrates to v13: index_metadata column
    /// added, existing metadata preserved, value round-trips.
    #[test]
    fn v12_database_migrates_to_v13_index_metadata() {
        let path =
            std::env::temp_dir().join(format!("agent-schema-v13-test-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        {
            let conn = rusqlite::Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE _schema_meta (
                    id INTEGER PRIMARY KEY CHECK (id = 1),
                    schema_version INTEGER NOT NULL,
                    created_at INTEGER NOT NULL,
                    agent_version TEXT NOT NULL,
                    tantivy_schema_hash TEXT,
                    database_dialect TEXT
                 );
                 INSERT INTO _schema_meta VALUES (1, 12, 0, '0.1.0', 'abc12345', NULL);
                 CREATE TABLE code_entities (
                    entity_id TEXT PRIMARY KEY, file_path TEXT, name TEXT,
                    entity_type TEXT, community_id INTEGER, is_test INTEGER,
                    language TEXT, is_derived INTEGER
                 );
                 INSERT INTO code_entities (entity_id) VALUES ('e1');",
            )
            .unwrap();
        }
        let conn = open(&path).unwrap();
        let version: i64 = conn
            .query_row(
                "SELECT schema_version FROM _schema_meta WHERE id = 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
        conn.execute(
            "UPDATE _schema_meta SET index_metadata = '{\"git_commit\":\"abc\"}' WHERE id = 1",
            [],
        )
        .unwrap();
        let stored: String = conn
            .query_row(
                "SELECT index_metadata FROM _schema_meta WHERE id = 1",
                [],
                |r| r.get::<_, Option<String>>(0),
            )
            .unwrap()
            .unwrap();
        assert!(stored.contains("abc"), "metadata round-trips: {stored}");
        drop(conn);
        let _ = std::fs::remove_file(&path);
    }

    /// A v26-shaped DB migrates to v27: rows preserved and the
    /// new MODEL_TIER_ESCALATION action type is accepted (4.4).
    #[test]
    fn v26_database_migrates_to_v27_accepting_model_tier_escalation() {
        let path =
            std::env::temp_dir().join(format!("agent-schema-v27-test-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        {
            let conn = rusqlite::Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE _schema_meta (
                    id INTEGER PRIMARY KEY CHECK (id = 1),
                    schema_version INTEGER NOT NULL,
                    created_at INTEGER NOT NULL,
                    agent_version TEXT NOT NULL,
                    tantivy_schema_hash TEXT,
                    database_dialect TEXT
                 );
                 INSERT INTO _schema_meta VALUES (1, 26, 0, '0.1.0', 'abc12345', NULL);
                 CREATE TABLE sessions (
                    session_id TEXT PRIMARY KEY, status TEXT, created_at INTEGER
                 );
                 INSERT INTO sessions VALUES ('s1', 'active', 0);
                 CREATE TABLE action_trace (
                    trace_id TEXT PRIMARY KEY,
                    session_id TEXT NOT NULL REFERENCES sessions(session_id),
                    turn_number INTEGER NOT NULL,
                    sequence_number INTEGER NOT NULL DEFAULT 0,
                    phase TEXT NOT NULL,
                    action_type TEXT NOT NULL CHECK (action_type IN ('SIM_RUN_COMPLETED')),
                    tool_name TEXT, tool_call_id TEXT, tool_input TEXT, tool_output TEXT,
                    payload TEXT, evidence_hash TEXT, esce_layer TEXT, sim_check TEXT,
                    sim_verdict TEXT, pevg_score REAL, forward_signals INTEGER,
                    backward_signals INTEGER, tokens_this_turn INTEGER,
                    duration_ms INTEGER, created_at INTEGER NOT NULL, notes TEXT
                 );
                 INSERT INTO action_trace (trace_id, session_id, turn_number, phase, action_type, created_at)
                 VALUES ('t1', 's1', 1, 'EXECUTE', 'SIM_RUN_COMPLETED', 0);",
            )
            .unwrap();
        }
        let conn = open(&path).unwrap();
        let version: i64 = conn
            .query_row(
                "SELECT schema_version FROM _schema_meta WHERE id = 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
        assert_eq!(version, 28);
        let preserved: i64 = conn
            .query_row("SELECT COUNT(*) FROM action_trace", [], |r| r.get(0))
            .unwrap();
        assert_eq!(preserved, 1, "pre-v27 rows survive the rebuild");
        conn.execute(
            "INSERT INTO action_trace (trace_id, session_id, turn_number, phase, action_type, created_at)
             VALUES ('t2', 's1', 2, 'EXECUTE', 'MODEL_TIER_ESCALATION', 0)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO action_trace (trace_id, session_id, turn_number, phase, action_type, created_at)
             VALUES ('t3', 's1', 3, 'EXECUTE', 'CONTEXT_TRIMMED', 0)",
            [],
        )
        .unwrap();
        drop(conn);
        let _ = std::fs::remove_file(&path);
    }
}
