## Spec edits

Edit `spec-diff.md` in place:
- Add what the structure needs, with the next free local ID (`R<n>` for a requirement, `E<n>` for an edge case, each series from 1):
  - public-surface entries: `## Other spec changes` rows in `api-contract.md`/`data-contract.md`, with their owning requirement
  - an edge case the code reveals
- Sharpen or drop a draft entry.
- Resolve `## Deferred` items owned by `architecture`, removing each.

Ask or record each change:
- A change that contradicts a scenario or a `(user)` line of `decisions.md` is asked first (`Entry:` line quoting it).
- Every other change is appended to `decisions.md` as a `(chosen)` `[spec <ID>]` line. The user confirms it at the architecture stop.

Each pass bumps the rev and adds one `Revisions:` line ending `(fe-architect)`.

### Non-behavior run

No `spec-diff.md` (a non-behavior change) → no spec edits. A structure that needs observable behavior to change → end your turn on `status=behavior-change reason=<what and why>`. The orchestrator runs gate 1, then resumes you.

### Split

A change needed only for something outside the goal (an area the brief's `Area:` line doesn't name, an upstream dependency) → ask: split (recommended) or fold in.
- Split:
  1. Narrow the entry to what holds today, or state the gap as an `E` entry.
  2. Record the decision.
  3. End your turn on `status=split reason=<what is split off, one line>`.
  4. Resumed → continue.
- Fold in:
  1. Rewrite the `Goal:` line to the widened scope.
  2. Record the decision.
