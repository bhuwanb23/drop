# Research Principles

Five rules for this project.

1. No assumptions without evidence. Every claimed bottleneck needs source-code evidence, profiling data, or a reproducible experiment.
2. Reuse before rebuilding. If JCode gives a strong runtime, keep it and build different intelligence layers around it.
3. Optimize successful outcomes. A 70% token reduction is worthless if task success drops.
4. Measure the whole system. Include model inference, tool execution, context retrieval, verification, retries, and coordination.
5. Do not add complexity without demonstrated benefit. Every new subsystem must justify its overhead.

## Notes

- We have not established that JCode is the fastest coding agent. Treat that as a claim to benchmark.
- The goal is not to collect impressive features. The goal is to find where coding agents waste tokens, time, computation, or engineering effort, then decide what to solve.
