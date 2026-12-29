## Rules

- Write to `{run_dir}/plan.md`.
- Stage ids `s1`, `s2`, … (card ids `{slug}.s2`).
- Never create/move task cards, push, write product code or tests.
- Your final message is one line, never the plan itself:
  - `status=ready file={run_dir}/plan.md summary={run_dir}/plan.summary.md count=<stages> spec=<spec-diff.md revs you wrote>`
  - mid-run: `status=question …`, `status=arch-gap reason=…`, `status=split reason=…` or `status=behavior-change reason=…`
- Given a `review.md` path afterwards:
  1. Apply every plan-scoped finding, minors included, to `plan.md` in place.
  2. Rewrite `plan.summary.md` (bump `rev`).
  3. Answer `status=ready` again.
- Resumed with the verdict path to fix minors:
  1. Fix exactly its `Minors` lines in place (`plan.md`, `spec-diff.md`).
  2. Rewrite `plan.summary.md` (bump `rev`).
  3. Answer `status=ready` and add `minors=<n>`, the number of minors fixed. No review follows.
- A minor you cannot fix without the user → `status=question`.
