# Shared Edit Integrity Layer (EIL) for B61–B64

Design only, no code. Wraps every write_file, apply_patch, str_replace. All checks are deterministic: no model calls, no token cost, about 300ms total.

## Stage order

0. **Derived file check (B63)**: classify target as DERIVED or SOURCE via first-5-line comment marker, path pattern, .gitattributes. Derived -> block and give source redirect. Source -> next.
1. **Freshness check (B61)**: compare current file hash to the hash at the model's last read. Stale -> inject current file, ask the model to restate the edit.
2. **Shadow buffer apply (B61)**: fallback cascade: exact -> whitespace-normalized -> quote-normalized -> fuzzy context anchor -> AST node anchor -> fail with fresh context. Render in memory, parse with Tree-sitter. Syntax error -> discard, file untouched. Atomic: all hunks or none.
3. **Style normalization (B62)**: build style profile (config, .gitattributes, nearby code). Run formatter restricted to changed lines. Naming check via AST. Classify auto-fix / offer / human. Above threshold blocks commit.
4. **Placeholder scan (B64)**: diff-scoped. Five categories: SATD, body stubs, fake values, empty handlers, weak tests. BLOCKER -> inject finding, block completion. WARNING -> show. INFO -> log.
5. **Post-edit integration**: update read cache hash (B02), reindex file in graph (B01), write actual diff to action trace (B38), run B13 syntax gate.

## Links

- Category 7: Stage 5 records the real applied diff in the action trace (B38), not the intended diff.
- Category 2: shadow-buffer parse is an early B13 check before disk; B13 checks after. Defense in depth: no broken file lands.
- Category 11: fake values (B64 cat 3) overlap B58 fake APIs. Both gates run; either blocks.
- Category 5: DPS BLOCKERs become unsatisfied criteria in DDE (B31). Completion cannot issue evidence.
- Category 1: removes the costly retry turns for mechanical edit failures.

## Impact (source estimates)

| Bottleneck | Mechanism | Estimate |
| --- | --- | --- |
| B61 | 5 fallback stages + shadow buffer + freshness | 20–30% failure -> near 0; retries gone |
| B62 | Formatter + AST naming + diff trim | style errors to formatter tolerance |
| B63 | 3 signals + source redirect | lost derived edits blocked |
| B64 | Diff-scoped scan, 5 categories | no BLOCKER placeholder reaches done |

Numbers are source estimates, not measured.
