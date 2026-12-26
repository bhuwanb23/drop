# B09 Expanded · Harness vs Model Failure Attribution — Solution

Severity: CRITICAL. Category: 2 Reasoning and intelligence.

## Problem

- MAST taxonomy: 14 failure modes in 3 groups, from 200+ traces across 7 multi-agent frameworks.
  - Specification issues: 41.77%
  - Inter-agent misalignment: 36.94%
  - Task verification: 21.30%
- MAST focuses on design-time failures: vague prompts, bad roles, weak verification.
- ~41.8% of failures are harness or spec bugs, not model bugs. Retrying the model wastes tokens and never converges.

## Solution: Four-Layer Failure Attribution Engine (FLAE)

Classify the failure source before any retry.

| Layer | Sample signals | Action | Cost |
| --- | --- | --- | --- |
| 1 Specification | vague task, missing acceptance criteria, role conflict, tool schema mismatch | rewrite spec | cheap, no model call |
| 2 Capability | model gets spec but cannot follow it, repeated format errors, tool schema violation | route to stronger model | medium |
| 3 Context | contradicts earlier decision, references entity not in context, stale file | refresh context | cheap, retrieval |
| 4 Execution | timeout, environment error, network failure, sandbox denied | fix environment | cheap, infra |

Key rule: only Layer 2 gets a model retry. All other failures get a fix at their source layer.

## MAST modes mapped (from source)

| MAST mode | % | Layer |
| --- | --- | --- |
| Disobey task spec | 11.8% | 1: rewrite spec |
| Step repetition | 15.7% | 1: loop detector intercepts |
| Task derailment | 7.4% | 1: re-inject plan anchor |
| Fail to ask clarification | 6.8% | 1: ambiguity gate before task |
| Incorrect verification | 9.1% | 2: stronger model for verification |
| Premature termination | 6.2% | 3: confidence gate blocks |
