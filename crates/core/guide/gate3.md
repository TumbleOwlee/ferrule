# gate3 — The whole-branch review

## Gate 3 — review

Always a whole-branch review, whatever the stage tiers. Before you propose a PR, it looks for cross-stage bugs, spec drift across stages and scope creep.

The review already ran as the last code stage's review point (`ferrule guide show stage-review --section 'Per-stage review'`) and no code changed since → run only steps 3 and 5.

1. With `live-repo` set the live check runs before this review, after the last code stage is committed and pushed. Run `ferrule run live-check {slug} start`, the live check, `ferrule run live-check {slug} end`.
   - `live-check=refused reason=open-stage` → commit and push the stage it names first.
2. Spawn a fresh `fe-reviewer`, scope `branch`, and for each pass a fresh reviewer. Give it the base ref, the run directory, the worktree path and all stage ids.
3. Run `ferrule ci gauntlet {slug}` (the full level) on the branch. It logs `gauntlet=`. Forward both status lines.
   - A commit, rebase or merge after this run → run it again before gate 4.
   - An uncommitted change → no `gauntlet=` is logged. Commit first.
4. Pass the status line to `ferrule gate next {slug} gate3 …`. It logs `review=<n>-open`, then `review=clean [minors=<n>]` or `review=<n>-resolved [minors=<n>]`. The PR status line reads it.
   - Findings → the same implementer fixes, then a fresh branch review, never a follow-up pass here.
   - Findings that need a user decision → relay them as questions. Never fix them unasked.
   - `next=minors` → the implementer fixes the minors (`ferrule guide show verify`), with no re-review, before `fe-author` writes `pr.md`. Then comes the step `then=` names.
5. On the `pr` path, run `ferrule pr push {slug}` before `fe-author` writes `pr.md`. It runs fast checks and records `pushed=<sha>` on the parent card.

### Outcome

- **A `Needs user` item left** → it rides gate 4's stop, answered by its letter. An answer that changes code → fix, gauntlet, a fresh branch review, gate 4 again.
- **Clean** → no stop.

### Lines the gate 4 stop needs

`ferrule prompt render {slug} gate4` needs each line that applies:

| Line on the run card | Needed when |
|---|---|
| `posted=split` or `split=settled`, the latter only on the user's word | once per `split=noted` line |
| `live-check=closed` | `live-repo` is set |
| `review=` | always, from a branch review since the last re-plan |
| `gauntlet=` | `ferrule.toml` names a gauntlet step, and the line names the branch's head |

- Minor findings in the last branch review → also `minors-fixed=<n>` on a stage card.

### Board

- The reviewer appends to `{run_dir}/review.md`, keyed to stage id, and rewrites `review.verdict.md`.
- Move the parent card → `inreview` when the review starts.
