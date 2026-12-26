# First Investigation: JCode

One question comes before all enhancements:

Is JCode the best runtime to build on?

## Questions to answer

- Which exact JCode repository and version are we studying?
- What evidence supports its speed claims?
- Where does its speed advantage come from?
- How does it build prompts and manage context?
- What happens during long coding tasks?
- How does it navigate large repositories?
- Does it support custom tools, models, and memory layers?
- What parts are hard to change?
- What is its license?
- Is extending it better than using OpenCode or building a light runtime?

Do not pick JCode only because it is fast on one narrow benchmark. A somewhat slower runtime that is much easier to extend can be the better base.

## Working order

Start with R1.1: JCode architecture and performance. Then compare its real limits with OpenCode and other leading agents. Expand the bottleneck register as evidence arrives.
