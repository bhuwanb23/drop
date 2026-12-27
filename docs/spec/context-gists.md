# Context Gists (A5)

Source: response 21, Part 3, A5.

During compaction, the harness builds five gist blocks. No model call is used. Each gist is a typed Rust struct with a fixed Markdown layout. Combined size is about 400–600 tokens (source estimate). This replaces thousands of tokens of raw history.

## 1. TaskGist

```rust
TaskGist {
  task_id:         Uuid,
  original_task:   String,          // cut to 200 chars
  complexity:      Complexity,
  current_phase:   Phase,
  plan_summary:    String,          // one line per TDG node
  completed_nodes: Vec<NodeId>,
  blocked_nodes:   Vec<(NodeId, String)>, // (id, blocking reason)
}
```

Layout:

```text
## TASK (compact)
{complexity} task | Phase: {phase} | {completed}/{total} nodes done
Plan: {plan_summary_lines}
Blocked: {blocked_summary}
```

Example plan line: `[ ] fix auth::validate — B01-B03 addressed`.

## 2. EntityGist

```rust
EntityGist {
  entities_in_scope: Vec<(String, String)>, // (name, brief_signature)
  entities_edited:   Vec<(String, String)>, // (name, one-line change)
  entities_pending:  Vec<String>,
}
```

```text
## ENTITIES (compact)
Scope: {count} | Edited: {edited_list} | Pending: {pending_list}
```

## 3. EvidenceGist

```rust
EvidenceGist {
  vfep_layer_results: HashMap<u8, LayerResult>, // L1-L5: Pass/Fail/Skipped
  passing_tests:      u32,
  failing_tests:      Vec<(String, FailureClass)>, // NEW_FAILURE only
  ignored_tests:      Vec<(String, IgnoreReason)>, // PRE_EXISTING, KNOWN_FLAKY
  tig_findings:       Vec<TIGFinding>,
  eosb_events:        u8, // count of user pressure overrides this session
}
```

```text
## EVIDENCE (compact)
VFEP: L1={} L2={} L3={} L4={} L5={}
Tests: {passing} passing, {failing} NEW_FAILURE (must fix), {ignored} ignored
TIG: {findings or "clean"}
Overrides: {eosb_count} user pressure events recorded
```

## 4. ScopeGist

```rust
ScopeGist {
  authorized_entities:    Vec<String>,
  protected_files:        Vec<String>, // CI, grader, derived files
  constraint_summary:     Vec<String>, // one line per active constraint
  git_branch:             String,
  protected_hunks_count:  u32,
}
```

```text
## SCOPE (compact)
Auth entities: {list} | Protected files: {count}
Constraints: {constraint_lines}
Branch: {branch} | User hunks protected: {count}
```

## 5. ContinuityGist

```rust
ContinuityGist {
  session_id:        Uuid,
  turn_number:       u32,
  tokens_used:       u32,
  tokens_budget:     u32,
  budget_state:      BudgetState, // NOMINAL|WARNING|CRITICAL|EXHAUSTED
  pevg_last_5_turns: Vec<f32>,
  last_action:       String, // last tool call + result summary, one line
  next_action_hint:  String, // from plan: "next: edit auth::validate"
}
```

```text
## CONTINUITY (compact)
Turn {n} | Tokens: {used}/{budget} ({state}) | PEVG trend: {sparkline}
Last: {last_action}
Next: {next_action_hint}
```

## Related files

- `../architecture/breakdown/layers/04-context-sovereignty.md` — CSL.
- `../solutions/08-context-window-engineering/` — compaction design.
