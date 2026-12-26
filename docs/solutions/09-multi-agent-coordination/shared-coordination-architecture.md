# Shared Multi-Agent Coordination Architecture for B46–B49

Design only, no code. Default is one agent. Multi-agent is an escalation with hard rules.

## Layer order (top to bottom)

1. **Activation gate (B47)**: single agent by default. Multi-agent only if all three hold:
   - TDG has 2+ independent parallel nodes
   - single agent showed real struggle (turn cap hit, PEVG confidence <0.45 sustained)
   - subtasks share zero entity edits
   Hard cap: 3 parallel workers.
2. **Decomposition (B46)**: build the TDG. Subtasks get typed input/output contracts and a verification spec. Shared entity -> serial edge. No shared entity -> may run parallel. Downstream waits for the commit hash receipt.
3. **Execution (B46)**: per worker, one physical git worktree, one context window, full harness + SIM + SEL + TRL + CMM. No shared mutable state. Communication is structured JSON plus git commits, never free chat. Done = commit -> handoff record.
4. **Integration (B46)**: sequential merge train. Semantic conflict check via graph, interface compatibility check, full integration tests. Pass -> merge and update graph. Fail -> attribution (B49).
5. **Verification (B48)**: four layers.
   - Pre-edit gates (B13, B40)
   - Coverage verifier: find uncovered changed entities; require tests when callers exist; check assertion quality with a one-mutation sanity test
   - Regression gate: full suite + semantic conflict check before PR
   - Risk-stratified review: auto-approve / lightweight / full, by deterministic evidence
6. **Tracing (B49)**: spans across agents and handoffs. Handoff record in SQLite with commit hash, contract, evidence, interface delta, "valid for". Attribution pipeline classifies producer, consumer, or contract failure. Coordination overhead capped at 15% of session tokens; over that, merge subtasks.

## Shared foundation (single SQLite)

Tables: handoff_records, trace_spans, semantic_conflicts, integration_tests, verification_evidence, coordination_metrics.

## Links to other categories

- Category 4: activation gate runs in pre-task setup of the Phased Harness. Each worker runs a full independent PHA. Integration is a VERIFY phase at the multi-agent level.
- Category 5: worker contracts extend Request-Bounded Action Authorization (B28). A contract is a scoped authorization.
- Category 7: research confirms policy compliance drops under agent decomposition (Constraint Drift). Each worker gets its own Pinned Buffer (B42) with constraints in its contract.
- Category 8: each worker has its own CMM instance. Shared SQLite holds coordination data only; context stays isolated.

## Key finding for the whole project

B48 is the main operational result. Making code generation faster does not raise output while human review stays the bottleneck. The four-layer stack clears the bottleneck with deterministic gates and risk routing, not more AI writing.

## Impact (source estimates)

| Bottleneck | Mechanism | Estimate |
| --- | --- | --- |
| B46 | TDG + worktrees + merge train | 36.9% coordination failures near zero; 27% conflicts near zero |
| B47 | Three conditions + 3-worker cap | ~95% of tasks stay single-agent |
| B48 | 4-layer stack + risk routing | test-change 49.6% -> >90%; zero-coverage 64.8% -> <10% |
| B49 | Spans + handoff records + 15% budget | handoff failures traced in <1 min; over-splitting caught |

Numbers are source estimates, not measured.
