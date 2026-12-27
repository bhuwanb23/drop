# Task Dependency Graph (A3)

Source: response 21, Part 3, A3.

The TDG is the typed output of the PLAN phase. It is stored as JSON in the SQLite `task_plans` table.

## Structs

```rust
TaskPlan {
  task_id:          Uuid,
  created_at:       DateTime<Utc>,
  raw_task:         String,          // original user request
  complexity:       Complexity,      // Simple | Moderate | Complex
  token_budget:     u32,             // 15K | 35K | 75K based on complexity

  nodes: Vec<TDGNode>,
  edges: Vec<TDGEdge>,

  // Derived at plan time
  parallel_groups:  Vec<Vec<NodeId>>,  // nodes that can run concurrently
  critical_path:    Vec<NodeId>,       // longest sequential chain
  estimated_turns:  u8,
}

TDGNode {
  id:               NodeId,          // u32, unique within task
  entity_name:      String,          // e.g. "auth::token::validate"
  file_path:        PathBuf,
  change_type:      ChangeType,      // Fix | Feature | Refactor | Test | Migration | Config
  change_description: String,        // what changes and why (from PLAN-C)
  covering_tests:   Vec<String>,     // test names covering this entity
  constraints:      Vec<Constraint>, // from PLAN-A extraction
  estimated_complexity: u8,          // 1-5
  community_id:     u32,             // Louvain community this entity belongs to
  is_database_entity: bool,          // triggers SAMI safety checks
}

TDGEdge {
  from_node:  NodeId,
  to_node:    NodeId,
  edge_type:  EdgeType,  // DependsOn | Updates | Tests | Migrates
  reason:     String,
}

Complexity { Simple, Moderate, Complex }
ChangeType { Fix, Feature, Refactor, Test, Migration, Config, Dependency }
EdgeType   { DependsOn, Updates, Tests, Migrates }
```

## Derived rules

- Parallel groups: nodes that have no incoming `DependsOn` edge from each other share a group.
- Multi-agent gate CMAA Gate 1 opens when `parallel_groups.len() >= 2`.
- Community crossing: if plan nodes span more than one Louvain community, EXECUTE routes to Tier-3. Cross-community edits are more complex.

## Related files

- `tools.md` — tools the PLAN phase can call.
- `../architecture/breakdown/layers/03-phased-harness.md` — PHA.
- `../solutions/09-multi-agent-coordination/` — multi-agent gates.
