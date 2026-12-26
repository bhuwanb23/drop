# Category 9: Multi-Agent Coordination Failures

The parallelism gap.

## B46 · Coordination Failures Dominate Multi-Agent Setups — CRITICAL (for multi-agent)

- ICLR 2026: 36.9% of all multi-agent failures come from coordination, not from agent quality.
- Without architecture: 17x error amplification, 27% merge conflicts, 36.9% coordination failures.
- Fix: design coordination as its own layer. Do not assume more agents means better work.

## B47 · Multi-Agent Saturation Threshold — HIGH

- If one agent already reaches 80% on a task, adding agents adds noise, not value.
- Saturation threshold at 45%: coordination gains are highest when one agent plateaus below that level.
- Most development work (maybe 95%) needs no multi-agent orchestration.
- Fix: default to one agent. Spawn more only when: the task is parallel, one agent clearly fails, and subtasks are truly independent.

## B48 · Verification Is Now the Bottleneck — CRITICAL

- Agents write code faster than humans can review it. Automation must filter regressions before a human sees a diff.
- 2026 study of 4,882 agent PRs: agents changed tests in only 49.6% of relevant PRs.
- 96% did not fully trust AI code as functionally correct. 38% said reviewing AI code took more effort than human code.
- Fix: verify every change. Run existing tests. If none cover the change, write targeted tests. No code without correctness evidence.

## B49 · Debugging Multi-Agent Failures Is Like Distributed Systems — HIGH

- Failures are often handoffs: A's output is valid, B consumes it wrong, C never gets the data.
- Multi-agent is costly (many model calls), slow (coordination), and hard to debug.
- Fix: trace and log every handoff between agents.
