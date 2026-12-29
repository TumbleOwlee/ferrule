# replan — Re-planning the uncommitted stages

## Re-plan

A re-plan rewrites every stage without a commit on the branch, the current one included. A committed stage is never replanned.

1. Run `ferrule stage replan {slug} start`. It prints `replan=started from=s<n>`.
   - `from` is the lowest stage id whose card has no `commit=`. Asked at gate 4, it is the next free stage number, and the run card → `inprogress`.
   - It logs `replan from=s<n>` on the run card.
   - It removes the card's `gate4` date, so gate 4 is approved anew.
   - It snapshots `plan.md` as `plan.prev.md`. No `plan.md` (a rebuilt board) → no snapshot.
   - The current implementer is dropped, never resumed. Its uncommitted work stays in the worktree.
2. Spawn a fresh `fe-planner` with the `ferrule guide show gate2` input, plus `mode=replan from=s<n>`, the reason verbatim and the worktree path.
   - `question`, `arch-gap` and `split` → as at gate 2.
   - Its `ready` is refused with `reason=stage-order` → resume it with the hint. The numbers in the new stage table do not rise.
3. Pass `ready` and the review's status lines to `ferrule gate next {slug} replan …`. Review rounds run as at gate 2, with scope `plan from s<n>`. `ferrule gate next` logs `plan-review=`. The stop needs that line. Then comes one of these:
   - The **stop** `ferrule prompt render {slug} replan --from s<n>`. It shows the plan summary. It adds the architecture summary and the brief when their revs moved (an arch-gap during the re-plan), and a verdict with a `Needs user` item.
   - Asked at gate 4's stop with nothing moved: the notice `ferrule prompt render {slug} replan-notice --from s<n>`. It logs `replan=pre-authorized`.
4. Approved at the stop → `ferrule gate approve {slug} replan` first.
5. Then, after the stop or the notice, run `ferrule stage replan {slug} approve [--stops s<a>,s<b>]` (`--stops`: the stages the user ticked). It does this:
   - It re-logs every replaced card's `spec-delta … added` line on the run card as `-- retired`, so their IDs stay retired.
   - It swaps the cards from `from` on for the new plan's stage table in one step.
   - It logs `replan=approved` and re-renders the PR body.

- A re-plan that only drops stages ends its stage table before `from` and is approved the same way.
- A stage is dropped only by a re-plan, never by moving its card.

### Next

- `replan=approved … stages=0` (nothing added) → spawn no implementer, and the next step is gate 3's branch review.
- Otherwise → spawn the implementer (`ferrule guide show stages --section 'Stage rules'`). Its brief says the worktree holds the dropped implementer's uncommitted work.

The run rejoins at gate 3's branch review, then gate 4, which shows the new plan summary.
