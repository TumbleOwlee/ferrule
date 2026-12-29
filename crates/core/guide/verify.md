# verify — What runs before every approval stop

## Verify before an approval stop

Verify by running, never by reading.

### Gauntlet

`ferrule ci gauntlet {slug}` runs the `[[gauntlet.step]]`s of `ferrule.toml` in the run's worktree. It puts one status line in context and the full output in `{run_dir}/gauntlet.log`. It has three levels:

| Level | Flag | When |
|---|---|---|
| Stage checks | `--level push --stage s<n>` | At every stage, with the review-level steps for a stage that commits before any review |
| Review | `--level review` | At review points |
| Full | no flag | At gate 3 |

- A pass is cached by the worktree's tree. So the same tree again answers `gauntlet=pass … cached` at once.
- The implementer reruns none of them.
- `--force` reruns a cached tree.

### Reviewer

- Use a fresh `fe-reviewer` per scope, never the planner or implementer. One that shares the author's context reproduces its blind spots.
- A follow-up pass in the same scope resumes that reviewer (`ferrule guide show principles --section 'Principles — implementation'`) with the `review.md` path and `follow-up`.
- Plan scope: before it resumes the planner with findings, the orchestrator snapshots `cp {run_dir}/plan.md {run_dir}/plan.prev.md`. So the follow-up diffs the revision itself instead of trusting the planner's account.

### Minors

Minors never wait for the user. The verdict lists them as `Minors (fixed before commit)`.

- At plan scope, the planner fixes them before gate 2's or the re-plan's stop or notice.
- At every other scope, that stage's implementer fixes every one with the blockers and majors, before the commit. The minors alone get no re-review.
  - It then logs `minors-fixed=<n>` on the stage card. The move to `done` needs it.
- `ferrule gate next` routes them. A clean review with `minors=` above 0 answers `next=minors`, the fix step before the stop.
- Only `count>0` (blockers + majors) loops, with at most **two** fix-and-review rounds per scope.
- Findings still open after the second round go to the user as `Needs user` items on the verdict.

### Overturned findings

A finding is overturned when the user picks another option than the verdict recommends, or calls it wrong (a `change`, a PR reply).

- Log `overturned scope=<scope> count=<n> -- <the finding, ≤ 8 words>` on the parent card.
- `ferrule run metrics` sums them per run. That is the evidence for tuning the review's axes, never a reason to drop a finding mid-run.
