# Gates — API contract

## ferrule gate approve flags

- `gate2 --live-repo <owner/name>` names the live-check repository (GA-R-062)
- `gate2 --tiers s<n>=<own|batched|skipped>,…` sets the tier of each stage named. Lists only the overrides (GA-R-070)
- `approve=refused reason=tier stage=s<n> risk=<host-writes|persisted-state|public-surface> hint=<fix>` — a skipped tier on a stage with a risk. Nothing is written (GA-R-071)
- `approve=refused reason=tier stage=s<n> risk=<word> hint=<fix>` — a plan Risk word that names no risk. Nothing is written (GA-E-014)
- `approve=refused reason=stage-order stage=s<n> hint=<fix>` — gate2: `s<n>` is the first stage whose number is not higher than the one above it. Nothing is written (GA-R-291, GA-R-293)
- `arch --plan-stop` asks for gate 2's own stop (GA-R-129)
- no `--lane` flag (GA-R-119)
- no `gate3` gate. `ferrule prompt render` has no `gate3` kind (GA-R-143, GA-R-144)
- no `delta` gate. `gate approve <slug> delta` is a usage error (exit 2) (GA-R-132, GA-E-023)

## ferrule gate change

- `ferrule gate change <slug> <arch|epic> -- <answer>` records a `change` answer. The answer words are joined with spaces (GA-R-168)
- `change=done gate=<gate> comprehension=<findings>/<changed>|logged|- zoom-out=<findings>/<changed>|logged|-`. `logged` marks a result whose event an earlier `change` answer logged, `-` a check without a result. Neither logs an event (GA-R-168, GA-R-167, GA-E-039)
- `do: relay to the architect: <answer> · check results: <path>, <path>` (`· check results: none` without a result file), paths relative to the project root (GA-R-173)
- `change=refused reason=card|order|state|answered … hint=<fix>`, exit 1. Nothing is logged (GA-R-168, GA-E-037)
- an unknown gate or a missing answer is a usage error (exit 2) (GA-R-168)

## ferrule gate ready

- `ferrule gate ready <slug> <arch|epic>` removes the stop's check result files before the checks rerun (GA-R-174, GA-R-172)
- `ferrule gate ready <slug> <arch|epic> [--fixed <IDs>] [--needs-user <IDs>]`, IDs comma-separated, read only while a pass-back awaits (GA-R-178, GA-R-183)
- `ready=done gate=<gate> removed=<0|1|2> run=<k>` (GA-R-174, GA-R-180)
- an item of either list that is neither `-` nor `C<n>`/`Z<n>` (either case, no leading zero) is a usage error (exit 2) (GA-R-178, GA-R-183)
- `ready=refused reason=card|order|state|answered … hint=<fix>`, exit 1. Nothing is removed (GA-R-175)
- an unknown gate is a usage error (exit 2) (GA-R-174)

## ferrule stage tier

- `ferrule stage tier <slug> s<n> [--after-blocker]` prints `tier=<own|batched|skipped> review=<stage|batch|none> [stages=s<a>,…] [promoted=spec-change|batch-blocker]` (GA-R-072, GA-R-073, GA-R-074, GA-R-086, GA-R-087, GA-R-088)

## ferrule stage stop

- `ferrule stage stop` prints `auto` or `stop=<1|2|3|5> reason=<needs-user|verification|pr-threads|plan-marked>`. `[thresholds] stage_stop_lines`, `stage_stop_files` and `stage_stop_checkpoint` are removed (GA-R-112, GA-R-113)

## ferrule stage replan

- `replan=approved from=s<n> stages=<n>` — `stages=0` for a re-plan that adds no stage (GA-R-191, GA-R-194)
- `replan=refused reason=no-stages hint=<fix>` — the stage table leaves the run with no stage (GA-E-049)
- `replan=refused reason=stage-order stage=s<n> hint=<fix>` — approve: as at gate 2, with a hint that also covers the rows of committed stages. Nothing is written (GA-R-292, GA-R-293, GA-R-296, GA-R-297)

## ferrule ci gauntlet

- `--level <push|review|full>`, default full. `--stage s<n>` also runs the tests the stage's diff adds or rewrites, each with the test command its prefix picks and the timeout of `ferrule.toml [test]` (git-writes contract), all of one command's tests in one call when its `run` holds a repeat group or join, else one call per test, and for a stage that commits before its review the review-level steps, `{crates}` as the stage's crates. A failing stage-check call prints `gauntlet=fail step=test:<name>[,test:<name>…]`, naming the tests it failed (GA-R-082, GA-R-083, GA-R-084, GA-R-115, GA-R-176, GA-R-185–GA-R-189, GA-E-019, GA-E-040, GA-E-046–GA-E-048)
- `[[gauntlet.step]] at = [<level>, …]` names the levels a step runs at besides full. `{crates}` in `cmd` expands per level (GA-R-091, GA-R-115, GA-E-009, GA-E-011)
- `gauntlet=pass cov=<pct> sha=<sha> [steps=none] [cached] [dirty]`. `steps=none` — the push or review level selected no configured step, never at full (GA-R-190, GA-E-009)

## ferrule prompt show

- a viewer that cannot be started prints `prompt show: stdout: <path>` and the file, exit 0, as with no viewer (GA-R-114)
- the refusal of an oversized plan.summary.md gives its lines and bytes outside the stage table (GA-R-202)

## ferrule guide show

- no `--lane` flag (GA-R-120)
- agent topics `check-comprehension` and `check-zoom-out` (GA-R-145, GA-R-148)
- `{worktree}` in a topic prints as the absolute path of the run's worktree (GA-R-208, GA-E-057, GA-E-058)

## ferrule prompt render

- no `--recommend` flag. The gate 1 stop offers no lane (GA-R-130)
- `Minors fixed after the review, not re-reviewed: <n>` on the gate 2 and re-plan stops, ` · minors fixed <n>` in the gate 2 and re-plan notice headers (GA-R-142, GA-R-137)
- no `delta` kind. `prompt render <slug> delta` is a usage error (exit 2) (GA-R-133, GA-E-025)
- the arch and epic stops carry a `Design checks:` block (GA-R-152, GA-R-153, GA-R-157, GA-R-159, GA-R-182, GA-R-179):
  - One line per check: `- <comprehension|zoom-out>: <n> finding|findings · <path>`, `- <check>: none found · <path>` or `- <check>: did not run`.
  - Each per-check line, `did not run` included, ends ` · runs <k>, fixed <n>`.
  - ` · cap reached` follows when the third run ended the loop with a finding.
  - Then come `- C<n> <finding>` and `- Z<n> <finding>` lines, with the marked findings as `- C<n> (needs user) <finding>` after the last run's.
- `Gauntlet: failed step=<step>` on the gate 4 stop (GA-R-278)

## Run files

- a `decisions.md` line supersedes an earlier one when it has the same `[spec <ID>]` tag or its why starts `supersedes "<earlier choice>"`. A superseded line is left out of `Confirm:` (GA-R-111)
- `check-comprehension.md` and `check-zoom-out.md` in the run directory, each with a `Checked: spec-diff.md rev <n>, architecture.md rev <m>` line (`rev -` without `spec-diff.md`) and a `Findings:` list (GA-R-156, GA-E-029)
- `check-comprehension.md` and `check-zoom-out.md` are removed once `ferrule gate approve` answers the stop or `ferrule gate ready` runs. `ferrule gate change` keeps them. A confirmed abandon archives them (GA-R-170, GA-R-171, GA-R-174)
- a result file whose event `ferrule gate change` has logged ends with a `Logged: change` line and logs no event again. A checker's rewrite drops it (GA-E-039)
- `check-loop.md` holds the state of the check loop (GA-R-179, GA-R-180, GA-R-182, GA-R-183, GA-E-042):
  - `Run: <k>`
  - `Passed back: <k|->`
  - `Results: comprehension <n|->, zoom-out <n|->`
  - `Passed:`, a list of the passed-back findings as `- C<n> <finding>` / `- Z<n> <finding>`. `ferrule gate ready` and an abandon read it, because the architect's revision makes the result files stale.
  - `Fixed: comprehension <n>, zoom-out <n>`
  - `Needs user:`, a list of `- <C|Z> <finding>`
  - `ferrule gate ready` and `ferrule gate next … checks` write it. `ferrule gate approve` removes it. A `ready` without a pending pass-back resets it. An abandon archives it.
- `diagnosis.md` — the cause of a bug, its reproduction and the place of its regression test (GA-R-221)
- `design-<k>.md` — one competing design each (GA-R-238)
- `spec-diff.md`: the sync line reads ``- rev <n> (<date>) — synced from the branch at <sha>: <IDs> (fe-author)`` (GA-R-273)

## Reviewer status line

- `blockers=<n>` and `minors=<n>` on the stage and batch status line, `minors=<n>` on the branch status line (GA-R-092, GA-R-094)
- `minors=<n>` on the plan review status line (GA-R-138)
- `axes=<axis>,…` on the stage, batch and branch status line, the axes the review checked (GA-R-270)

## ferrule gate next

- `ferrule gate next <slug> stage reviewed=s<n> <status line>` takes `clean` and `findings count=<n>` (GA-R-099, GA-R-095)
- `reviewed=s<n>` is the reviewed stage, for a batch its closing stage. A run without step checks may leave it out (GA-R-281, GA-E-078)
- `run-next=refused reason=reviewed at=stage hint=<fix>` (exit 2) for a missing or unknown `reviewed=` (GA-R-282, GA-R-283)
- `run-next=refused reason=stage-order stage=s<n> hint=<fix>` (exit 1) for the planner's `ready` at `gate2` and `replan`, with the hint of the matching approval. Nothing is logged (GA-R-294, GA-R-295, GA-R-293, GA-R-296, GA-R-297)
- `next=minors then=<stage-stop|stop|pr> [reason=<why>]`, followed by the `run:`/`do:`/`guide:` lines of the step after the fix (GA-R-095, GA-R-096, GA-R-097)
- `usage: ferrule gate next <slug> <stage|gate3|gate2|replan> status=<word>…` (exit 2) for a clean line without `minors=` (GA-R-100)
- `next=minors then=issue|replan` at the `gate2` and `replan` positions, followed by the gate's `guide:` line (GA-R-140, GA-R-135)
- `findings count=0` at `gate2` answers `next=issue`, at `replan` the re-plan stop or notice, in any round (GA-E-026)
- position `gate1` takes the spec author's status line and prints `next=stop` (gate 1 stop), `next=arch` (architecture, no stop) or `next=plan` (architecture skipped, no stop) (GA-R-116, GA-R-117, GA-R-118)
- gate 2's stop for a brief of more than 3 entries carries `reason=size` (GA-R-117)
- gate 2's stop carries `reason=plan-stop` when the combined stop asked for it (GA-R-129)
- position `checks` takes the checkers' hand-off lines (`status=none` when neither returned one) and prints `next=pass-back run=<k>` with `do: relay to the architect: … · check results: <paths>`, or `next=stop` with `run: ferrule prompt render <slug> <arch|epic>`. Both followed by `guide: ferrule guide show <architecture|epic> --slug <slug>`, `epic` on a run of kind `epic` (GA-R-177, GA-R-181)
- the planner's `ready` after a review with minors carries `minors=<n>`, the number of minors it fixed, and the author's `ready` at gate 4 carries `follow-ups=<n>` (GA-R-269, GA-R-274)

## Step refusals

- `<command>=refused reason=step step=<name> [stage=s<n>] hint=<who does what>`, exit 1. `<command>` is `run-next` for `ferrule gate next`, `ready` for `ferrule gate ready`, `render` for `ferrule prompt render`, `card-set` for `ferrule board set` and `card-move` for `ferrule board move` (GA-R-257, GA-R-275)
- the step names: `causes`, `answers`, `plan-review`, `tier`, `review`, `stop-decision`, `stage-approval`, `minors`, `axes`, `live-check`, `branch-review`, `gauntlet`, `spec-sync`, `follow-ups`, `split` (GA-R-261 to GA-R-274, GA-R-279, GA-R-280, GA-R-286)

## Card events

- `tier=<tier> review=<stage|batch|none> [promoted=<why>]` on a stage card, logged only by `ferrule stage tier`. `review=` is the review point that `ferrule stage tier` prints (GA-R-072, GA-R-073, GA-R-265, GA-R-266)
- `gauntlet=pass|fail` on the run card, logged by `ferrule ci gauntlet` at level full (GA-R-090)
- `review=clean scope=<stage|batch> [stage=s<n>] [minors=<n>]`, `review=clean [stage=s<n>] [minors=<n>]` and `review=<n>-resolved [stage=s<n>] [minors=<n>]` on the run card, logged by `ferrule gate next`. `stage=s<n>` is the stage of `reviewed=` on a stage or batch line. On a branch line it is the highest-numbered stage, and it is absent when that stage is `done` (GA-R-101, GA-R-103, GA-R-265, GA-R-268, GA-R-281, GA-R-284)
- `plan-review=clean round=<k> [minors=<n>]` and `plan-review=findings count=0 round=<k> [minors=<n>]` on the run card, logged by `ferrule gate next` (GA-R-140, GA-R-135)
- `review=<n>-open scope=<stage|batch> [stage=s<n>] round=<k>` on the run card, logged by `ferrule gate next` (RU-R-074, GA-R-265, GA-R-268)
- `spawn agent=architect|planner` on the run card, logged by `ferrule gate next <slug> gate1` when gate 1 passes without a stop. The brief phase ends there (RU-R-075)
- `design-check scope=<comprehension|zoom-out> findings=<n> changed=<n>` on the run card, logged by `ferrule gate approve <slug> arch|epic`, `ferrule gate change` and `ferrule run abandon <slug> --confirm` (GA-R-165, GA-R-168, GA-R-169)
- `design-check scope=<comprehension|zoom-out> findings=<n> fixed=<n> round=<k>` on the run card, logged by `ferrule gate ready`. `round=` marks a round event (GA-R-183)
- `causes=<n>` on the run card, logged by `ferrule run causes` (GA-R-276)
- `minors-fixed=<n>` on a stage card, logged by the implementer. After a batch review it goes on the card of the closing stage. After a branch review it goes on the card of the stage the implementer worked on last, and any stage card counts (GA-R-285). It replaces the event `minor=`, which no guide names and no command reads (GA-R-268, GA-R-280)
- `stop kind=question agent=<agent> count=<n> user=<n>`: the number of questions in `question.md` and of `(user)` lines of `decisions.md` when it was shown (GA-R-262)
- `split=noted -- <what is split off>` and `split=settled -- <why>` on the run card, logged with `ferrule board log`, `split=settled` only on the user's word (GA-R-286, GA-R-287, GA-R-289)

## ferrule hook checker

- a `PreToolUse` guard that refuses every Bash write but a rewrite of the run's two check result files (GA-R-151)

## ferrule hook prober

- a `PreToolUse` guard that refuses Write and Edit calls outside `.ferrule/scratch/` and a run's `diagnosis.md` and `question.md` (GA-R-247)

## ferrule.toml [design]

- `models = [<model>, …]` — two or three different models, default `["opus", "fable"]`. Any other list refuses `ferrule.toml` when it loads (GA-R-249, GA-R-250)
