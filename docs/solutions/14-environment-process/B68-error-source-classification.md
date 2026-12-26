# B68 · Environment vs Application Error Confusion — Solution

Severity: HIGH. Category: 14 Environment and process. Form: design only, no code.

## Problem

- A failure has a physical location in the stack. It is not always in the application code.
- Four layers: C code (agent can fix), E environment (runtime, env vars, permissions, OS), D dependency (versions, native builds), N network (external services, DNS, rate limits).
- The agent defaults to editing code. On a layer E or N failure this adds workarounds. The workarounds fail in a correct environment too.
- The agent needs a forced layer check before any edit is authorized.

## Solution: Error Source Classification Engine (ESCE)

### Principle: no edit without a layer classification

- The ESCE is a mandatory gate before any edit. Each observed failure gets one classification record first.
- The steps are deterministic. No model judgment is used to pick the layer. The model gets the layer as a fact and must respect it.

### Classification steps

1. **Exit code and signal**: missing executable, permission denied, or out-of-memory kill -> layer E. Timeout or an application exit code with a stack trace -> step 2.
2. **Innermost stack frame**: system path -> start at E. `site-packages/`, `node_modules/`, or package cache only -> D. External host or socket -> N. Project source tree -> C. The innermost frame is the cause; frames above it are consequences.
3. **Message patterns**, in priority order E > D > N > C. A layer E signal anywhere in the output overrides a layer C signal in the same output.
   - E: command not found, missing env var, runtime version too old, permission denied, disk or memory full, PATH failure.
   - D: missing or conflicting package from the manifest, resolver failure, pkg-config or linker failure, stack trace only in dependencies.
   - N: refused or timed-out connection, DNS failure, HTTP 502/503/504, rate limit or auth failure on an external API.
   - C: stack trace in application source, test assertion failure, type error in application code, application-level exception.
4. **Read-only probes** (only when confidence is low): env var presence, `which`, runtime version, file permissions, package version, service reachability, DNS lookup, or one verbose test run. Limit: 2 turns. If still unclear, default to layer E. Do not edit code when the cause is unknown. Report the ambiguity to the developer with the evidence.
5. **Record** in the action trace (B38): layer, confidence, root signal, evidence chain, edit allowed (C only), and the recommended action.

### Response by layer

- **C**: edit authorized. Go to PLAN with the error context.
- **E**: no edit. Report the exact condition and the resolution step. Name the missing env var or show the required and detected runtime version. Never work around it in code.
- **D**: conditional. If a manifest change can fix it, edit the manifest only and run the resolver. If no version satisfies the constraints, raise a B70 Impossibility Declaration.
- **N**: no edit. Report the connectivity condition and check whether the environment is expected to have external access (CI often blocks it). No code change fixes a network outage.

### Integration

- Extends SIM Layer 2 (attribution check) in the Session Intelligence Monitor. The SIM's LAYER_4 (execution) splits into C/D/E/N. Only C authorizes editing.

## Impact (source estimates)

Code edits stop for layer E, D, and N failures. Correct code stays correct when the environment is broken. Estimates come from the source, not from measurements.
