# Layer 2 — Session Intelligence Monitor (SIM)

Image: [PNG](../images/layer-02-session-monitor.png) · [SVG](../images/layer-02-session-monitor.svg)

Purpose: run fast checks on every turn, before the model acts, so the agent does not drift, loop, or stop too late.

```mermaid
flowchart LR
  T["Turn start"] --> S1["1 Checkpoint"]
  S1 --> S2["2 Attribution"]
  S2 --> S3["3 Plan anchor"]
  S3 --> S4["4 Loop check"]
  S4 --> S5["5 Pre-flight"]
  S5 --> S6["6 Completion"]
  S6 --> S7["7 Coverage + location"]
  S7 --> M["Model call"]
```

## The seven checks

| # | Check | Bottleneck | Action |
| --- | --- | --- | --- |
| 1 | Checkpoint: is a correct solution frozen? | B09 | Inject a freeze notice; stop exploring |
| 2 | Attribution: what kind of failure was last? | B09 expanded | Retry the model only for capability failures |
| 3 | Plan anchor: still on the ValidatedEditPlan? | B10 | Re-inject the plan anchor on drift |
| 4 | Loop check: exact, semantic, or oscillation repeat? | B12 | Allow edit-test cycles; block exact repeats |
| 5 | Pre-flight: would the edit pass syntax, lint, type? | B13 | Block the write before disk |
| 6 | Completion: are we done and confident? | B04, B14 | Graduated verification; hard stop on proof |
| 7 | Coverage + location: any MUST EDIT left? wrong location? | B11, B15 | Block done claims; force graph lookup |

## Inputs and outputs

- In: turn history, plan, action trace, budget state, graph state.
- Out: allow / block / inject signals. Inline, under 100ms, no model call (source estimate).

## Rules

- Runs every turn before the model call.
- Uses deterministic checks where possible. Signals are small text injections, not new prompts.
- Escalates repeated violations (for example, repeated ignore of a user rule) to a stronger constraint state.

## Used by

Phased Harness per-turn pipeline.

## Details

`../../../solutions/02-reasoning-and-intelligence/shared-control-plane.md`
