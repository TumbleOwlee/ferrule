# spec-changes — How the spec settles after the brief

## Spec changes

The spec is drafted best effort and settles as the run learns:

| Phase | Who changes it |
|---|---|
| architecture | `fe-architect`, in `spec-diff.md`, local IDs |
| gate 2 | `fe-planner`, in `spec-diff.md`, then fixes IDs |
| after `s0` | `fe-implementer`, in the branch's `docs/specs/`, inside the stage commit |

Before `s0` the agents ask the user through their question batches. What they decided alone shows in the next stop's `Confirm:` block.

### After s0

- The implementer logs `spec-delta` on its card and reports `delta=<n>`.
- The stage's reviewer classifies each change: its own review, or the batch review that covers it.
- A stage that changes the spec always gets a review: `ferrule stage tier {slug} s<n>` promotes it.
- A stage whose question answers come after its tier decision runs the tier again before its commit (`ferrule guide show stages --section 'Stage steps'`).

The classes:
- **origin=user** → kept: the user asked for it. No `Needs user` item.
- **detail** → listed on the verdict and the auto-continue line, with no decision.
  - It is kept: `fe-author` writes `issue-comment.md`.
  - Post it with `ferrule issue post {slug} --comment` (`ferrule guide show issue`).
- **meaningful** → a `Needs user` item: keep, revert, or split. Stage-stop rule 1 fires. The answer goes to the implementer.
  - **keep**, issue filed:
    1. Resume `fe-author` for `issue-comment.md`.
    2. Post it with `ferrule issue post {slug} --comment`.
    3. Log `spec-keep=<IDs>` on the parent card.
    - A kept architecture deviation → also a fresh `fe-architect` records it in `architecture.md` and its summary, with no stop.
  - **revert** → the implementer reworks to the approved text, then gauntlet, then a follow-up pass by the same reviewer.
  - **split** → `ferrule guide show split`. The implementer narrows the entry.

Gate 3's reviewer checks that every branch spec change was classified. Gate 4's sync makes `spec-diff.md` the final spec, never one the orchestrator composes.
