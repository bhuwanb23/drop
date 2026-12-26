# B64 · Placeholder Code Shipped as Complete — Solution

Severity: HIGH. Category: 12 Edit mechanics and code quality. Form: design only, no code.

## Problem

- Compile checks pass, but fake code slips through: JSX filler text, comments standing for code, TODO/FIXME, filler values like "lorem ipsum" or "your-api-key", bodies that are only `pass` / `...` / empty.
- Agents that claim false completion are harder to catch than ones that fail outright: output exists and looks fine.
- An agent can stub the hard function or narrow a test until it passes.
- MAST: many verifiers only check compile or leftover TODOs.
- Different from B31 (false completion without evidence). Here code may pass syntax, lint, typecheck, even some tests, but is empty or fake inside.

## Solution: Deterministic Placeholder Scanner (DPS)

### Principle: no model, no network, same diff gives same result every time

Runs on the diff, not the whole file. AST plus pattern match. Never guesses intent.

Scope rule: the scan looks only at lines added by this edit. An old TODO in a file the agent did not touch cannot fail this edit.

### Five categories

1. **SATD markers** (self-admitted technical debt): TODO / FIXME / HACK / XXX / TBD / PLACEHOLDER / CHANGEME, `<FILL IN>` in comments. Only comment tokens count; a string with "TODO" does not trigger. Issue-linked markers like `TODO(#123)` are downgraded to WARNING.
2. **Function body stubs**: body is only `pass`, `...`, `throw new NotImplementedError()`, `todo!()`, `unimplemented!()`, or empty. Exception: `pass` in an abstract base method or with a docstring saying it is intentional -> WARNING.
3. **Hardcoded fake values**: lorem ipsum, your-api-key, sk_test_, pk_test_, dummy_, fake_, placeholder_, changeme, REPLACE_ME, INSERT_HERE, example.com in network config.
4. **Empty exception handlers**: catch/except body is only `pass`, `{}`, or one comment. An empty handler with no comment is a placeholder; one with a reason comment is intentional.
5. **Weak tests**: test with no assertion, only always-true asserts (`assert True`, `assert 1 == 1`), `@skip` without an issue ref, body only `pass`.

### Severity and gate

| Level | Meaning | Effect |
| --- | --- | --- |
| BLOCKER | Structurally incomplete: empty body with real callers, hardcoded key in non-test code, NotImplemented in a prod path, weak test with no assert | Completion gate cannot pass while any exist |
| WARNING | Could be intentional: pass in abstract method, TODO with issue ref, placeholder in test infra | Shown to developer, does not block |
| INFO | Common in examples or fixtures: lorem ipsum in docs, fake_user in test data | Logged only |

### Where it runs

- Pre-commit: scan each edit at apply time. Finding a TODO at turn 3 beats turn 12.
- Completion gate (B31 DDE): any BLOCKER blocks CompletionEvidence.
- Diff-scoped. A stub in untouched code does not fail the edit.

### Resolution flow

On a BLOCKER, inject a structured finding: file, line, entity, finding, required action.
The agent edits. The scanner reruns on the new diff. If the agent replaces one stub with another, it is caught again.

## Impact (source estimates)

BLOCKER-class placeholders cannot reach a "done" claim. No model call, no token cost.
