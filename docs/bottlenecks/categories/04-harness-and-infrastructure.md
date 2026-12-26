# Category 4: Harness and Infrastructure Bottlenecks

Engineering debt in the layer around the model.

## B25 · Harness Design as Hidden Variable — CRITICAL

- The harness affects token use, tool call overhead, and reasoning efficiency.
- Harness code changes faster than model retraining. A harness change can alter tools, context, or loop stop with the same model.
- The orchestration layer sets the token bill: how many tokens a task uses and the price per token.

## B26 · Multi-Agent Coordination Loss — MEDIUM-HIGH

- Orchestrator summarizes; worker loses detail.

## B27 · Early Stopping Is Harder Than It Looks — MEDIUM

- At the 75k cap, uninterrupted continuation has higher solve rates at lower mean token cost than both restart policies.
- Early stopping needs attempt-level discrimination and net compute savings vs. continuation. "Detect failure, restart" is worse than continuing.
