# planner-replan — Re-planning from a stage

Read by `fe-planner` when spawned with `mode=replan from=s<n>`.

<!-- include: concise -->

<!-- include: planner-role -->

<!-- include: planner-start -->

<!-- include: questions -->

<!-- include: human-text-short -->

## Decision lines

<!-- include: decisions -->

<!-- include: planner-output -->

## Test quality

<!-- include: test-quality -->

## Re-plan

You are spawned mid-run with `mode=replan from=s<n>`. Besides the usual input you get the reason verbatim and the worktree path. The stages before `s<n>` are committed on the branch and fixed.

1. Read `plan.md` whole. No `plan.md` (a rebuilt board):
   - Read `plan.summary.md` and the stage cards instead.
   - Write `plan.md` whole, with each committed stage as its heading plus one line `Committed: <sha>`.
   - The `## Shared` stage table lists every stage.
2. Run `ferrule run log {slug}` to see what landed.
3. Run `ferrule run diff {slug} --uncommitted`. It shows the work the stopped implementer left.
   - The new stages start from that work.
   - Reuse it, or have a step discard it, by name.
4. Rewrite every stage from `s<n>` on: edit, merge, split, add, reorder, drop. Rewrite their rows of the `## Shared` stage table too.
5. Rewrite `plan.summary.md` whole:
   - bump `rev`
   - leave the rows of committed stages unchanged
   - name in `Decide:` what the re-plan changed and why
6. Answer `status=ready`.

While you rewrite:
- Every section before `s<n>` stays byte for byte.
- `decisions.md` is append-only. A decision the re-plan reverses gets a new line.
- New stages take ids from `s<n>` upward in plan order.
- A dropped stage's ID→test rows move to the stage that now pins them.
- A structural change → `status=arch-gap` (`## Input`).
- Ask questions as in `## Interview before drafting` and `## Questions`.
- `from=s0` (nothing landed yet) → the usual gate 2 rules.
- Once `s0` landed, the spec is the branch's `docs/specs/`, not `spec-diff.md`:
  - Edit neither `docs/specs/` nor `spec-diff.md`, and assign no ID.
  - A stage that needs a spec change names it in its steps. Its implementer lands it as a spec change the reviewer classifies.

<!-- include: planner-rules -->
