# End-to-End Walkthrough — One Task

Example task: "Fix the checkout total rounding bug." This walks through every layer in order. Design only, no code.

```mermaid
sequenceDiagram
  participant U as Developer
  participant IAL as Intent Alignment
  participant FP as FPIDS
  participant PHA as Phased Harness
  participant SIM as Session Monitor
  participant K as Knowledge
  participant DFL as Business Logic
  participant EIL as Edit Integrity
  participant V as Verification + VIS
  participant D as DDE Gate

  U->>IAL: Task + file edits + constraints
  IAL->>IAL: Scope (RBAA), rules (HCR), ambiguity (GIAD)
  IAL->>FP: Task, scope, constraints
  FP->>FP: Permission, dependency, cycle, resource checks
  alt Infeasible
    FP-->>U: Impossibility Declaration + halt
  else Feasible
    FP->>PHA: Proceed
    PHA->>SIM: ORIENT start
    SIM->>K: Search entities and tests
    K-->>PHA: TaskPlan
    PHA->>PHA: PLAN: constraints, deps, ValidatedEditPlan
    loop EXECUTE turns
      SIM->>SIM: 7 checks before the model acts
      PHA->>EIL: write_file
      EIL-->>PHA: Write checked + applied
      PHA->>V: Run targeted tests and checks
      V-->>PHA: Pass or classified failure
    end
    PHA->>V: VERIFY phase
    V->>D: CompletionEvidence
    alt Evidence complete
      D-->>U: Done + proof
    else Missing or failed
      D-->>PHA: Back to EXECUTE
    end
  end
```

## Step by step

1. **Input.** The developer sends the task, file edits, corrections, and session start.
2. **Intent Alignment.** RBAA limits the scope to primary and dependency entities. HCR loads rule priority (user > project > config). GIAD asks one focused question if the task is ambiguous. IAPAV pins the instruction. DDE defines what "done" means.
3. **Feasibility check (FPIDS).** Checks write permission, dependency dry-run, circular deps and resources. If a task cannot be done, the agent halts at once and writes an Impossibility Declaration. No more model calls.
4. **ORIENT.** Read-only. The agent uses the Knowledge Layer (graph, FTS5, semantic search) to find entities and tests. Output: a TaskPlan.
5. **PLAN.** Read-only. CFPP extracts constraints. DFPEP maps dependencies. MVEP sets the edit size budget. Output: a ValidatedEditPlan.
6. **EXECUTE loop.** Each turn:
   - SIM runs 7 checks: checkpoint, attribution, plan anchor, loop, pre-flight, completion, coverage/location.
   - The model calls tools through TRL (7 stages) and Safety (SEL).
   - Every write goes through EIL stages 0–5.
   - Tests run through the verification stack and VIS. BARD sorts failures into new and pre-existing. TETIS blocks weakened tests. EOSB blocks pressure-driven re-runs without evidence.
   - Context and cost layers trim, compact, and route by phase. Pinned rules are never removed.
   - If the task touches UI, concurrency, or packages, DPEL sensors run (VVP, CSAS, SCSG).
7. **VERIFY.** The 4-layer stack runs targeted checks, then the full suite at the end. ERCP requires a CompletionEvidence package.
8. **DDE gate.** Completion is allowed only when every MUST_RESOLVE item is closed. If not, the task goes back to EXECUTE.
9. **Commit (when asked).** GDES enforces atomic commit, message shape, branch safety, protected user hunks, and PR size warning.
10. **Post-task.** The audit trail (OATSV), memory (GAPMS), confidence report (MSCCP), and cost summary (CTUD) go back to the developer.

## If something goes wrong

| Problem | Handler | Result |
| --- | --- | --- |
| Task is impossible | FPIDS | Declaration + halt, budget saved |
| Same error 3 times | SIM loop check + LBEA | Circuit breaker, 30s cool down, review |
| Edit text does not match file | RFEE fuzzy cascade | Edit applied safely or re-read |
| Tests fail only on older bugs | BARD | Ignore pre-existing, fix new failure |
| Model claims pass without proof | ERCP + EOSB | Re-run required |
| Tool call is malformed or unsafe | TRL + SEL | Reject early with a clear message |
| A package install is risky | SCSG via PECL | Block, patch, or ask before install |
| Error comes from environment, not code | ESCE | No code edit, report environment fix |

Numbers are source estimates. See each layer file for details and links to solution files.
