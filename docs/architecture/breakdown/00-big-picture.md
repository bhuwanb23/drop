# Big Picture — 15 Layers, One Task

The agent is one Rust binary with one SQLite file (`.agent/agent.db`). Each layer has one job. The task moves through four phases, and the layers watch or act at fixed points.

## The 15 layers in five bands

```mermaid
flowchart TB
  subgraph ENTRY["Entry and control"]
    UX["User Experience (B16-B24)"]
    IAL["Intent Alignment (B28-B32)"]
    EPCA["Environment & Process Control (B68-B72)"]
  end

  subgraph REASON["Reasoning core"]
    SIM["Session Intelligence Monitor (B04, B09-B15)"]
    PHA["Phased Harness: ORIENT-PLAN-EXECUTE-VERIFY (B25)"]
    CGL["Cost Governance (B50-B53)"]
    CSL["Context Sovereignty (B41-B45)"]
  end

  subgraph KNOW["Knowledge"]
    KL["Knowledge Layer: graph + retrieval (B01-B03, B55)"]
  end

  subgraph ACTION["Action and protection"]
    TRL["Tool Reliability (B33-B36)"]
    SEL["Safety Enforcement (B37-B40)"]
    BLL["Business Logic (B54-B60)"]
    EIL["Edit Integrity (B61-B64)"]
    VIS["Verification Integrity (B65-B67)"]
    DPEL["Domain Perception: VVP CSAS SCSG (B73-B75)"]
  end

  subgraph SCALE["Scale and foundation"]
    MA["Multi-Agent Coordination (B46-B49)"]
    FND["Foundation: Rust binary + SQLite"]
  end

  ENTRY --> REASON --> ACTION
  KNOW -.-> REASON
  KNOW -.-> ACTION
  ACTION --> SCALE
  REASON -.-> SCALE
```

## Layer order from the full diagram (top to bottom)

1. Developer / task input.
2. Intent Alignment (IAL) — scope, constraints, ambiguity, completion meaning.
3. Feasibility Pre-Check (FPIDS, part of EPCA) — stop early if the task cannot be done.
4. Phased Harness (PHA) — ORIENT -> PLAN -> EXECUTE -> VERIFY.
5. Session Intelligence Monitor (SIM) — checks every turn.
6. Three side-by-side layers: Knowledge (left), Cost Governance (center), Context Sovereignty (right).
7. Tool Reliability (TRL) | Safety Enforcement (SEL) | Business Logic (DFL).
8. Edit Integrity (EIL) — wraps every write.
9. Verification Integrity (VIS) | 4-layer Verification Stack (VFEP) | Multi-Agent Coordination.
10. Environment & Process Control (EPCA).
11. Domain Perception Extension (DPEL).
12. User Experience (UX).
13. Foundation (SQLite + Rust crates).

## The task lifecycle

```mermaid
flowchart LR
  IN["Task input"] --> O["ORIENT"]
  O --> P["PLAN"]
  P --> E["EXECUTE"]
  E --> E
  E --> V["VERIFY"]
  V -->|pass| DONE["Done + evidence"]
  V -->|fail| E
  O -.->|infeasible| HALT["Impossibility Declaration"]
  P -.->|infeasible| HALT
```

## What each band does

| Band | Question it answers | Layers |
| --- | --- | --- |
| Entry and control | What is allowed? Can it be done? How does it end? | UX, Intent Alignment, Environment & Process |
| Reasoning core | What is the agent doing now? What does it remember? What does it cost? | SIM, Phased Harness, Context, Cost |
| Knowledge | What does the code look like? | Knowledge Layer |
| Action and protection | Is each action valid, safe, correct, and proven? | Tools, Safety, Business Logic, Edit, Verification, Domain Perception |
| Scale and foundation | Do we need more than one agent? Where does data live? | Multi-Agent, Foundation |

## The one rule that drives the design

Per decision D02 (source): optimize verified engineering outcomes, not token count alone. Every gate exists to stop a wrong or unproven result, not only to save tokens.

All numbers in layer files are source estimates. No measurements were made.
