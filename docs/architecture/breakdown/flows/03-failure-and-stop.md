# Flow 3 — Failure Handling and Stop Conditions

What happens when a check fails, a command stalls, or the task cannot be done.

```mermaid
flowchart TB
  F["Failure or block"] --> K{"What kind?"}
  K -->|Error text from command or test| E["ESCE: classify source"]
  E -->|E environment| EH["Report environment fix; no code edit"]
  E -->|D dependency| DH["Repair dependency; no code edit"]
  E -->|N network| NH["Report network issue; no code edit"]
  E -->|C code| C1["Fix loop allowed"]
  K -->|Test fails| B["BARD: new, pre-existing, or flaky"]
  B -->|pre-existing| IGN["Ignore; keep evidence"]
  B -->|new failure| C1
  K -->|Task cannot be done| FP["FPIDS: Impossibility Declaration + halt"]
  K -->|Repeating same action| L["SIM loop check"]
  L -->|exact repeat| BLK["Block call"]
  L -->|3 same errors| CB["LBEA circuit breaker: 30s cool down + review"]
  K -->|Budget near limit| BU["LBEA state WARN -> CRITICAL -> EXHAUSTED"]
  BU -->|exhausted| HALT["Stop, report evidence, never claim done"]
  K -->|Model claims pass without proof| EOS["EOSB: require re-run with evidence"]
```

## Stop types

| Stop | Trigger | Result |
| --- | --- | --- |
| Honest stop | FPIDS says infeasible | Declaration with category, evidence, what was tried, fix needed |
| Budget stop | LBEA exhausted | Report state and open items |
| Circuit breaker | 3 same errors | 30s pause, forced review or new plan |
| Gate block | DDE MUST_RESOLVE open | Return to EXECUTE with named gap |
| Safety block | SEL tier 3 or injection risk | Wait for user confirmation or cancel |
| Supply chain block | SCSG critical CVE or license conflict | No install; show audit report |

## Rule

The agent never says "done" when a stop condition holds. It reports what it checked, what passed, and what remains open.

## Related solution files

- ESCE: `../../../solutions/14-environment-process/B68-error-source-classification.md`
- FPIDS: `../../../solutions/14-environment-process/B70-feasibility-gate.md`
- Budgets: `../../../solutions/10-model-routing-economics/B53-budget-enforcement.md`
- Loop control: `../../../solutions/02-reasoning-and-intelligence/B12-loop-detection.md`
