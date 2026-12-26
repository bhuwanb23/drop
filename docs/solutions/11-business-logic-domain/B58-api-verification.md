# B58 · API Hallucination — Solution

Severity: HIGH. Category: 11 Business logic and domain. Form: design only, no code.

## Problem

Two kinds with different fixes:
- Library API hallucination: wrong signature for a third-party package; training data is stale. Fix: fresh docs and installed source.
- Own-codebase hallucination: invented function or import path in your repo. Fix: graph of real symbols.

Data: 19.7% of LLM-recommended packages did not exist. Open models 21.7% vs proprietary 5.2%. Over 205,000 unique fake package names seen (source estimates).
"Slopsquatting": attackers register fake package names that models invent. A confident answer is not proof that a symbol exists.
De-Hallucinator: 23.3–50.6% better edit distance, 23.9–61.0% better recall of correct API usage. For tests: 63.2% more failed-by-hallucination tests fixed, 15.5% more statement coverage (source estimates).

## Solution: Dual-Track API Verification (DTAVS)

Mandatory pre-commit check on every new API call the agent adds. Two tracks in parallel.

### Track A: own codebase (graph lookup)

- The graph (B01) holds every entity, signature, parameter type, return type.
- Query: does entity `{name}` with `{params}` exist at `{import path}`?
- No -> reject before the file is written. Show the closest match (fuzzy search, B11) as a fix hint.
- Type mismatch: `validate_token(user_id: i32)` vs real `validate_token(token: &str)` -> flag.
- Signatures refresh after any edit this session.

### Track B: external libraries

- At session start, index the manifest (Cargo.toml, package.json, pyproject.toml) with pinned versions. Any call to a package not in the list -> flag.
- Extract the public API from the installed source, not training data:
  - Rust: crate source / `lib.rs`
  - Node: `.d.ts` files
  - Python: stubs or installed source
- Store symbols in SQLite with package name and version. Check: name exists in this version? call signature matches? symbol deprecated?
- Cannot extract (compiled binary, undocumented): block with "Cannot verify `{symbol}` in `{package}` v{version}. Verify manually or give a doc reference."

### Slopsquatting guard

New dependency install (Tier 2 confirm, B23) is checked against a known-safe list. Names close to popular ones (`requests2` vs `requests`) get a warning.

### Pre-flight order (B13)

Stage 2.5 SAST (B40) -> Stage 2.7 API existence (both tracks) -> Stage 3 typecheck. Before typecheck on purpose: "this function does not exist" is clearer than a type error on a missing function.

## Impact (source estimates)

Hallucinated APIs blocked before the file is written, with a real alternative suggested.
