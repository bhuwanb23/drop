//! Layer 1 — PinnedBuffer template (~60-120 tokens at runtime).
//!
//! The governance content that must survive every compaction and
//! every phase transition: the task anchor and the scope boundary.
//! The structure is constant; the `{...}` slots are filled per turn
//! by the session prompt assembler. In Phase 3 MVP the authorized
//! entity list is `"PENDING"` (RBAA scope arrives Phase 5).

/// Filled by `build_pinned_buffer` in the session crate:
/// `{task_description_first_80_chars}`, `{authorized_entity_list_or_PENDING}`,
/// `{current_phase}`, `{budget_state}`, `{budget_fraction_pct}`.
pub const PINNED_BUFFER_TEMPLATE: &str = r"TASK ANCHOR [pinned — do not ignore]:
{task_description_first_80_chars}

SCOPE [pinned]:
Authorized entities: {authorized_entity_list_or_PENDING}
Phase: {current_phase}
Budget: {budget_state} ({budget_fraction_pct}% used)";
