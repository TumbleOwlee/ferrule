# gate2 — The plan, the tracking issue draft, approval

## Gate 2 — plan and tracking issue

Spawn `fe-planner` with:

- the `{run_dir}/spec-diff.md` path (none for a non-behavior change)
- the `{run_dir}/architecture.md` path (none on `no-arch` and when the architecture step was skipped)
- `arch=skipped` when it was
- the affected area(s)
- anything the user volunteered

Give it nothing else. The agent explores the repo itself, starting from the architecture's code map. It writes `plan.md` and `plan.summary.md`, edits `spec-diff.md` and assigns its fixed IDs.

### Status lines

Pass every status line of the gate (planner, plan reviewer, the author's issue answer) to `ferrule gate next {slug} gate2 …`. It logs `plan-review=`. The stop needs that line.

- Review rounds follow `ferrule guide show verify`: a fresh `fe-reviewer`, scope `plan`.
  - Findings with `count>0` → resume the planner (`plan.prev.md` first), then the same reviewer's follow-up.
  - A clean or `count=0` review with minors answers `next=minors` → resume the planner with the verdict path to fix them. No review follows the fix. Its status line goes back to `ferrule gate next`.
- `run-next=refused reason=stage-order` on the planner's `ready` → resume the planner with the hint. No review starts before the numbers rise.
- The issue draft comes from `fe-author` (`ferrule guide show issue`).
  - A non-behavior run spawns it now with the goal verbatim, `plan.summary.md` and `{run_dir}/`.
  - Then comes the stop or the notice. `ferrule gate next` decides which.
- `arch-gap` → resume `fe-architect` with the reason verbatim. Its `ready` → resume the planner, with no stop of its own.
- `split` → `ferrule guide show split`.
- `behavior-change` → `ferrule guide show principles --section 'Principles — implementation'`.

### Stop

The plan's `Stop` column says which stages stop for approval beyond the `ferrule guide show stage-review --section 'Stage stop'` rules. This stop settles it. The user may tick or untick stages in the answer, and change tiers too.

- **Stop:** `ferrule prompt render {slug} gate2 --issue <new | n>`. Option 1 adds stages to the `Stop` column. The stop shows:
  - `plan.summary.md`
  - the verdict, when findings survived two rounds
  - the brief, when it moved
  - `issue.md`, only as its `Issue:` line
- **Notice:** `ferrule prompt render {slug} gate2-notice`, no answer awaited, then *On approval*.

<!-- done: gate2 -->
**On approval:** `ferrule gate approve {slug} gate2 --issue <new | n> [--stops s1,s3] [--tiers s2=batched,…] [--branch <type>/{slug}] [--live-repo <owner/name>]` does this, in order:
1. It files or rewrites the issue (`ferrule guide show issue`) and records `issue`.
2. It adds the worktree `{worktree}` on a new branch off `{main}`. `--branch` names it. The default is `feat/{slug}`.
3. In one board transaction:
   - It records `branch`, `gate2`, `live-repo` when given, and `gate1` while it is pending.
   - It moves the run card → `inprogress`.
   - It creates one stage card per row of `plan.md`'s `## Shared` stage table (`s0` only when the plan has one). Stage ids match plan ids.
   - Each card takes `title`, `files` and `blocked-by` from the table.
   - It gets `stop: yes` for every stage `plan.summary.md`'s `Stop` column marks and every stage `stops=` names (the user's ticks at the stop).
   - Its `tier:` is the plan's tier. `--tiers` overrides it. A stop-marked stage is forced `own`.

<!-- done: gate2 -->
It prints `approve=done gate=gate2 issue=<n> worktree=… stages=<count>`.
- A refused move (`reason=move`) writes none of step 3.
- Approved again (resuming) → the date is kept and only what is missing is done (`action=recorded`).
  - A `--branch` other than the card's `branch` → refused (`reason=branch`).
- `approve=refused reason=tier` (a skipped stage with a risk, or a Risk word that is no risk) → resume the planner or change the tier with `--tiers`.
- `approve=refused reason=no-stages` → the planner's table is missing or malformed: resume the planner.
- `approve=refused reason=stage-order` → a stage's number is not higher than the one above it in the table: resume the planner with the hint.
- Every `approve=refused` line ends in `hint=<fix>`.

A `split=noted` line on the run card without its issue → `ferrule guide show split` steps 3 to 5, once per waiting split.

Then spawn the implementer (`ferrule guide show stages`).
