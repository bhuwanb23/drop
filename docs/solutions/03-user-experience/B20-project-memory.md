# B20 · Session Memory Loss — Solution

Severity: HIGH. Category: 3 User experience.

## Problem

- When a session ends, everything learned about the project is lost.
- Developer re-explains conventions, architecture, and bugs every time.
- Each new session re-spends tokens to rediscover the same facts.

## Solution: Persistent Project Memory (PPM)

### Memory schema (per project, keyed by repo root hash)

- conventions: pattern, source (user | inferred), confidence, example entities, last confirmed
- architecture: entry points, module boundaries (from B01 clusters), key abstractions, build system, test framework, test command
- preferences: rule, source (explicit | corrected), strength (hard | soft)
- correction history: session, what went wrong, correct approach, entities, time
- decision log: decision, rationale, rejected alternatives, session, time

### Three sources

1. Explicit user statements: "always use arrow functions", "auth module talks to Redis".
2. Corrections (highest signal): record the wrong action and the right approach. Infer a soft preference if confidence > 0.8; promote after a second sighting.
3. Codebase inference on first index: repeated patterns in structure (response shape, test style, import paths).

### Session start injection

- Always load: conventions with confidence > 0.7, preferences, short architecture summary.
- Load if relevant to task: corrections and decisions touching task entities, decisions from the last 30 days.
- Target block: 500–1000 tokens.

Block shows: architecture + commands, conventions, preferences from user, past corrections, decisions.

### Storage

One SQLite database, same one as the B01 graph.

```sql
CREATE TABLE project_memory (
  id TEXT PRIMARY KEY, project_id TEXT NOT NULL,
  category TEXT NOT NULL,     -- convention|preference|correction|decision|architecture
  content TEXT NOT NULL, source TEXT NOT NULL,  -- explicit|corrected|inferred
  confidence REAL DEFAULT 1.0, entities TEXT,
  created_at TEXT NOT NULL, last_confirmed TEXT, session_id TEXT
);
CREATE INDEX idx_memory_project ON project_memory(project_id);
CREATE INDEX idx_memory_category ON project_memory(project_id, category);
```

CodeMEM is the reference: Code Context Memory for repo context, Code Session Memory for history, AST-based selector and conflict detector. It adds +12.2% current-turn and +11.5% session instruction following and cuts 2–3 rounds. We extend our graph + SQLite instead of adding a new system.

## Integration

- Same SQLite as B01 graph; re-check examples still exist.
- Style preferences enforced by B19 scope engine.
- Corrections feed B09 Expanded attribution.

## Impact

Saves 500–2000 tokens per session. Stops repeat mistakes. 2–3 fewer rounds. Builds trust.
