-- Agent database schema, version 13 (v13: _schema_meta.index_metadata
-- rebuild record for sub-phase 1.12; v12: DFPEP composite edge index +
-- dfpep_cache for sub-phase 1.11; v11: 'Migrates' edge type for
-- sub-phase 1.10 ORM links; v10: schema-graph columns for
-- sub-phase 1.10; v9: read_cache stat/stale columns for
-- sub-phase 1.9; v8: communities table for sub-phase 1.7
-- Louvain detection; v7: entity_embeddings gains source_hash +
-- dimensions for sub-phase 1.5 semantic index; v6: _schema_meta.tantivy_schema_hash
-- for sub-phase 1.4 BM25 index lifecycle; v5: entity_edges gains nullable
-- to_entity_id + qualified-name columns + confidence for sub-phase 1.3
-- resolution; v4: file_index_cache + unresolved_edges; v3 widened entity_type CHECK).
-- Table order follows foreign-key dependency layers.
-- Every statement is idempotent (IF NOT EXISTS) so first-run init can be retried.
-- Write baseline (Phase 0 validation, 2026-12-27): 1,000 action_trace rows in
-- one transaction on a file DB (WAL, page_size 8192) took ~39ms; the
-- phase0_audit test asserts <100ms on an in-memory DB.

-- ─── LAYER 1: no foreign keys ────────────────────────────────────────────────

CREATE TABLE IF NOT EXISTS _schema_meta (
    id                  INTEGER PRIMARY KEY CHECK (id = 1),
    schema_version      INTEGER NOT NULL,
    created_at          INTEGER NOT NULL,
    agent_version       TEXT    NOT NULL,
    tantivy_schema_hash TEXT,
    database_dialect    TEXT,
    index_metadata      TEXT
);

CREATE TABLE IF NOT EXISTS sessions (
    session_id       TEXT PRIMARY KEY,
    task_description TEXT    NOT NULL,
    status           TEXT    NOT NULL CHECK (status IN ('RUNNING', 'COMPLETED', 'FAILED', 'HALTED', 'RESUMED')),
    phase            TEXT    NOT NULL CHECK (phase IN ('ORIENT', 'PLAN', 'EXECUTE', 'VERIFY')),
    complexity       TEXT    CHECK (complexity IN ('Simple', 'Moderate', 'Complex')),
    token_budget     INTEGER,
    tokens_used      INTEGER NOT NULL DEFAULT 0,
    overhead_tokens  INTEGER NOT NULL DEFAULT 0,
    total_turns      INTEGER NOT NULL DEFAULT 0,
    current_turn     INTEGER NOT NULL DEFAULT 0,
    tier1_model      TEXT,
    tier2_model      TEXT,
    tier3_model      TEXT,
    prompt_version   INTEGER NOT NULL DEFAULT 0,
    git_branch       TEXT,
    git_commit       TEXT,
    project_root     TEXT    NOT NULL,
    created_at       INTEGER NOT NULL,
    updated_at       INTEGER NOT NULL,
    completed_at     INTEGER,
    last_checkpoint_turn INTEGER,
    resume_count     INTEGER NOT NULL DEFAULT 0,
    interrupted_at   INTEGER,
    interruption_reason TEXT,
    resume_phase     TEXT,
    resume_node_index INTEGER
);
CREATE INDEX IF NOT EXISTS idx_sessions_status ON sessions(status);

-- Sub-phase 3.8: per-session state blobs for resume (KV store).
CREATE TABLE IF NOT EXISTS session_state (
    state_id        TEXT PRIMARY KEY,
    session_id      TEXT    NOT NULL REFERENCES sessions(session_id),
    state_key       TEXT    NOT NULL,
    state_value     TEXT    NOT NULL,
    written_at      INTEGER NOT NULL,
    checkpoint_turn INTEGER NOT NULL,
    UNIQUE (session_id, state_key)
);
CREATE INDEX IF NOT EXISTS idx_session_state_session ON session_state(session_id);
CREATE INDEX IF NOT EXISTS idx_sessions_created_at ON sessions(created_at);

CREATE TABLE IF NOT EXISTS git_convention_cache (
    project_root          TEXT PRIMARY KEY,
    conventional_commits  INTEGER NOT NULL DEFAULT 0,
    commit_message_pattern TEXT,
    protected_branches    TEXT    NOT NULL,
    squash_policy         TEXT,
    detection_commit      TEXT    NOT NULL,
    detected_at           INTEGER NOT NULL
);

-- ─── LAYER 2: reference layer 1 ──────────────────────────────────────────────

CREATE TABLE IF NOT EXISTS action_trace (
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
CREATE INDEX IF NOT EXISTS idx_action_trace_session_turn ON action_trace(session_id, turn_number);
CREATE INDEX IF NOT EXISTS idx_action_trace_session_type ON action_trace(session_id, action_type);
CREATE INDEX IF NOT EXISTS idx_action_trace_session_tool ON action_trace(session_id, tool_name);
CREATE INDEX IF NOT EXISTS idx_action_trace_session_pevg ON action_trace(session_id, turn_number, action_type, forward_signals, backward_signals);
CREATE INDEX IF NOT EXISTS idx_action_trace_tool_dedup ON action_trace(session_id, tool_name, evidence_hash);
CREATE INDEX IF NOT EXISTS idx_action_trace_sequence ON action_trace(session_id, turn_number, sequence_number);

CREATE TABLE IF NOT EXISTS trace_payloads (
    trace_id   TEXT PRIMARY KEY REFERENCES action_trace(trace_id),
    payload    BLOB    NOT NULL,
    size_bytes INTEGER NOT NULL,
    compressed INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS code_entities (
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
CREATE INDEX IF NOT EXISTS idx_code_entities_file ON code_entities(file_path);
CREATE INDEX IF NOT EXISTS idx_code_entities_name ON code_entities(name);
CREATE INDEX IF NOT EXISTS idx_code_entities_type ON code_entities(entity_type);
CREATE INDEX IF NOT EXISTS idx_code_entities_community ON code_entities(community_id);
CREATE INDEX IF NOT EXISTS idx_code_entities_test_lang ON code_entities(is_test, language);
CREATE INDEX IF NOT EXISTS idx_code_entities_derived ON code_entities(is_derived);

-- Incremental indexer state (sub-phase 1.2): one row per indexed file.
CREATE TABLE IF NOT EXISTS file_index_cache (
    file_path    TEXT PRIMARY KEY,
    file_hash    TEXT    NOT NULL,
    git_commit   TEXT    NOT NULL,
    entity_count INTEGER NOT NULL,
    edge_count   INTEGER NOT NULL,
    language     TEXT    NOT NULL,
    indexed_at   INTEGER NOT NULL
);

-- Edges whose target entity is not resolved yet (filled by sub-phase 1.3
-- into entity_edges). Exactly one source per row by convention:
-- from_entity_id for in-entity sources, source_module for file-scope ones.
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

CREATE TABLE IF NOT EXISTS flaky_registry (
    test_id             TEXT PRIMARY KEY,
    test_file           TEXT    NOT NULL,
    first_seen_at       INTEGER NOT NULL,
    last_seen_at        INTEGER NOT NULL,
    pass_count          INTEGER NOT NULL DEFAULT 0,
    fail_count          INTEGER NOT NULL DEFAULT 0,
    flaky_category      TEXT    CHECK (flaky_category IN (
                          'CONCURRENCY', 'ASYNC_WAIT', 'RESOURCE_LEAK',
                          'TIMING', 'ORDER_DEPENDENT', 'UNKNOWN')),
    quarantine_status   TEXT    NOT NULL DEFAULT 'ACTIVE'
                          CHECK (quarantine_status IN ('ACTIVE', 'RESOLVED', 'MUTED')),
    consecutive_passes  INTEGER NOT NULL DEFAULT 0,
    quarantine_lifted_at INTEGER
);
CREATE INDEX IF NOT EXISTS idx_flaky_registry_status ON flaky_registry(quarantine_status);
CREATE INDEX IF NOT EXISTS idx_flaky_registry_file ON flaky_registry(test_file);

CREATE TABLE IF NOT EXISTS project_memory (
    memory_id         TEXT PRIMARY KEY,
    category          TEXT    NOT NULL CHECK (category IN (
                        'CONVENTION', 'API_NOTE', 'BUG_PATTERN', 'CONSTRAINT',
                        'DOMAIN_RULE', 'ARCHITECTURAL_NOTE', 'TOOL_PREFERENCE')),
    title             TEXT    NOT NULL,
    content           TEXT    NOT NULL,
    related_files     TEXT,
    related_entities  TEXT,
    git_commit        TEXT    NOT NULL,
    invalidation_files TEXT,
    access_count      INTEGER NOT NULL DEFAULT 0,
    last_accessed_at  INTEGER,
    created_at        INTEGER NOT NULL,
    created_by_session TEXT   NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_project_memory_access ON project_memory(access_count DESC, last_accessed_at DESC);

CREATE TABLE IF NOT EXISTS schema_tables (
    table_id           TEXT PRIMARY KEY,
    name               TEXT    NOT NULL,
    schema_name        TEXT    NOT NULL DEFAULT 'public',
    row_count_estimate INTEGER DEFAULT 0,
    has_data           INTEGER NOT NULL DEFAULT 1,
    indexed_at         INTEGER NOT NULL,
    git_commit         TEXT    NOT NULL,
    has_drift          INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS constraints (
    constraint_id   TEXT PRIMARY KEY,
    session_id      TEXT REFERENCES sessions(session_id),
    priority        INTEGER NOT NULL CHECK (priority IN (1, 2, 3)),
    category        TEXT    NOT NULL CHECK (category IN (
                      'SCOPE', 'GIT', 'BUSINESS_RULE', 'SAFETY', 'STYLE', 'PROCESS')),
    description     TEXT    NOT NULL,
    machine_check   TEXT,
    source          TEXT    NOT NULL CHECK (source IN (
                      'USER_EXPLICIT', 'CONTRIBUTING_MD', 'AGENTS_MD',
                      'CONFIG_TOML', 'CODE_CONVENTION_DETECTED', 'IAL_DERIVED')),
    violation_count INTEGER NOT NULL DEFAULT 0,
    active          INTEGER NOT NULL DEFAULT 1,
    created_at      INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_constraints_priority_active ON constraints(priority, active);
CREATE INDEX IF NOT EXISTS idx_constraints_category ON constraints(category);

CREATE TABLE IF NOT EXISTS feasibility_checks (
    check_id               TEXT PRIMARY KEY,
    session_id             TEXT    NOT NULL REFERENCES sessions(session_id),
    check_phase            TEXT    NOT NULL CHECK (check_phase IN ('PRE_TASK', 'RUNTIME')),
    check_type             TEXT    NOT NULL CHECK (check_type IN (
                             'PERMISSION', 'DEPENDENCY', 'CIRCULAR', 'RESOURCE', 'API')),
    result                 TEXT    NOT NULL CHECK (result IN (
                             'FEASIBLE', 'INFEASIBLE', 'FEASIBLE_WITH_CHANGE', 'AMBIGUOUS')),
    evidence               TEXT    NOT NULL,
    impossibility_category TEXT,
    approaches_tried       TEXT,
    created_at             INTEGER NOT NULL,
    turn_number            INTEGER
);

CREATE TABLE IF NOT EXISTS task_plans (
    plan_id             TEXT PRIMARY KEY,
    session_id          TEXT    NOT NULL REFERENCES sessions(session_id),
    complexity          TEXT    NOT NULL CHECK (complexity IN ('Simple', 'Moderate', 'Complex')),
    token_budget        INTEGER NOT NULL,
    nodes               TEXT    NOT NULL,
    edges               TEXT    NOT NULL,
    parallel_groups     TEXT    NOT NULL,
    critical_path       TEXT    NOT NULL,
    multi_agent_viable  INTEGER NOT NULL DEFAULT 0,
    estimated_turns     INTEGER,
    schema_version      INTEGER NOT NULL DEFAULT 1,
    constraint_document TEXT,
    checkpoint          TEXT,
    checkpoint_count    INTEGER NOT NULL DEFAULT 0,
    completion_evidence TEXT,
    created_at          INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS compaction_gists (
    gist_id           TEXT PRIMARY KEY,
    session_id        TEXT    NOT NULL REFERENCES sessions(session_id),
    compaction_number INTEGER NOT NULL,
    trigger_reason    TEXT    NOT NULL CHECK (trigger_reason IN (
                        'WARN_THRESHOLD', 'MANDATORY_THRESHOLD', 'TURN_LIMIT', 'STATE_DRIFT')),
    tokens_before     INTEGER NOT NULL,
    tokens_after      INTEGER NOT NULL,
    task_gist         TEXT    NOT NULL,
    entity_gist       TEXT    NOT NULL,
    evidence_gist     TEXT    NOT NULL,
    scope_gist        TEXT    NOT NULL,
    continuity_gist   TEXT    NOT NULL,
    created_at        INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS package_audits (
    audit_id          TEXT PRIMARY KEY,
    package_name      TEXT    NOT NULL,
    package_version   TEXT    NOT NULL,
    ecosystem         TEXT    NOT NULL,
    gate1_verdict     TEXT    NOT NULL CHECK (gate1_verdict IN ('PASS', 'WARN', 'BLOCK')),
    gate1_detail      TEXT,
    gate2_verdict     TEXT    NOT NULL CHECK (gate2_verdict IN ('PASS', 'WARN', 'BLOCK')),
    gate2_detail      TEXT,
    gate3_verdict     TEXT    NOT NULL CHECK (gate3_verdict IN ('PASS', 'WARN', 'BLOCK')),
    gate3_detail      TEXT,
    gate4_verdict     TEXT    NOT NULL CHECK (gate4_verdict IN ('PASS', 'WARN', 'BLOCK')),
    gate4_detail      TEXT,
    gate5_verdict     TEXT    NOT NULL CHECK (gate5_verdict IN ('PASS', 'WARN', 'BLOCK')),
    gate5_detail      TEXT,
    overall_verdict   TEXT    NOT NULL CHECK (overall_verdict IN ('PASS', 'WARN', 'BLOCK')),
    installed_version TEXT,
    audited_at        INTEGER NOT NULL,
    expires_at        INTEGER NOT NULL
);
CREATE UNIQUE INDEX IF NOT EXISTS idx_package_audit_key ON package_audits(package_name, package_version, ecosystem);
CREATE INDEX IF NOT EXISTS idx_package_audits_expires ON package_audits(expires_at);

CREATE TABLE IF NOT EXISTS process_registry (
    process_id          TEXT PRIMARY KEY,
    pid                 INTEGER,
    session_id          TEXT    NOT NULL REFERENCES sessions(session_id),
    command             TEXT    NOT NULL,
    purpose             TEXT    NOT NULL,
    status              TEXT    NOT NULL CHECK (status IN ('STARTING', 'RUNNING', 'STOPPED', 'CRASHED', 'KILLED')),
    lifecycle_type      TEXT    NOT NULL CHECK (lifecycle_type IN ('TRANSIENT', 'PERSISTENT')),
    health_check_type   TEXT    CHECK (health_check_type IN ('TCP_PORT', 'HTTP_URL', 'FILE_EXISTS', 'PID_ALIVE', 'NONE')),
    health_check_target TEXT,
    port_bindings       TEXT,
    working_dir         TEXT    NOT NULL,
    last_health_check_at INTEGER,
    last_health_status  TEXT    CHECK (last_health_status IN ('HEALTHY', 'UNHEALTHY', 'UNKNOWN')),
    started_at          INTEGER,
    stopped_at          INTEGER,
    exit_code           INTEGER,
    last_output_lines   TEXT
);
CREATE INDEX IF NOT EXISTS idx_process_registry_session ON process_registry(session_id);
CREATE INDEX IF NOT EXISTS idx_process_registry_status ON process_registry(status);

-- ─── LAYER 3: reference layer 2 ──────────────────────────────────────────────

CREATE TABLE IF NOT EXISTS entity_edges (
    edge_id              TEXT PRIMARY KEY,
    from_entity_id       TEXT    NOT NULL REFERENCES code_entities(entity_id),
    to_entity_id         TEXT    REFERENCES code_entities(entity_id),
    from_qualified_name  TEXT    NOT NULL,
    to_qualified_name    TEXT    NOT NULL,
    edge_type            TEXT    NOT NULL CHECK (edge_type IN (
                         'Calls', 'Imports', 'Implements', 'Tests', 'Extends', 'Uses', 'References', 'Migrates')),
    weight               REAL    NOT NULL DEFAULT 1.0,
    confidence           REAL    NOT NULL DEFAULT 1.0,
    git_commit           TEXT    NOT NULL,
    UNIQUE (from_entity_id, to_qualified_name, edge_type)
);
CREATE INDEX IF NOT EXISTS idx_entity_edges_from ON entity_edges(from_entity_id);
CREATE INDEX IF NOT EXISTS idx_entity_edges_to ON entity_edges(to_entity_id);
CREATE INDEX IF NOT EXISTS idx_entity_edges_type ON entity_edges(edge_type);
CREATE INDEX IF NOT EXISTS idx_entity_edges_from_type ON entity_edges(from_entity_id, edge_type);
CREATE INDEX IF NOT EXISTS idx_entity_edges_to_type ON entity_edges(to_entity_id, edge_type)
    WHERE to_entity_id IS NOT NULL;

CREATE TABLE IF NOT EXISTS dfpep_cache (
    cache_id            TEXT PRIMARY KEY,
    primary_entity_ids  TEXT NOT NULL,
    change_intent       TEXT NOT NULL,
    git_commit          TEXT NOT NULL,
    result_json         TEXT NOT NULL,
    created_at          INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS entity_embeddings (
    entity_id   TEXT PRIMARY KEY REFERENCES code_entities(entity_id),
    embedding   BLOB NOT NULL,
    model_name  TEXT NOT NULL,
    created_at  INTEGER NOT NULL,
    dimensions  INTEGER NOT NULL DEFAULT 0,
    source_hash TEXT NOT NULL DEFAULT ''
);

CREATE TABLE IF NOT EXISTS communities (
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

CREATE TABLE IF NOT EXISTS read_cache (
    file_path    TEXT PRIMARY KEY,
    content_hash TEXT    NOT NULL,
    last_read_at INTEGER NOT NULL,
    session_id       TEXT    NOT NULL REFERENCES sessions(session_id),
    line_count       INTEGER NOT NULL,
    stat_mtime_secs  INTEGER,
    stat_mtime_nanos INTEGER,
    stat_size        INTEGER,
    is_stale         INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS idx_read_cache_session ON read_cache(session_id);

CREATE TABLE IF NOT EXISTS test_baselines (
    baseline_id TEXT PRIMARY KEY,
    session_id  TEXT    NOT NULL REFERENCES sessions(session_id),
    test_id     TEXT    NOT NULL,
    test_file   TEXT    NOT NULL,
    status      TEXT    NOT NULL CHECK (status IN ('PASS', 'FAIL', 'SKIP', 'ERROR')),
    output_hash TEXT,
    duration_ms INTEGER,
    git_commit  TEXT    NOT NULL,
    recorded_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_test_baselines_session_test ON test_baselines(session_id, test_id);
CREATE INDEX IF NOT EXISTS idx_test_baselines_session_status ON test_baselines(session_id, status);
CREATE INDEX IF NOT EXISTS idx_test_baselines_commit ON test_baselines(git_commit);

CREATE TABLE IF NOT EXISTS tig_snapshots (
    snapshot_id           TEXT PRIMARY KEY,
    session_id            TEXT    NOT NULL REFERENCES sessions(session_id),
    test_entity_id        TEXT    NOT NULL REFERENCES code_entities(entity_id),
    test_file             TEXT    NOT NULL,
    test_name             TEXT    NOT NULL,
    assertion_count       INTEGER NOT NULL,
    strong_assertion_count INTEGER NOT NULL,
    medium_assertion_count INTEGER NOT NULL,
    weak_assertion_count  INTEGER NOT NULL,
    has_no_assertion      INTEGER NOT NULL DEFAULT 0,
    mock_count            INTEGER NOT NULL,
    input_diversity       INTEGER NOT NULL,
    ast_fingerprint       TEXT    NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_tig_snapshots_session_entity ON tig_snapshots(session_id, test_entity_id);
CREATE INDEX IF NOT EXISTS idx_tig_snapshots_file ON tig_snapshots(test_file);

CREATE TABLE IF NOT EXISTS tig_verdicts (
    verdict_id     TEXT PRIMARY KEY,
    session_id     TEXT    NOT NULL REFERENCES sessions(session_id),
    turn_number    INTEGER NOT NULL,
    test_file      TEXT    NOT NULL,
    test_entity_id TEXT,
    verdict        TEXT    NOT NULL CHECK (verdict IN ('ALLOW', 'ALLOW_WITH_NOTE', 'WARN', 'BLOCK')),
    nqd_score      INTEGER NOT NULL,
    findings       TEXT    NOT NULL,
    created_at     INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS user_overrides (
    override_id            TEXT PRIMARY KEY,
    session_id             TEXT    NOT NULL REFERENCES sessions(session_id),
    turn_number            INTEGER NOT NULL,
    trigger_type           TEXT    NOT NULL CHECK (trigger_type IN (
                             'S1_FALSE_VERIFICATION_CLAIM', 'S2_ERROR_DISMISSAL', 'S3_CONFIDENCE_PRESSURE')),
    claimed_check          TEXT    NOT NULL,
    rerun_result           TEXT    NOT NULL CHECK (rerun_result IN ('CONFIRMED', 'CONTRADICTED')),
    override_accepted      INTEGER NOT NULL DEFAULT 0,
    check_state_at_override TEXT,
    user_message           TEXT    NOT NULL,
    created_at             INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS protected_work (
    protected_id    TEXT PRIMARY KEY,
    session_id      TEXT    NOT NULL REFERENCES sessions(session_id),
    file_path       TEXT    NOT NULL,
    hunk_index      INTEGER NOT NULL,
    line_start      INTEGER NOT NULL,
    line_end        INTEGER NOT NULL,
    content_hash    TEXT    NOT NULL,
    content_preview TEXT    NOT NULL,
    recorded_at     INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS schema_columns (
    column_id      TEXT PRIMARY KEY,
    table_id       TEXT    NOT NULL REFERENCES schema_tables(table_id),
    name           TEXT    NOT NULL,
    data_type      TEXT    NOT NULL,
    nullable       INTEGER NOT NULL,
    default_value  TEXT,
    position       INTEGER NOT NULL,
    is_primary_key INTEGER NOT NULL DEFAULT 0,
    data_type_category TEXT NOT NULL DEFAULT 'OTHER',
    is_definition  INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE IF NOT EXISTS schema_constraints (
    constraint_id  TEXT PRIMARY KEY,
    table_id       TEXT    NOT NULL REFERENCES schema_tables(table_id),
    name           TEXT    NOT NULL,
    constraint_type TEXT   NOT NULL CHECK (constraint_type IN ('PK', 'FK', 'UNIQUE', 'CHECK', 'EXCLUSION')),
    column_ids     TEXT    NOT NULL,
    ref_table_id   TEXT REFERENCES schema_tables(table_id),
    ref_column_ids TEXT,
    cascade_delete TEXT,
    cascade_update TEXT,
    is_deferrable  INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS idx_schema_constraints_table_type ON schema_constraints(table_id, constraint_type);
CREATE INDEX IF NOT EXISTS idx_schema_constraints_ref ON schema_constraints(ref_table_id, constraint_type);

CREATE TABLE IF NOT EXISTS schema_migrations (
    migration_id   TEXT PRIMARY KEY,
    file_path      TEXT    NOT NULL UNIQUE,
    version_string TEXT    NOT NULL,
    version_order  INTEGER NOT NULL,
    checksum       TEXT    NOT NULL,
    applied_at     INTEGER,
    reversible     INTEGER NOT NULL DEFAULT 1,
    lock_risk      TEXT    CHECK (lock_risk IN ('LOW', 'MEDIUM', 'HIGH')),
    operations     TEXT    NOT NULL,
    git_commit     TEXT    NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_schema_migrations_order ON schema_migrations(version_order);

-- ─── FTS5 VIRTUAL TABLES (external content) ──────────────────────────────────

CREATE VIRTUAL TABLE IF NOT EXISTS code_entities_fts USING fts5(
    name,
    qualified_name,
    signature,
    doc_comment,
    content='code_entities',
    content_rowid='rowid'
);

CREATE VIRTUAL TABLE IF NOT EXISTS project_memory_fts USING fts5(
    title,
    content,
    category,
    content='project_memory',
    content_rowid='rowid'
);

-- ─── FTS5 SYNC TRIGGERS: code_entities ───────────────────────────────────────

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

-- ─── FTS5 SYNC TRIGGERS: project_memory ──────────────────────────────────────

CREATE TRIGGER IF NOT EXISTS project_memory_ai AFTER INSERT ON project_memory BEGIN
    INSERT INTO project_memory_fts(rowid, title, content, category)
    VALUES (new.rowid, new.title, new.content, new.category);
END;

CREATE TRIGGER IF NOT EXISTS project_memory_ad AFTER DELETE ON project_memory BEGIN
    INSERT INTO project_memory_fts(project_memory_fts, rowid, title, content, category)
    VALUES ('delete', old.rowid, old.title, old.content, old.category);
END;

CREATE TRIGGER IF NOT EXISTS project_memory_au AFTER UPDATE ON project_memory BEGIN
    INSERT INTO project_memory_fts(project_memory_fts, rowid, title, content, category)
    VALUES ('delete', old.rowid, old.title, old.content, old.category);
    INSERT INTO project_memory_fts(rowid, title, content, category)
    VALUES (new.rowid, new.title, new.content, new.category);
END;
