# Bottleneck Priority Revision

Reordered from the research synthesis.

## Tier 1: Highest impact, evidence-confirmed

| ID | Bottleneck | Why it matters |
| --- | --- | --- |
| B02 | Repeated repository reading | 76% of tokens go to read operations |
| B05 | Poor codebase understanding | Graph methods show ~10x reduction |
| B01 | Context pollution | Builds up across rounds and compounds cost |
| B07 | Unproductive loops | HERO uses turn-level entropy to detect them |
| B04 | Excessive reasoning | Most tasks do not need the strongest model |

## Tier 2: High impact, needs validation

| ID | Bottleneck | Needed research |
| --- | --- | --- |
| B12 | Unnecessary model calls | Profile how many tool calls are deterministic |
| B06 | Context compression errors | Test SWE-Pruner against plain truncation |
| B11 | Weak persistent memory | Test CodeMEM-style AST-guided memory |
| B20 | Missing observability | Build this first; measurement comes before optimization |

## Tier 3: Build after proving core value

B03, B08, B09, B10, B13, B14, B15, B16, B17, B18, B19.
