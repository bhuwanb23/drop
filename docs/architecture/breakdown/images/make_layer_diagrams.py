"""Generate one SVG per architecture layer from small structured data."""
import html
import os

W = 1600
MARGIN = 50
CONTENT_W = W - 2 * MARGIN
GAP = 28
BOX_H = 148
ROW_TOP_OFFSET = 36
ROW_STEP = 212

FONT = "'Segoe UI', system-ui, -apple-system, sans-serif"


def esc(text):
    return html.escape(str(text), quote=True)


def layer_svg(layer):
    accent = layer["accent"]
    fill = layer["fill"]
    rows = layer["rows"]
    n_rows = len(rows)

    flow_y0 = 154
    rules_y = flow_y0 + n_rows * ROW_STEP + 8
    rules_h = 56 + len(layer["rules"]) * 27 + 22
    footer_y = rules_y + rules_h + 34
    H = footer_y + 34

    parts = []
    parts.append(
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {W} {H}" '
        f'width="{W}" height="{H}" font-family="{FONT}">'
    )
    parts.append(f'<rect width="{W}" height="{H}" fill="#0D1117"/>')

    # Header
    parts.append(
        f'<rect x="{MARGIN}" y="22" width="{CONTENT_W}" height="112" rx="12" '
        f'fill="#161B22" stroke="{accent}" stroke-width="1.5"/>'
    )
    parts.append(
        f'<text x="{MARGIN + 26}" y="62" fill="#E6EDF3" font-size="27" '
        f'font-weight="700">{esc(layer["title"])}</text>'
    )
    parts.append(
        f'<text x="{MARGIN + 26}" y="91" fill="#8B949E" font-size="15">'
        f'{esc(layer["subtitle"])}</text>'
    )
    parts.append(
        f'<text x="{MARGIN + 26}" y="117" fill="{accent}" font-size="13" '
        f'font-weight="600">Bottlenecks: {esc(layer["ids"])}</text>'
    )
    parts.append(
        f'<text x="{W - MARGIN - 26}" y="62" text-anchor="end" fill="#8B949E" '
        f'font-size="13">Layer {layer["num"]} of 15</text>'
    )

    # Arrow markers
    parts.append("<defs>")
    for name, color in (("arrow", accent), ("arrow-dim", "#30363D")):
        parts.append(
            f'<marker id="{name}" markerWidth="10" markerHeight="10" refX="8" '
            f'refY="5" orient="auto"><path d="M0,0 L0,10 L10,5 z" fill="{color}"/></marker>'
        )
    parts.append("</defs>")

    # Rows of boxes
    node_no = 0
    for r_idx, row in enumerate(rows):
        top = flow_y0 + r_idx * ROW_STEP
        if row.get("label"):
            parts.append(
                f'<text x="{MARGIN}" y="{top + 18}" fill="#8B949E" font-size="13" '
                f'font-weight="600" letter-spacing="0.5">{esc(row["label"])}</text>'
            )
        nodes = row["nodes"]
        n = len(nodes)
        box_w = (CONTENT_W - (n - 1) * GAP) / n
        box_top = top + ROW_TOP_OFFSET
        for i, node in enumerate(nodes):
            node_no += 1
            x = MARGIN + i * (box_w + GAP)
            parts.append(
                f'<rect x="{x:.1f}" y="{box_top}" width="{box_w:.1f}" height="{BOX_H}" '
                f'rx="8" fill="{fill}" stroke="{accent}" stroke-width="1.5"/>'
            )
            # number badge
            parts.append(
                f'<circle cx="{x + 22:.1f}" cy="{box_top + 25}" r="11" fill="{accent}" '
                f'fill-opacity="0.18" stroke="{accent}" stroke-width="1"/>'
            )
            parts.append(
                f'<text x="{x + 22:.1f}" y="{box_top + 29}" text-anchor="middle" '
                f'fill="{accent}" font-size="11" font-weight="700">{node_no}</text>'
            )
            title_x = x + 40
            parts.append(
                f'<text x="{title_x:.1f}" y="{box_top + 30}" fill="{accent}" '
                f'font-size="15" font-weight="700">{esc(node["t"])}</text>'
            )
            if node.get("id"):
                parts.append(
                    f'<text x="{x + box_w - 12:.1f}" y="{box_top + 30}" text-anchor="end" '
                    f'fill="#8B949E" font-size="11" font-weight="600">{esc(node["id"])}</text>'
                )
            for j, line in enumerate(node["lines"]):
                parts.append(
                    f'<text x="{x + 16:.1f}" y="{box_top + 57 + j * 21}" fill="#B8C4D0" '
                    f'font-size="12.5">{esc(line)}</text>'
                )
            if i < n - 1:
                ax1 = x + box_w + 3
                ax2 = x + box_w + GAP - 4
                parts.append(
                    f'<line x1="{ax1:.1f}" y1="{box_top + BOX_H / 2:.1f}" '
                    f'x2="{ax2:.1f}" y2="{box_top + BOX_H / 2:.1f}" stroke="{accent}" '
                    f'stroke-width="2" marker-end="url(#arrow)"/>'
                )

    # Key rules panel
    parts.append(
        f'<rect x="{MARGIN}" y="{rules_y}" width="{CONTENT_W}" height="{rules_h}" rx="10" '
        f'fill="#161B22" stroke="#30363D" stroke-width="1"/>'
    )
    parts.append(
        f'<text x="{MARGIN + 24}" y="{rules_y + 32}" fill="#E6EDF3" font-size="16" '
        f'font-weight="700">Key rules</text>'
    )
    for i, rule in enumerate(layer["rules"]):
        parts.append(
            f'<circle cx="{MARGIN + 32}" cy="{rules_y + 57 + i * 27}" r="3" fill="{accent}"/>'
        )
        parts.append(
            f'<text x="{MARGIN + 46}" y="{rules_y + 62 + i * 27}" fill="#B8C4D0" '
            f'font-size="13.5">{esc(rule)}</text>'
        )

    # Footer
    parts.append(
        f'<text x="{MARGIN}" y="{footer_y}" fill="#8B949E" font-size="12">'
        f'{esc(layer["footer"])}</text>'
    )
    parts.append(
        f'<text x="{W - MARGIN}" y="{footer_y}" text-anchor="end" fill="#8B949E" '
        f'font-size="12">Design only · numbers are source estimates</text>'
    )
    parts.append("</svg>")
    return "\n".join(parts), H


LAYERS = [
    {
        "num": 1, "slug": "01-knowledge", "title": "Layer 1 — Knowledge Layer",
        "subtitle": "Tell the agent what exists in the code without reading whole files or running broad searches.",
        "ids": "B01 B02 B03 B45 B55", "accent": "#79C0FF", "fill": "#0D1A2D",
        "footer": "Detailed design: docs/solutions/01-token-and-cost/shared-architecture.md",
        "rows": [
            {"label": "RETRIEVAL AND CONTEXT DELIVERY", "nodes": [
                {"t": "3-Tier Retrieval / RRF", "id": "B03", "lines": ["AST index: under 10ms", "SQLite FTS5 BM25 search", "Local ONNX semantic search", "Results fused with RRF"]},
                {"t": "GCD", "id": "B01", "lines": ["Signature first", "Then entity body", "Then full file on request", "Stops at the smallest useful level"]},
                {"t": "ReadCache + LSP", "id": "B02", "lines": ["Tree-sitter fast scan", "Language server only on demand", "Cache invalidated by file hash"]},
                {"t": "Louvain Communities", "id": "B03", "lines": ["Group code into clusters", "Skip grep-style hunting", "Query in under 1ms"]},
            ]},
            {"label": "DEPENDENCY AND MEMORY", "connect_next": False, "nodes": [
                {"t": "DFPEP", "id": "B55", "lines": ["Dependency map before any edit", "Direct, transitive, shared, build, test"]},
                {"t": "GAPMS", "id": "B45", "lines": ["Project memory in SQLite FTS5", "Git-commit anchored", "Frozen snapshot per session"]},
            ]},
        ],
        "rules": [
            "Return the smallest context that answers the question.",
            "Read cache is invalidated by file hash and graph reindex.",
            "GAPMS refreshes after a commit; it stays frozen during the session.",
        ],
    },
    {
        "num": 2, "slug": "02-session-monitor", "title": "Layer 2 — Session Intelligence Monitor (SIM)",
        "subtitle": "Run fast checks on every turn, before the model acts, so the agent does not drift, loop, or stop too late.",
        "ids": "B04 B09 B10 B11 B12 B13 B14 B15", "accent": "#79C0FF", "fill": "#0D2043",
        "footer": "Detailed design: docs/solutions/02-reasoning-and-intelligence/shared-control-plane.md",
        "rows": [
            {"label": "CHECKS 1–4: BEFORE THE MODEL CALL", "nodes": [
                {"t": "Checkpoint", "id": "B09", "lines": ["Is a correct solution frozen?", "Freeze it; stop exploring"]},
                {"t": "Attribution", "id": "B09+", "lines": ["Classify the last failure", "Retry model only for capability"]},
                {"t": "Plan anchor", "id": "B10", "lines": ["Still on ValidatedEditPlan?", "Re-inject the plan on drift"]},
                {"t": "Loop check", "id": "B12", "lines": ["Exact, semantic, oscillation", "Block exact repeats"]},
            ]},
            {"label": "CHECKS 5–7: BEFORE WRITE, DONE, AND NEXT STEP", "connect_next": False, "nodes": [
                {"t": "Pre-flight", "id": "B13", "lines": ["Syntax, lint, type check", "Block bad write before disk"]},
                {"t": "Completion", "id": "B04 B14", "lines": ["Graduated verification", "Hard stop when proof is complete"]},
                {"t": "Coverage + location", "id": "B11 B15", "lines": ["Any MUST EDIT item left?", "Navigation trap: force graph lookup"]},
            ]},
        ],
        "rules": [
            "Runs every turn, before the model call.",
            "Inline, under 100ms, no model call (source estimate).",
            "Repeated rule violations escalate to a stronger constraint state.",
        ],
    },
    {
        "num": 3, "slug": "03-phased-harness", "title": "Layer 3 — Phased Harness Architecture (PHA)",
        "subtitle": "Run the task in four bounded phases instead of one open-ended chat.",
        "ids": "B05–B08 B25 B26 B27", "accent": "#E3B341", "fill": "#2D2200",
        "footer": "Detailed design: docs/solutions/04-harness-and-infrastructure/shared-unified-harness.md",
        "rows": [
            {"label": "TASK LIFECYCLE — ONE PHASE AT A TIME", "nodes": [
                {"t": "ORIENT", "id": "B25", "lines": ["5 turns, 8K ctx, Tier-1", "Read-only tools", "Output: TaskPlan"]},
                {"t": "PLAN", "id": "B25", "lines": ["3 turns, 12K ctx, Tier-2", "Read-only tools", "Output: ValidatedEditPlan"]},
                {"t": "EXECUTE", "id": "B25", "lines": ["15 turns, 16K ctx, Tier-3", "Edit + test tools", "Checkpoint every 3 turns"]},
                {"t": "VERIFY", "id": "B25", "lines": ["2 turns, 4K ctx, Tier-1", "Read-only tools", "Output: CompletionEvidence"]},
            ]},
            {"label": "INSIDE EVERY TURN", "connect_next": False, "nodes": [
                {"t": "SIM checks", "id": "B09–B15", "lines": ["7 checks first", "Allow, block, or inject"]},
                {"t": "Model call", "id": "B25", "lines": ["Cached stable prefix", "Model tier set by phase"]},
                {"t": "Scoped tools", "id": "B25 B26", "lines": ["Only tools for this phase", "TRL + safety gates run"]},
                {"t": "Post-turn", "id": "B07 B27", "lines": ["Compact at 80%", "Update confidence + metrics"]},
            ]},
        ],
        "rules": [
            "No phase can pass its turn, context, or tool limits.",
            "The prefix stays stable inside a phase, so the prompt cache hits.",
            "Simple tasks may skip PLAN. Complex tasks may use multi-agent.",
        ],
    },
    {
        "num": 4, "slug": "04-context-sovereignty", "title": "Layer 4 — Context Sovereignty Layer (CSL)",
        "subtitle": "Keep the context window small, typed, and safe from loss during compaction.",
        "ids": "B30 B41 B42 B43 B44 B45", "accent": "#E3B341", "fill": "#2D2200",
        "footer": "Detailed design: docs/solutions/08-context-window-engineering/shared-context-sovereignty.md",
        "rows": [
            {"label": "CONTEXT MANAGEMENT", "nodes": [
                {"t": "Typed Slots", "id": "B41 B44", "lines": ["System 700 · Pinned 100", "TaskPlan 500 · Entities 4000", "History 3000 · Tools 2000", "Working 5800 tokens"]},
                {"t": "Compaction", "id": "B42", "lines": ["50% warn, 80% mandatory", "15 turns forced", "Deterministic gist, no model call"]},
                {"t": "PinnedBuffer", "id": "B30 B42", "lines": ["Rules, scope, and plan", "About 47 tokens", "Never compacted"]},
            ]},
            {"label": "DISK AND MEMORY", "connect_next": False, "nodes": [
                {"t": "Scratchpad", "id": "B43", "lines": ["Full traces on disk", "15-token reference in context", "Open details on demand"]},
                {"t": "GAPMS", "id": "B45", "lines": ["SQLite FTS5 project memory", "Frozen session snapshot", "Invalidated by git commit"]},
            ]},
        ],
        "rules": [
            "Never drop scope, rules, or the plan to save space.",
            "State drift above 0.7 forces compaction early.",
            "Compaction is deterministic: same input, same result.",
        ],
    },
    {
        "num": 5, "slug": "05-tool-reliability", "title": "Layer 5 — Tool Reliability Layer (TRL)",
        "subtitle": "Validate every tool call before it runs and check that the model uses the result.",
        "ids": "B33 B34 B35 B36", "accent": "#A371F7", "fill": "#1E0D3D",
        "footer": "Detailed design: docs/solutions/06-tool-use-failures/shared-tool-reliability.md",
        "rows": [
            {"label": "STAGES 0–3: RESOLVE, CHECK, AND SKIP NEEDLESS CALLS", "nodes": [
                {"t": "S0 Resolve", "id": "B33", "lines": ["Registry lookup", "Alias redirect", "Phase scope check"]},
                {"t": "S1 Schema", "id": "B34", "lines": ["Required params present", "Correct types", "Enum values valid"]},
                {"t": "S2 Semantic", "id": "B34", "lines": ["File exists", "Entity exists", "Command is safe"]},
                {"t": "S3 Suppress", "id": "B36", "lines": ["Data already in context?", "Cache hit available?", "Skip the call"]},
            ]},
            {"label": "STAGES 4–7: DEDUPE, PERMISSION, RUN, AND REPORT", "connect_next": False, "nodes": [
                {"t": "S4 Dedupe", "id": "B36", "lines": ["Same call already ran?", "Return cached result"]},
                {"t": "S5 Permission", "id": "B34", "lines": ["Phase scope", "Tier auth", "User approval when needed"]},
                {"t": "S6 Execute", "id": "B35", "lines": ["Run in sandbox", "Capture evidence hash"]},
                {"t": "S7 Result", "id": "B35", "lines": ["Inject result", "Track use of the result", "Detect skipped or made-up results"]},
            ]},
        ],
        "rules": [
            "A tool never runs before stages S0–S5 pass.",
            "Errors say what to fix, not only that it failed.",
            "Every run gets an evidence hash for the action trace.",
        ],
    },
    {
        "num": 6, "slug": "06-safety-enforcement", "title": "Layer 6 — Safety Enforcement Layer (SEL)",
        "subtitle": "Stop dangerous actions, prompt injection, silent failures, and insecure generated code.",
        "ids": "B37 B38 B39 B40", "accent": "#A371F7", "fill": "#1E0D3D",
        "footer": "Detailed design: docs/solutions/07-safety-and-operations/shared-safety-layer.md",
        "rows": [
            {"label": "FOUR SAFETY GUARDS", "nodes": [
                {"t": "SCCAG", "id": "B37", "lines": ["Tier 0: read-only, auto-run", "Tier 1: log it", "Tier 2: confirm", "Tier 3: typed confirmation"]},
                {"t": "OATSV", "id": "B38", "lines": ["Action trace + evidence hash", "Component seam monitor", "Session replay"]},
                {"t": "DDCIP", "id": "B39", "lines": ["Trust: system > user", "> project > external", "Block credential and network use", "after untrusted content"]},
                {"t": "ISGC", "id": "B40", "lines": ["Inline SAST before write", "CWE-89, 798, 22, 79, 862", "Runs as Stage 2.5 of pre-flight"]},
            ]},
        ],
        "rules": [
            "Dangerous commands need typed confirmation, not a yes/no click.",
            "After untrusted input: no credential use, no outbound network.",
            "Installing a package raises the action tier and goes to SCSG.",
        ],
    },
    {
        "num": 7, "slug": "07-intent-alignment", "title": "Layer 7 — Intent Alignment Layer (IAL)",
        "subtitle": "Keep the agent inside the user's request and agree on what “done” means.",
        "ids": "B28 B29 B30 B31 B32", "accent": "#79C0FF", "fill": "#0D2043",
        "footer": "Detailed design: docs/solutions/05-developer-agent-misalignment/shared-intent-alignment.md",
        "rows": [
            {"label": "FROM TASK TO SCOPED WORK", "nodes": [
                {"t": "RBAA", "id": "B28", "lines": ["Request boundary", "Scope: primary + dependency", "Block self-chosen extra work"]},
                {"t": "HCR + Registry", "id": "B29", "lines": ["Priority: user > project > config", "Auto-escalate on violations"]},
                {"t": "GIAD", "id": "B32", "lines": ["Graph-informed ambiguity check", "One focused question with choices"]},
            ]},
            {"label": "PINNED RULES AND COMPLETION MEANING", "connect_next": False, "nodes": [
                {"t": "IAPAV", "id": "B30", "lines": ["Pin the instruction", "Survives compaction"]},
                {"t": "DDE", "id": "B31", "lines": ["Definition of done", "Needs CompletionEvidence", "No proof, no completion"]},
            ]},
        ],
        "rules": [
            "A model default never overrides an explicit user rule.",
            "A question is singular, specific, and gives choices.",
            "“Done” is a checked state, not a sentence from the model.",
        ],
    },
    {
        "num": 8, "slug": "08-cost-governance", "title": "Layer 8 — Cost Governance Layer (CGL)",
        "subtitle": "Pick the cheapest model that can do the current phase, and stop runaway spend.",
        "ids": "B50 B51 B52 B53", "accent": "#E3B341", "fill": "#2D2200",
        "footer": "Detailed design: docs/solutions/10-model-routing-economics/shared-routing-economics.md",
        "rows": [
            {"label": "ROUTING AND ESCALATION", "nodes": [
                {"t": "PAMR", "id": "B50", "lines": ["Model tier by phase", "ORIENT Tier-1 · PLAN Tier-2", "EXECUTE Tier-3 by complexity", "VERIFY Tier-1"]},
                {"t": "CPRA", "id": "B51", "lines": ["Route at phase entry only", "Same model for the phase", "Protects prompt cache"]},
                {"t": "EGCE", "id": "B52", "lines": ["Verify, then escalate one tier", "Only on failure with evidence", "Skip for high complexity"]},
            ]},
            {"label": "BUDGET AND STOP", "connect_next": False, "nodes": [
                {"t": "LBEA", "id": "B53", "lines": ["Step, phase, task, session budgets", "NOMINAL → WARN →", "CRITICAL → EXHAUSTED"]},
                {"t": "Circuit breaker", "id": "B53", "lines": ["3 same errors", "30s cool down", "Force review or new plan"]},
            ]},
        ],
        "rules": [
            "A fixed model per phase protects the prompt cache.",
            "Never escalate twice for the same step.",
            "Critical or exhausted budgets can stop the task.",
        ],
    },
    {
        "num": 9, "slug": "09-business-logic", "title": "Layer 9 — Business Logic Layer (DFL)",
        "subtitle": "Make the agent respect project rules, dependencies, API truth, and code size limits.",
        "ids": "B54 B55 B56 B57 B58 B59 B60", "accent": "#79C0FF", "fill": "#0D1A2D",
        "footer": "Detailed design: docs/solutions/11-business-logic-domain/shared-domain-fidelity.md",
        "rows": [
            {"label": "PLAN-TIME CHECKS", "nodes": [
                {"t": "CFPP", "id": "B54", "lines": ["Extract project constraints", "Keep Constraint Document", "Check plan against rules"]},
                {"t": "DFPEP", "id": "B55", "lines": ["Dependency-first traversal", "Answer for every dependent", "Before any entity edit"]},
                {"t": "MVEP", "id": "B57", "lines": ["Size and abstraction budget", "New abstraction needs 3+ callers", "Match doc density"]},
                {"t": "AEVL", "id": "B58", "lines": ["Verify APIs in graph or packages", "Never from memory", "Typecheck after edit"]},
            ]},
            {"label": "DELIVERY, SKILLS, AND REVIEW", "connect_next": False, "nodes": [
                {"t": "Structural limits", "id": "B56", "lines": ["Runtime bridge, spec files", "Domain files for hidden rules"]},
                {"t": "SPCP", "id": "B59", "lines": ["Explain while fixing", "Show diagnostics and chain", "Keep developer skill"]},
                {"t": "VLRA", "id": "B60", "lines": ["Risk-stratified review", "Auto-approve, light, or full"]},
            ]},
        ],
        "rules": [
            "Every changed entity gets a per-dependent answer.",
            "APIs not found in the graph or packages are blocked before write.",
            "Checkpoints: pre-ORIENT, pre-CODE, pre-COMMIT, post-TASK.",
        ],
    },
    {
        "num": 10, "slug": "10-edit-integrity", "title": "Layer 10 — Edit Integrity Layer (EIL)",
        "subtitle": "Wrap every write_file so the edit is safe, matches the file, keeps style, and ships no placeholder.",
        "ids": "B61 B62 B63 B64", "accent": "#F78166", "fill": "#2D0D00",
        "footer": "Detailed design: docs/solutions/12-edit-mechanics-quality/shared-edit-integrity.md",
        "rows": [
            {"label": "STAGES 0–2: WHICH FILE, IS IT FRESH, WHERE TO INSERT", "nodes": [
                {"t": "Stage 0 · Derived file", "id": "B63", "lines": ["Lockfile or generated?", "3 signals + known list", "Block and point to source"]},
                {"t": "Stage 1 · Freshness", "id": "B61", "lines": ["Hash vs last-read hash", "Stale file: force re-read"]},
                {"t": "Stage 2 · Fuzzy edit", "id": "B61", "lines": ["6-step match cascade", "Exact → whitespace → quotes", "→ context → AST anchor", "Parse before disk write"]},
            ]},
            {"label": "STAGES 3–5: STYLE, PLACEHOLDERS, POST-EDIT", "connect_next": False, "nodes": [
                {"t": "Stage 3 · Style", "id": "B62", "lines": ["Format changed lines only", "AST naming convention check"]},
                {"t": "Stage 4 · Placeholder scan", "id": "B64", "lines": ["TODO, stubs, fake secrets", "Empty catches, weak tests", "Diff-scoped: added lines only"]},
                {"t": "Stage 5 · Post-edit", "id": "B61", "lines": ["Update read cache", "Reindex graph", "Record actual diff in trace"]},
            ]},
        ],
        "rules": [
            "Parse before write: never write broken syntax.",
            "A BLOCKER placeholder cannot pass the completion gate.",
            "Derived files are edited via their source, not directly.",
        ],
    },
    {
        "num": 11, "slug": "11-verification-integrity", "title": "Layer 11 — Verification Integrity System (VIS)",
        "subtitle": "Make tests trustworthy: stop weakened tests, sort real regressions from old failures, and block unproven claims.",
        "ids": "B65 B66 B67", "accent": "#F78166", "fill": "#2D0D00",
        "footer": "Detailed design: docs/solutions/13-verification-integrity/shared-verification-integrity.md",
        "rows": [
            {"label": "THREE GUARDS", "nodes": [
                {"t": "TETIS", "id": "B65", "lines": ["Pre-task test baseline", "Classify test diff", "WEAKENING: BLOCK", "Protect CI files, mutation check"]},
                {"t": "BARD", "id": "B66", "lines": ["Run tests before edits", "NEW_FAILURE: fix", "PRE_EXISTING: ignore", "NEWLY_FLAKY: 3-run protocol"]},
                {"t": "EOSB", "id": "B67", "lines": ["Detect false pass claims", "Detect dismissed errors", "Detect confidence pressure", "Require re-run with evidence"]},
            ], "connect_next": False},
        ],
        "rules": [
            "The baseline is ground truth, not code guessing.",
            "A pass needs a tool trace, not words.",
            "For concurrent code, tests must fail when a lock is removed.",
        ],
    },
    {
        "num": 12, "slug": "12-environment-process", "title": "Layer 12 — Environment & Process Control (EPCA)",
        "subtitle": "Separate environment, dependency, and network failures from code failures; run safely; enforce git and database rules.",
        "ids": "B68 B69 B70 B71 B72", "accent": "#39D353", "fill": "#0D2A1A",
        "footer": "Detailed design: docs/solutions/14-environment-process/shared-environment-process.md",
        "rows": [
            {"label": "ERRORS, PROCESSES, AND FEASIBILITY", "nodes": [
                {"t": "ESCE", "id": "B68", "lines": ["Classify error source:", "E env, D dependency, N network", "C code. Only C allows edit"]},
                {"t": "PECL", "id": "B69", "lines": ["ATOMIC / BUILD / INTERACTIVE / BACKGROUND", "Non-interactive flags injected", "Tiered timeouts, process registry"]},
                {"t": "FPIDS", "id": "B70", "lines": ["Pre-task checks: permission,", "deps, cycles, resources, API", "Infeasible: clear evidence + halt"]},
            ]},
            {"label": "GIT AND DATABASE DISCIPLINE", "connect_next": False, "nodes": [
                {"t": "GDES", "id": "B71", "lines": ["Atomic commit, message rules", "Branch safety", "Never stage user hunks", "PR over 500 lines: warn"]},
                {"t": "SAMI", "id": "B72", "lines": ["Schema + migration graphs", "5 safety checks before apply", "ORM updates = MUST EDIT set"]},
            ]},
        ],
        "rules": [
            "Only code-class errors authorize a code edit.",
            "No interactive commands; background processes cleaned at session end.",
            "Infeasible tasks stop at once, before spending budget.",
        ],
    },
    {
        "num": 13, "slug": "13-domain-perception", "title": "Layer 13 — Domain Perception Extension (DPEL)",
        "subtitle": "Let the agent see what code reading and serial tests cannot show: rendered UI, timing races, and package risk.",
        "ids": "B73 B74 B75", "accent": "#FF7B72", "fill": "#2D0D00",
        "footer": "Detailed design: docs/solutions/15-domain-specific-blind-spots/shared-domain-perception.md",
        "rows": [
            {"label": "ACTIVATE ONLY WHEN THE TASK CLASS MATCHES", "nodes": [
                {"t": "VVP — UI files", "id": "B73", "lines": ["Trigger: CSS, JSX, TSX, stories", "CSS check → browser render", "→ visual diff → accessibility", "Blocker: accessibility violation"]},
                {"t": "CSAS — concurrency", "id": "B74", "lines": ["Trigger: locks, threads, async", "Static patterns → race detectors", "→ 30s stress test", "Blockers: race, deadlock"]},
                {"t": "SCSG — new package", "id": "B75", "lines": ["Trigger: install or manifest change", "Name, CVE, provenance,", "license, maintenance", "Fix-first: install patched version"]},
            ], "connect_next": False},
        ],
        "rules": [
            "Each sensor starts only for its task class; no cost for other tasks.",
            "Screenshots stay as file references, not inline image tokens.",
            "SCSG runs before install scripts execute.",
        ],
    },
    {
        "num": 14, "slug": "14-multi-agent", "title": "Layer 14 — Multi-Agent Coordination",
        "subtitle": "Use more than one agent only when it truly helps, and keep workers isolated and accountable.",
        "ids": "B46 B47 B48 B49", "accent": "#A371F7", "fill": "#1E0D3D",
        "footer": "Detailed design: docs/solutions/09-multi-agent-coordination/shared-coordination-architecture.md",
        "rows": [
            {"label": "WHEN TO SPLIT THE WORK", "nodes": [
                {"t": "CMAA gate", "id": "B47", "lines": ["3 conditions must all hold:", "parallel nodes, single agent", "struggled, no shared edits", "Max 3 workers"]},
                {"t": "Typed task graph", "id": "B46", "lines": ["TDG + typed contracts", "Commit-hash receipts", "No free-form chat"]},
                {"t": "Worker", "id": "B46", "lines": ["Own git worktree", "Own context + SIM", "One task, one contract"]},
            ]},
            {"label": "MERGE, VERIFY, AND TRACE", "connect_next": False, "nodes": [
                {"t": "Merge train", "id": "B46", "lines": ["Sequential merge", "Conflict + contract checks", "Integration tests"]},
                {"t": "VFEP", "id": "B48", "lines": ["4-layer verification", "Risk-stratified review"]},
                {"t": "DTAMA", "id": "B49", "lines": ["Spans + handoff records", "Classify failure owner", "Over 15% overhead: abort"]},
            ]},
        ],
        "rules": [
            "Single agent is default; most tasks stay single.",
            "Shared entity → sequential, not parallel.",
            "Failed contract or overhead over 15% → back to single agent.",
        ],
    },
    {
        "num": 15, "slug": "15-user-experience", "title": "Layer 15 — User Experience Systems",
        "subtitle": "Make agent work clear, honest, low-effort, and visible in cost.",
        "ids": "B16–B24", "accent": "#56D364", "fill": "#0D2A1A",
        "footer": "Detailed design: docs/solutions/03-user-experience/shared-integration.md",
        "rows": [
            {"label": "HONESTY AND SCOPE", "nodes": [
                {"t": "MSCCP", "id": "B16", "lines": ["Confidence calibration", "State verified vs unverified"]},
                {"t": "ERCP", "id": "B17", "lines": ["Evidence-required completion", "CompletionEvidence package"]},
                {"t": "DAEP + SSBD", "id": "B18 B19", "lines": ["No duplicate code", "Stay inside requested scope"]},
            ]},
            {"label": "EFFORT, SAFETY, AND COST VISIBILITY", "connect_next": False, "nodes": [
                {"t": "ESPM + MACP", "id": "B20 B21", "lines": ["Session memory", "Fewer questions", "Protect attention"]},
                {"t": "GHTDE", "id": "B22", "lines": ["Split complex tasks", "Raise the size ceiling"]},
                {"t": "TAAS + CTUD", "id": "B23 B24", "lines": ["Permission preview", "Token + cost dashboard"]},
            ]},
        ],
        "rules": [
            "Report only what was verified; name what was not checked.",
            "Confidence maps to evidence, not mood.",
            "Cost and permission changes stay visible to the user.",
        ],
    },
]


def main():
    out_dir = os.path.dirname(os.path.abspath(__file__))
    sizes = {}
    for layer in LAYERS:
        svg, h = layer_svg(layer)
        path = os.path.join(out_dir, f'layer-{layer["slug"]}.svg')
        with open(path, "w", encoding="utf-8") as f:
            f.write(svg)
        sizes[layer["slug"]] = (layer["num"], h)
        print(layer["slug"], h)
    return sizes


if __name__ == "__main__":
    main()
