# B46 · Coordination Failures Dominate Multi-Agent Setups — Solution

Severity: CRITICAL. Category: 9 Multi-agent coordination. Form: design and architecture only, no code.

## Problem

- ICLR 2026: 36.9% of multi-agent failures come from coordination, not agent quality.
- Without deliberate design: 17x error amplification, 27% merge conflicts, 36.9% coordination failure (source estimates).
- CooperBench names three causes:
  - Expectation failure: an agent does not use a partner's plan or change.
  - Commitment failure: an agent does not deliver what it promised; the partner assumes it did.
  - Communication failure: agents never share the information a joint decision needs.
- These are structural. The fix is not more prompting between agents. Coordination is infrastructure.
- Core rule: the shared repository is the coordination medium, not messages between agents. The handoff is shared state, not trust.

## Solution: Three-Layer Coordination Architecture

### Layer 1: Decomposition (fixes commitment failures)

- One step turns the task into a Task Dependency Graph (TDG) before any agent starts.
- Each subtask has a typed contract:
  - Input: entity signatures, interface specs, graph context.
  - Output: typed result structure, not prose.
  - Verification: criteria that prove it is done.
- Contracts are typed artifacts, not natural-language notes to other agents.
- Manager and workers talk with structured JSON and git commits, not free dialog.
- Downstream work waits for an explicit receipt: the git commit hash of the finished subtask.

### TDG rules

- Nodes: subtasks with input, output, and verification specs.
- Edges: dependency between subtasks (B needs A's output).
- Parallel edges: which subtasks can run together.
- Integration points: where outputs merge and re-verify.
- Key rule: two subtasks that touch any shared entity cannot run in parallel. The edge forces order. This removes conflicts by design instead of fixing them later.
- The TDG (same structure as B22) sets the order; worktrees make the order physical.

### Layer 2: Execution (fixes expectation failures)

- One git worktree per worker. One context window per worker. No shared mutable state while running.
- Physical isolation is mandatory. Instruction-level "stay in your folder" rules are not enough.
- A partner's uncommitted change does not exist in the worker's workspace, so it cannot be misused. It arrives only with a structured handoff.
- Each worker runs its own full harness and safety stack.
- Done signal: a commit. The commit is the handoff message. It holds the diff, metadata (subtask ID, evidence refs), and an immutable hash.
- Coordination is enforced by the graph and the merge train, not by chat.

### Layer 3: Integration (fixes communication failures)

Sequential merge train, never parallel merges:
1. Semantic conflict detection. Git finds text conflicts only; the graph finds callers of changed entities.
2. Interface compatibility check.
3. Integration tests.
4. Pass -> merge to main and update the graph. Fail -> failure attribution (B49).

## Impact (source estimates)

Coordination failures reduced by structure. Merge conflicts fall near zero because shared-entity subtasks are serialized. Error amplification blocked by the sequential merge train with semantic conflict checks.
