# AI and User Needs

What the agent needs and what the user needs. Mapped to bottlenecks.

## AI needs

| Need | Why | Bottleneck |
| --- | --- | --- |
| Fast, exact codebase view | Avoid reading files one by one | B02, B05, B14 |
| Clean context | Stop pollution and broken summaries | B01, B06 |
| Right-sized reasoning | Do not burn a strong model on small work | B04, B12 |
| Loop awareness | Detect stuck attempts and change plan | B07, B08 |
| Reusable steps as code | Deterministic work needs no model call | B12, B19 |
| Verified short-term memory | Reuse only proven lessons | B11, B18 |
| Measurement hooks | See where tokens and time go | B20 |

## User needs

| Need | Why | Bottleneck |
| --- | --- | --- |
| Correct result | Cheaper tokens are useless if work fails | D02 |
| Fast answers | Less waiting on sequential tools | B03, B13 |
| Low token and money cost | Predictable spend | B01, B15, B16 |
| Control and visibility | See cost, actions, and decisions | B20 |
| Good task input | Task description affects token spend | D11 |
| Easy adaptation | Add tools, models, prompts without core forks | D10 |

## Shared goal

Both sides want the same result: correct work, done fast, at low token cost, with clear evidence that it worked.
