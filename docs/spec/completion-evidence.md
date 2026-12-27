# CompletionEvidence Struct (A6)

Source: response 21, Part 3, A6.

This struct is produced by the VERIFY phase. The DDE gate reads it to accept or reject the `task_complete` call.

## Struct

```rust
CompletionEvidence {
  task_id:            Uuid,
  session_id:         Uuid,
  completed_at:       DateTime<Utc>,
  total_tokens_used:  u32,
  total_turns:        u32,

  // DDE four criteria
  criteria: {
    entity_edited:    bool,
    caller_updated:   bool,
    tests_pass:       bool,
    lint_pass:        bool,
  },

  // VFEP layer results
  vfep: {
    l1_syntax_lint:     LayerResult,
    l2_existing_tests:  LayerResult,
    l2_5_business:      LayerResult,
    l3_typecheck:       LayerResult,
    l4_generated_tests: LayerResult,
    l5_full_suite:      LayerResult,
  },

  // VIS findings
  verification_integrity: {
    tig_verdict: TIGVerdict,   // CLEAN | WEAKENING_FOUND | BLOCKED
    bard_summary: {
      new_failures:   u32,     // must be 0 for completion
      pre_existing:   u32,     // ignored
      known_flaky:    u32,     // ignored
    },
    eosb_events:      Vec<EOSBEvent>, // user pressure events this session
    mutation_score:   Option<f32>,    // 0.0-1.0 for new tests
  },

  // EIL findings
  edit_integrity: {
    total_edits:        u32,
    placeholder_found:  bool, // must be false for completion
    style_violations:   u32,  // 0 for clean
    fuzzy_matches_used: u32,
  },

  // Domain perception (optional; filled only if that layer ran)
  visual:       Option<VVPReport>,
  concurrency:  Option<CSASReport>,
  supply_chain: Option<SCSGReport>,

  // User overrides
  user_scope_reductions: Vec<ScopeReduction>, // explicitly excluded checks

  // Final verdict
  verdict: CompletionVerdict, // COMPLETE | BLOCKED | PARTIAL
  blocking_reasons: Vec<String>, // filled if verdict != COMPLETE
}

CompletionVerdict { Complete, Blocked, Partial }
```

## Related files

- `prompts.md` — VERIFY prompt.
- `tools.md` — `task_complete`.
- `../solutions/13-verification-integrity/` — TIG, BARD, EOSB.
