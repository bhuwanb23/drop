# Flow 1 — Edit Write Path (write_file)

One diagram for everything that touches a file write, in order.

```mermaid
flowchart TB
  A["Model asks to write or edit a file"] --> B["SIM pre-flight: syntax, lint, type, frozen entity"]
  B --> C["TRL: resolve, schema, semantic, dedupe, permission"]
  C --> D["SEL: command tier + DDCIP trust + ISGC inline SAST (Stage 2.5)"]
  D --> E["Business checks: dependency map, API evidence, migration safety if schema"]
  E --> F["EIL Stage 0: derived file? redirect to source"]
  F --> G["EIL Stage 1: freshness hash vs last read"]
  G --> H["EIL Stage 2: fuzzy match cascade + parse"]
  H --> I["EIL Stage 3: format changed lines"]
  I --> J["EIL Stage 4: placeholder scan (added lines)"]
  J --> K{"BLOCKER?"}
  K -->|yes| STOP["Block write, return reason to model"]
  K -->|no| L["Write to disk"]
  L --> M["EIL Stage 5: read cache, graph reindex, action trace"]
  M --> N["Run checks: syntax, lint, targeted tests, typecheck"]
  N --> O["VIS: classification, TETIS, EOSB"]
  O --> P["DPEL sensors if UI, concurrency, or package change"]
  P --> Q{"All gates pass?"}
  Q -->|no| STOP
  Q -->|yes| R["Next turn or VERIFY"]
```

## What can stop a write

| Gate | Stop reason |
| --- | --- |
| SIM pre-flight | Syntax, lint, or type error found before write |
| TRL | Unknown tool, bad schema, missing file, duplicate call |
| SEL | Dangerous command tier; injection risk; SAST pattern in new code |
| EIL Stage 0 | File is generated or a lockfile; edit the source instead |
| EIL Stage 1 | File changed since last read; re-read first |
| EIL Stage 2 | Edit anchor does not match even after fuzzy steps |
| EIL Stage 4 | Placeholder, stub, fake secret, or empty catch on added lines |

## Related solution files

- Intent Alignment: `../../../solutions/05-developer-agent-misalignment/shared-intent-alignment.md`
- Tool Reliability: `../../../solutions/06-tool-use-failures/shared-tool-reliability.md`
- Safety: `../../../solutions/07-safety-and-operations/shared-safety-layer.md`
- Edit Integrity: `../../../solutions/12-edit-mechanics-quality/shared-edit-integrity.md`
- Domain Perception: `../../../solutions/15-domain-specific-blind-spots/shared-domain-perception.md`
