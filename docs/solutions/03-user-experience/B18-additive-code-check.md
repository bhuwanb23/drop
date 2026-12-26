# B18 · Additive-Only Coding — Solution

Severity: HIGH. Category: 3 User experience.

## Problem

- Agents add code instead of modifying or deleting.
- Dead code builds up. Functions get duplicated.
- Models are trained to generate; deletion is rare in training data.

## Solution: Edit-mode classification with delete awareness

### Pre-edit similarity check

Before creating a new entity, search the graph by fuzzy name, matching signature, and body embedding (threshold 0.7).

If something similar exists, warn with options:
1. Modify the existing entity.
2. Reuse it by import.
3. Create new anyway, with a reason why the old one does not fit.

### Post-edit dead code check

- Re-index the edited file (incremental Tree-sitter).
- Flag pre-existing entities in that file that now have zero callers and are not exported, not tests, and not entry points.
- Ask: delete them, or keep with a reason?

```
post_edit_dead_code_check(edit):
  graph.reindex(edit.file)
  orphans = entities in file where callers == 0
            and not exported and not test and not entrypoint
            and existed_before_edit
  if orphans: return DEAD_CODE_ALERT(orphans)
```

### Edit-mode rules (system prompt)

1. Search for similar code before creating anything.
2. Delete old code after replacing or moving it. Never leave orphans.
3. Prefer MODIFY > REUSE > DELETE + CREATE > CREATE.
4. Do not remove comments unless the code they describe is removed too.

## Integration

- Similarity check uses B01 graph + B03 semantic search.
- Dead code check uses the B01 caller graph.
- B10 plan can set MODIFY vs CREATE per entity.

## Impact

Stops codebase bloat and duplicated functions. Keeps hygiene with no cleanup work for the developer.
