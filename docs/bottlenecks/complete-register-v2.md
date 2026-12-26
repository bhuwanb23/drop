# Bottleneck Register v2 (Tiered)

From the complete bottleneck map. IDs use the v2 scheme (B01–B27). See `id-mapping.md` for the conflict with v1.

## Tier 1: Critical — must solve (proven 2x–10x waste)

| ID | Bottleneck | Key evidence |
| --- | --- | --- |
| B01 | File over-reading | 76% of tokens go to reads |
| B02 | Repeated re-reading | 3–10x token multiplication |
| B04 | Termination lag | 35–60% of run wasted after solution |
| B06 | Harness token tax | 38–41% cost cut from harness alone |
| B09 | Coherence collapse | Top failure mode: 60–70% of failures |
| B16 | "Almost right" solutions | 66% of developers cite as top pain |
| B17 | Confident hallucination | Claims done without evidence |
| B22 | Complexity ceiling | Chat model does not scale |
| B25 | Harness as hidden variable | Bigger cost lever than model choice |

## Tier 2: High — proven problems, large impact

| ID | Bottleneck | Key evidence |
| --- | --- | --- |
| B03 | Grep-and-read explosion | ~50x cheaper option exists |
| B05 | Prompt-induced waste | 2.4–7.4x inflation from bad prompts |
| B07 | Context accumulation | Cost and latency climb each turn |
| B10 | Strategic misalignment | Wrong approach, right understanding |
| B11 | Failure to locate code | Never finds the right file |
| B12 | Infinite loops | Repeated actions with no progress |
| B13 | Cascading edit failures | 51.7% of runs have broken edits |
| B15 | Incomplete multi-file work | 11–15% miss needed files |
| B18 | Additive-only coding | Never deletes, always adds |
| B19 | Collateral damage | Small changes break unrelated code |
| B20 | Session memory loss | Re-explain everything each session |
| B21 | Developer exhaustion | Babysitting costs more than coding |
| B23 | Security / dangerous actions | `rm -rf` with real credentials |
| B24 | Token cost growth | Fastest-growing complaint |

## Tier 3: Medium — real but smaller or harder

| ID | Bottleneck | Key evidence |
| --- | --- | --- |
| B08 | Language-dependent inflation | Low-resource languages cost more |
| B14 | Excessive verification | Over-testing after a good fix |
| B26 | Multi-agent coordination | Detail lost in summaries |
| B27 | Early stopping pitfalls | Restart often makes it worse |
