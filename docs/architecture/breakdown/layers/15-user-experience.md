# Layer 15 — User Experience Systems

Image: [PNG](../images/layer-15-user-experience.png) · [SVG](../images/layer-15-user-experience.svg)

Purpose: make agent work clear, honest, low-effort, and visible in cost.

```mermaid
flowchart LR
  A["Agent work"] --> B["MSCCP: confidence + known gaps"]
  B --> C["ERCP: evidence required for done"]
  C --> D["DAEP + SSBD: no duplicate code, scope kept"]
  D --> E["ESPM + MACP: memory + low interaction load"]
  E --> F["GHTDE: split complex tasks"]
  F --> G["TAAS + CTUD: safe actions + cost dashboard"]
  G --> U["Developer review"]
```

## Parts

| Part | Bottleneck | Job |
| --- | --- | --- |
| MSCCP | B16 | Confidence calibration; state what is verified and what is not |
| ERCP | B17 | Done requires a CompletionEvidence package |
| DAEP + SSBD | B18, B19 | Block duplicate code; block out-of-scope "while I'm here" edits |
| ESPM + MACP | B20, B21 | Session memory; fewer questions; protect developer attention |
| GHTDE | B22 | Decompose tasks that exceed the complexity ceiling |
| TAAS + CTUD | B23, B24 | Permission preview; token and cost dashboard for the developer |

## Rules

- Report only what was verified, and name what was not checked.
- A confidence score must map to evidence, not mood.
- Cost and permission changes are always visible to the user.

## Details

`../../../solutions/03-user-experience/shared-integration.md`
