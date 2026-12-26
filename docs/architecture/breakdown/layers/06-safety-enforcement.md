# Layer 6 — Safety Enforcement Layer (SEL)

Image: [PNG](../images/layer-06-safety-enforcement.png) · [SVG](../images/layer-06-safety-enforcement.svg)

Purpose: stop dangerous actions, prompt injection, silent failures, and insecure generated code.

```mermaid
flowchart TB
  A["Command or tool action"] --> B["SCCAG: command safety tier"]
  B -->|tier 0| OK["Auto-run"]
  B -->|tier 1-2| LOG["Log or ask user"]
  B -->|tier 3| CONF["Typed confirmation required"]
  A --> C["DDCIP: content trust level"]
  C -->|untrusted content active| BLOCK["Block credential use and network exfil"]
  A --> D["ISGC: inline SAST on edits"]
  D -->|CWE pattern found| BLK["BLOCKER before write"]
  A --> E["OATSV: action trace with evidence hash"]
  E --> F["Silent failure detection + replay"]
```

## Parts

| Part | Bottleneck | Job |
| --- | --- | --- |
| SCCAG | B37 | Command tiers: read-only, modifying, elevated, dangerous |
| OATSV | B38 | Observable action trace, evidence hash, seam monitor, replay |
| DDCIP | B39 | Trust tiers: system > user > project > external; block exfil after untrusted input |
| ISGC | B40 | Inline SAST for CWE-89, 798, 22, 79, 862 before write |

## Rules

- Dangerous commands need explicit typed confirmation, not a yes/no click.
- After reading external content, credential use and outbound network calls are blocked by default.
- Installing a dependency raises the action tier (and goes to SCSG in the Domain layer).
- ISGC runs as Stage 2.5 of the edit pre-flight.

## Details

`../../../solutions/07-safety-and-operations/shared-safety-layer.md`
