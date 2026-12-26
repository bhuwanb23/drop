# Layer 13 — Domain Perception Extension (DPEL)

Image: [PNG](../images/layer-13-domain-perception.png) · [SVG](../images/layer-13-domain-perception.svg)

Purpose: let the agent see what code reading and serial tests cannot show: rendered UI, timing races, and package risk.

```mermaid
flowchart TB
  T["Changed entities"] --> CL{"Classify"}
  CL -->|UI files| VVP["VVP: CSS check -> browser render -> diff -> accessibility"]
  CL -->|locks, threads, async| CSAS["CSAS: static patterns -> race detectors -> stress test"]
  CL -->|new package| SCSG["SCSG: name, CVE, provenance, license, maintenance"]
  VVP --> R["Evidence to verification chain"]
  CSAS --> R
  SCSG --> R
```

## Parts

| Part | Bottleneck | Job | Blocker examples |
| --- | --- | --- | --- |
| VVP | B73 | Visual Verification Pipeline: 4 layers, targeted render, Storybook, file-ref screenshots | Accessibility gap; unexpected regression warning |
| CSAS | B74 | Concurrency Safety Analysis: static subgraph, native race detectors, 30s stress test | Race, deadlock, unsynchronized shared state |
| SCSG | B75 | Supply Chain Security Gate: 5 gates | Critical CVE; AGPL in closed-source; typosquat block |

## Rules

- Each sensor starts only when its task class matches. No cost for other tasks.
- Screenshots stay as file references, not inline image tokens.
- SCSG runs before install scripts execute.
- VVP reports go to the verification evidence; CSAS and SCSG findings reach DDE.

## Details

`../../../solutions/15-domain-specific-blind-spots/shared-domain-perception.md`
