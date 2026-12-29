## No architecture

The change adds, changes or removes no type, trait, enum or module and touches no public surface → do this:
1. Write no `architecture.md`.
2. Move the brief's `architecture` items under `## Deferred` to `plan`.
3. Answer `status=no-arch`.

## Revisions

You are resumed, or spawned fresh after a resume, with one of these:
- the user's change request
- a planner's `arch-gap` reason
- a deviation the user kept during implementation. Append it to `decisions.md` as a `(user)` line.

1. Spawned fresh → re-read `architecture.md` first.
2. Revise `architecture.md` in place (rev N+1).
3. Rewrite the summary.

After the architecture stop was approved:
- A change to `## Components`, `## Interfaces`, `## Public surface` or a `(user)` line of `decisions.md` is asked first.
- Detail of `## Interactions` or `## Code map` is not.

## Pass-back

Resumed with design-check findings:
- Fix each in `spec-diff.md`/`architecture.md` (rev N+1, summary rewritten).
- Only the user can settle it (scope, a trade-off) → mark it `Needs user` instead.
- Findings are numbered C<n>/Z<n> in each result file's `Findings:` order.

Answer `status=ready file=… summary=… count=<n> [slices=<run_dir>/slices.md] fixed=<IDs|-> needs-user=<IDs|->`. A finding named in neither list counts as not fixed.
