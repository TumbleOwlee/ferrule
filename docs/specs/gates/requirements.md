# Gates

## Early stops

**GA-R-116** — A brief of at most 3 entries gets one combined early stop.

**GA-R-117** — A brief of more than 3 entries gets separate early stops.

**GA-R-118** — A brief of one entry or none skips architecture.

**GA-R-126** — A run without a brief gets the combined early stop when its architecture has at most 3 new or changed components.

**GA-R-127** — A run without a brief gets separate early stops when its architecture has more than 3 new or changed components.

**GA-R-128** — A run without a brief or an architecture step has gate 2's stop as its one early stop.

**GA-R-122** — After the combined early stop, gate 2 is a notice unless the plan stop was asked for, the plan review leaves a `Needs user` item or the run reuses an issue.

**GA-R-129** — The combined early stop offers the user a separate plan stop.

**GA-R-123** — A run without an architecture step approves its brief at gate 2's stop, together with the plan and the issue.

**GA-R-119** — `ferrule gate approve` has no `--lane` flag.

**GA-R-130** — `ferrule prompt render` has no `--recommend` flag.

**GA-R-132** — `ferrule gate approve` has no `delta` gate.

**GA-R-133** — `ferrule prompt render` has no `delta` stop.

**GA-R-143** — `ferrule gate approve` has no `gate3` gate.

**GA-R-144** — `ferrule prompt render` has no `gate3` stop.

**GA-R-121** — A run's card has no lane field.

## Stage gate

**GA-R-001** — `ferrule gate approve <slug> stage` is approved while the run card is `inprogress` or `inreview`.

**GA-R-002** — `ferrule gate approve <slug> stage` is refused with `reason=state` while the run card is in any other state.

**GA-R-003** — The `ferrule gate approve` help lists `inprogress` and `inreview` as the run card states of the stage gate.

**GA-R-004** — The stage-review guide directs the last code stage to commit and push the stage, or its review fixes when that stage closes a batch, before gate 4, whether or not its stage stop is shown.

**GA-R-005** — The stage stop's `Approving will:` list names committing and pushing the stage on every stage reviewed on its own, and committing and pushing the review fixes at a batch's review point.

**GA-R-006** — The stage stop's `Approving will:` list names spawning the next stage only while a later stage exists.

**GA-R-007** — The stage stop's `Approving will:` list names gate 4 as the next stop on the last code stage.

## Branch review

**GA-R-008** — The reviewer guide's branch scope directs the review to read the worktree's uncommitted changes as well as the branch's commits.

**GA-R-009** — The reviewer guide's branch scope directs the review to read whole the untracked files the uncommitted diff only lists.

**GA-R-010** — The reviewer guide's `## Spec changes` directs the branch review to read the uncommitted spec changes as well as the committed ones.

**GA-R-078** — Gate 3 always reviews the whole branch, whatever the stages' tiers.

**GA-R-079** — Each pass of the gate 3 review uses a fresh reviewer.

**GA-R-094** — The reviewer's gate 3 branch review status line reports its minor count as `minors=<n>`.

**GA-R-096** — When a clean gate 3 branch review reports `minors=` above 0, `ferrule gate next` answers a step that resumes the implementer with the minors before the review fixes are committed.

**GA-R-125** — A `Needs user` item the branch review leaves is asked on gate 4's stop, never a stop of its own.

**GA-R-239** — The branch review and `/fe-review` check the branch against a fixed list of code smells.

**GA-R-240** — Plan, stage and batch reviews do not check for code smells.

**GA-R-241** — A smell that a small local change removes is a minor.

**GA-R-242** — A smell that needs restructuring is a proposed follow-up, not a finding.

**GA-R-243** — A smell needs restructuring when its removal changes more than one file or a signature that another file uses.

## Stage review

**GA-R-011** — The reviewer guide's stage scope directs the review to read the worktree's uncommitted changes as well as the commits since its base.

**GA-R-012** — The reviewer guide's stage scope directs the review to read whole the untracked files the uncommitted diff only lists.

**GA-R-013** — The reviewer guide's `## Spec changes` directs the stage review to read the uncommitted spec changes as well as the committed ones.

**GA-R-076** — The fixes from a batch review land as one commit at the review point.

**GA-R-077** — Minor findings are fixed by the implementer of that stage before the commit.

**GA-R-080** — A batch's review point covers the commits of every stage in the batch.

**GA-R-095** — When a clean stage or batch review reports `minors=` above 0, `ferrule gate next` answers a step that resumes the stage's implementer with the minors before the stage stop (GA-R-077).

**GA-R-097** — After the minors fix step, the next step is the stop, with no second review.

**GA-R-098** — The stop that follows a minors fix step states how many minors were fixed.

**GA-R-099** — `ferrule gate next <slug> stage` takes a stage or batch review's status line. `findings` with `count=` above 0 answers `next=fix`.

**GA-R-102** — The auto-continue notice that follows a minors fix step states how many minors were fixed.

**GA-R-103** — `ferrule gate next <slug> stage` logs `review=clean scope=stage` on the run card for a clean stage review and `review=clean scope=batch` for a clean batch review.

**GA-R-281** — `ferrule gate next <slug> stage` names the stage of its status line's `reviewed=s<n>` in the `review=` line it logs. For a batch review the status line names the closing stage.

**GA-R-282** — In a run that gets the refusal of GA-R-257, `ferrule gate next <slug> stage` refuses a status line without `reviewed=` with `reason=reviewed`, logging nothing.

**GA-R-283** — `ferrule gate next <slug> stage` refuses a `reviewed=` that names no stage of the run with `reason=reviewed`, logging nothing.

**GA-R-284** — A branch review's `review=` line names the run's highest-numbered stage while that stage is not `done`, and no stage otherwise.

## Review rules

**GA-R-014** — The reviewer guide reads from the specs README only `Rules for writing specs`.

**GA-R-015** — The implementer guide's `## TDD` section states the fixed test-first order.

**GA-R-017** — The reviewer guide's Standards axis checks every rule `AGENTS.md` states, under any heading.

**GA-R-018** — The reviewer guide takes a comment violation's severity from the project's comment rule.

**GA-R-019** — The reviewer guide rates a comment violation a minor when the project states no comment rule.

**GA-R-064** — The reviewer guide does not ask the review to judge test-first order.

**GA-R-065** — The reviewer guide gives the review the card's files-outside, pins-existing and replaced-test notes. A finding may concern the change they point at, and the notes never block or reach a user stop.

**GA-R-067** — The reviewer guide rates a plan bookkeeping gap as no finding, so it blocks nothing and never reaches the verdict.

**GA-R-209** — Every author, architect, planner and reviewer guide, and the implementer's main guide, states the rules for text a person reads.

**GA-R-210** — The `fe-bootstrap` skill states the rules for text a person reads.

**GA-R-211** — The implementer guide has a stage update each top-level doc whose content it changes, in the stage's commit.

**GA-R-212** — The reviewer guide rates a text that breaks the rules for text a person reads as a minor.

**GA-R-213** — The implementer guide leaves PR feedback and conflict handling to the `implementer-resume` guide and names it for each of them.

**GA-R-214** — The stages guide leaves questions, blocked stages, refused pushes and conflicts to the `blocked` guide and names it for each of them.

**GA-R-215** — Only the help of `ferrule` itself describes the notice of a dev build that takes its own copy of the board.

**GA-R-216** — The `handoff` guide lists every agent, every status an agent answers and every position `ferrule gate next` takes.

**GA-R-092** — The reviewer's stage and batch status line reports its blocker count as `blockers=<n>` and its minor count as `minors=<n>`.

**GA-R-100** — At the `stage`, `gate3`, `gate2` and `replan` positions, a `clean` status line, or `findings` with `count=0`, that lacks a numeric `minors=` is a usage error (exit 2).

**GA-R-101** — `ferrule gate next` logs a clean review's minor count above 0 as `minors=<n>` on its `review=` card event.

**GA-R-138** — The reviewer's plan review status line reports its minor count as `minors=<n>`.

**GA-R-226** — The planner, implementer and reviewer guides state the same test quality rules.

**GA-R-227** — The test quality rules take a test's expected values from the spec or a known literal.

**GA-R-228** — The test quality rules send tests through the public interface.

**GA-R-229** — The test quality rules allow a mock only at a system boundary, where it behaves as the real dependency does.

**GA-R-230** — The reviewer guide rates a test that computes its expected value the way the code does as a major.

**GA-R-231** — The reviewer guide rates every breach of the test quality rules other than GA-R-230 as a minor.

## Guide rules

**GA-R-020** — The author, architect, planner, implementer and reviewer guides each take the rules `AGENTS.md` states as binding, naming no category of rule.

**GA-R-021** — No shipped guide cites an `AGENTS.md` heading for a rule.

**GA-R-022** — No shipped guide cites a numbered rule of the specs README.

**GA-R-023** — The principles guide defines a non-behavior change as a change that needs no observable behavior to change.

**GA-R-024** — The author, architect and planner guides each state the local ID forms and their numbering.

**GA-R-025** — The implementer guide states that a stage's `files` list is advisory and a file outside it is noted on the card.

**GA-R-027** — The author guide states how to read an issue's body and comments.

**GA-R-028** — The planner guide states that an entry too coarse is split so each entry holds one rule.

**GA-R-029** — An agent's guide cites only the guide of another of that agent's jobs.

**GA-R-030** — A workflow topic cites no agent's guide.

**GA-R-031** — The author, architect, planner and implementer guides each state the `question.md` shape, batching and `Why you:` rule.

**GA-R-032** — The `reviewer-plan` guide states the stage title rules.

**GA-R-033** — The reviewer guide's follow-up pass names the plan checks by their guide topic.

**GA-R-034** — The implementer guide states that a test's doc comment lists the IDs its assertions directly verify, and only those.

**GA-R-035** — The reviewer guide's Standards axis states the same ID citation rule as the implementer guide.

**GA-R-036** — The implementer guide reads `Rules for writing specs` before a spec change.

**GA-R-037** — The bootstrap skill suggests no `## Project rules` override.

**GA-R-038** — The `planner-replan` guide states the `question.md` shape.

**GA-R-039** — A command's help cites no agent's guide.

**GA-R-040** — The `ferrule stage commit` help cites the `stages` topic.

**GA-R-041** — The help of `ferrule run diff`, `run log`, `run plan-diff`, `spec related`, `spec next` and `spec refs` has no `See:` line.

**GA-R-042** — A shipped skill other than `fe-review` cites no agent's guide.

**GA-R-043** — The README cites no agent's guide.

**GA-R-044** — The author, architect, planner and implementer guides each state the `decisions.md` line shape and its rules.

**GA-R-045** — The `author-late`, `architect-epic`, `planner-replan` and `reviewer-plan` guides each cite no other guide.

**GA-R-046** — The `author-late` guide states the author's working rules, `AGENTS.md` handling and the split brief.

**GA-R-047** — An agent file names one guide for each of that agent's jobs.

**GA-R-048** — `ferrule guide show decisions` refuses the topic as unknown.

**GA-R-049** — `ferrule guide list` lists no `decisions` topic.

**GA-R-050** — The shipped guide sources hold the `decisions.md` line shape and its rules once.

**GA-R-051** — The shipped guide sources hold once any text a single-job guide prints that its agent's main guide also prints.

**GA-R-052** — The `architect-epic` guide states the architect's procedure, the `decisions.md` line shape and the `architecture.md` shape.

**GA-R-053** — The `planner-replan` guide states the planner's procedure, the `decisions.md` line shape and the `plan.md` shape and rules.

**GA-R-054** — The `reviewer-plan` guide states the reviewer's project rules, inputs, follow-up pass and output shape.

**GA-R-055** — The shipped guide sources hold the `question.md` batch and its rules once.

**GA-R-056** — The shipped guide sources hold the ID citation rule once.

**GA-R-057** — The shipped guide sources hold the line `**Concise, compact, facts only.**` once.

**GA-R-058** — Ferrule's sources hold once a paragraph an installed agent file shares with a guide.

**GA-R-059** — No heading section of ferrule's shipped guide or installed-file sources repeats the text of another.

**GA-R-060** — The planner guide reads `Rules for writing specs` before a spec edit.

**GA-R-061** — The `planner-replan` guide reads `Rules for writing specs` before a spec edit.

**GA-R-063** — The implementer guide directs the implementer to check, before review, that each cited spec ID is asserted by its test.

**GA-R-068** — An interface sketch in the architecture binds only what the architecture's `## Public surface` lists.

**GA-R-120** — `ferrule guide show` has no `--lane` flag.

**GA-R-134** — No guide topic names a `delta` review scope, stop or gate.

**GA-R-196** — The `replan` guide states that after a re-plan approve answering `stages=0` the next step is gate 3's branch review, with no new stage started.

**GA-R-197** — The `replan` guide states that a re-plan that only drops stages ends its stage table before `from` and is approved as any other re-plan.

**GA-R-198** — The `replan` guide states that a stage is dropped only by a re-plan, never by moving its card.

**GA-R-205** — The planner guide states that the plan summary has one row per stage, never a range.

**GA-R-208** — A guide that names the run's worktree shows the absolute path of the worktree that the run's `worktree` field names.

**GA-R-232** — The plan names, for each test, the interface it goes through.

**GA-R-233** — The planner guide prefers stages that each work from end to end over stages that each build one layer.

**GA-R-234** — The planner guide cuts a wide rename into stages that add the new form, move the callers and delete the old form, in that order.

**GA-R-235** — The plan review checks the stage cut against GA-R-233 and GA-R-234.

**GA-R-255** — No line of a shipped guide, agent file or skill has more than 60 words.

**GA-R-256** — A guide requires each important step to leave a line in a file its agent writes, in the agent's status line or on the card. A step is important when skipping it changes the result and no command notices.

**GA-R-259** — A guide does not repeat what a refusal's hint prints, except a rule that needs the user's word.

**GA-R-260** — The board guide lists every file a run directory can hold, each with its purpose in one line.

**GA-R-287** — The split guide states that the workflow logs `split=noted` on the run card as soon as the user chooses a split.

**GA-R-288** — The split guide states that a split raised before the tracking issue is filed gets its own issue right after the plan's approval, and that the agent that raised it goes on at once.

**GA-R-289** — The split guide states that `split=settled` is logged only on the user's word, for a noted split that needs no issue from ferrule.

## Step checks

**GA-R-257** — Ferrule refuses the step after an important step while the line of GA-R-256 is missing, changing nothing.

**GA-R-258** — After a refusal of GA-R-257, the workflow resumes the agent that skipped the step, without a stop for the user.

**GA-R-261** — `ferrule board set <slug> diagnosis=reproduced` refuses with `step=causes` while the run card has no `causes=` line. That value says that the agent found a command that shows the bug.

**GA-R-262** — `ferrule gate next` at gate 1, gate 2 and a re-plan, and `ferrule gate ready`, refuse an agent's `ready` or `no-diff` with `step=answers` while `decisions.md` has gained fewer `(user)` lines than that agent's last `question.md` had questions. A `(user)` line records one answer of the user.

**GA-R-263** — `ferrule prompt render` of a gate 2 or re-plan stop or notice refuses with `step=plan-review` while no plan review is logged since the run or its last re-plan started.

**GA-R-264** — `ferrule board move <stage> done` refuses with `step=tier` while the stage card has no `tier=` line.

**GA-R-265** — `ferrule board move <stage> done` refuses a stage whose `tier=` line has `review=stage` or `review=batch` with `step=review` while the last `review=` line that names the stage is missing or has open findings.

**GA-R-266** — `ferrule board move <stage> done` refuses a stage whose `tier=` line has `review=stage` or `review=batch` with `step=stop-decision` while its card has neither an `auto=` nor a `stop=` line.

**GA-R-267** — `ferrule board move <stage> done` refuses a stage whose last stop decision is a `stop=` line with `step=stage-approval` while no `approved=stage` follows that line. `ferrule gate approve <slug> stage` logs it on the run card when the user approves a stage.

**GA-R-268** — `ferrule board move <stage> done` refuses with `step=minors` while the last `review=` line that names the stage has `minors=` above 0 and the stage's card has no `minors-fixed=` line after it, except as GA-R-285 says.

**GA-R-285** — After a branch review, a later `minors-fixed=` line on any stage card of the run satisfies GA-R-268.

**GA-R-269** — `ferrule gate next` at gate 2 and a re-plan refuses the planner's `ready` that follows a plan review with minor findings with `step=minors` while the status line has no `minors=`, the number of minors the planner fixed.

**GA-R-270** — `ferrule gate next` at the stage and gate 3 positions refuses with `step=axes` while the reviewer's status line has no `axes=` or its list lacks one of `spec`, `architecture`, `standards`, `tests`, `docs` and `smells`.

**GA-R-271** — `ferrule prompt render <slug> gate4` refuses with `step=live-check` while the run card has a `live-repo` and its last `live-check=` line is not `closed`.

**GA-R-272** — `ferrule prompt render <slug> gate4` refuses with `step=gauntlet` while the last `gauntlet=` line of the run card does not name the head of the run's branch.

**GA-R-273** — `ferrule gate next <slug> gate4` refuses `ready` with `step=spec-sync` while `spec-diff.md` has no sync line, or `docs/specs/` changed after the commit that line names. The sync copies the branch's final spec entries into `spec-diff.md`, which the PR text is built from.

**GA-R-274** — `ferrule gate next <slug> gate4` refuses `ready` with `step=follow-ups` while the status line's `follow-ups=` is missing or differs from the number of `follow-up-<k>.md` files, the issue drafts for what the run noticed outside its goal.

**GA-R-275** — Every refusal of GA-R-257 has `reason=step` and names the step as `step=<name>`.

**GA-R-276** — `ferrule run causes <slug>` logs `causes=<n>` on the run card when `diagnosis.md` lists 3 to 5 causes, each with a prediction and marked `untested`.

**GA-R-277** — `ferrule run causes <slug>` refuses a `diagnosis.md` that is missing, lists fewer than 3 or more than 5 causes with a prediction, or marks a cause as anything but `untested`, logging nothing.

**GA-R-278** — The gate 4 stop names the failed step when the full gauntlet failed on the head of the run's branch.

**GA-R-279** — `ferrule prompt render <slug> gate4` refuses with `step=branch-review` while the run has no branch review since its last re-plan started, or the last one left findings that are not resolved.

**GA-R-280** — `ferrule prompt render <slug> gate4` refuses with `step=minors` while the last branch review left minor findings and no `minors-fixed=` line on any stage card follows it.

**GA-R-286** — `ferrule prompt render <slug> gate4` refuses with `step=split` while the run card has more `split=noted` lines than `posted=split` and `split=settled` lines together.

**GA-R-290** — `ferrule board set` refuses to clear the field `steps` with `reason=owned`, changing nothing.

## Plan gate

**GA-R-062** — The repository for a live check is named at gate 2.

**GA-R-066** — The implementer guide has a plan bookkeeping gap — a stage's ID→test table or the plan's stage table missing or misnaming a test, ID or file the stage has — logged as a `note` on the stage card, never as a reason to stop.

**GA-R-140** — When a clean plan review, or one with `count=0` and a `Needs user` item, reports `minors=` above 0, `ferrule gate next <slug> gate2` answers a step that resumes the planner with the minors before gate 2's stop or notice.

**GA-R-141** — After the gate 2 minors fix step, the next step is gate 2's stop or notice, with no second plan review.

**GA-R-142** — Gate 2's stop or notice that follows a minors fix step states how many minors were fixed.

**GA-R-135** — When a clean re-plan review, or one with `count=0` and a `Needs user` item, reports `minors=` above 0, `ferrule gate next <slug> replan` answers a step that resumes the planner with the minors before the re-plan stop or notice.

**GA-R-136** — After the re-plan minors fix step, the next step is the re-plan stop or notice, with no second plan review.

**GA-R-137** — The re-plan stop or notice that follows a minors fix step states how many minors were fixed.

**GA-R-139** — A gate 2 minors fix step leaves gate 2 a notice when it would have been one without minors (GA-R-122).

**GA-R-191** — `ferrule stage replan <slug> approve` accepts a stage table that has at least one row but none at or after `from` when the run keeps at least one stage.

**GA-R-192** — Re-plan approve retires every stage card from `from` on that has no `commit=`, whatever its state, `inprogress` and `inreview` included.

**GA-R-193** — Re-plan approve re-logs every retired card's `spec-delta … added` line on the run card with `-- retired`, whether or not the new table adds a stage.

**GA-R-194** — A re-plan approve that retires cards without adding any logs `replan=approved` on the run card.

**GA-R-195** — The PR body re-rendered by re-plan approve lists no retired stage.

**GA-R-201** — A stop or notice that cites the run's issue names a Jira issue by its bare key.

**GA-R-202** — The size cap of plan.summary.md does not count its stage table.

**GA-R-203** — Once a run has a stage card, the PR body lists and counts every stage that has a card.

**GA-R-204** — The PR body names a stage that has no plan-summary row of its own by the title of its card.

**GA-R-206** — The PR body shows a stage as blocked only while a stage named in its `blocked-by` is not done, whether the blocker is written as `s<n>` or `<slug>.s<n>`.

**GA-R-291** — `ferrule gate approve <slug> gate2` refuses a plan in which a stage's number is not higher than the number of the stage above it in the stage table, changing nothing.

**GA-R-292** — `ferrule stage replan <slug> approve` refuses a stage table in which a stage's number is not higher than the number of the stage above it, changing nothing.

**GA-R-293** — The refusal of a plan with unordered stage numbers carries a hint that names the first stage whose number is not higher than the number of the stage above it.

**GA-R-294** — `ferrule gate next <slug> gate2 status=ready` refuses a plan in which a stage's number is not higher than the number of the stage above it in the stage table, logging nothing.

**GA-R-295** — `ferrule gate next <slug> replan status=ready` refuses a stage table in which a stage's number is not higher than the number of the stage above it, logging nothing.

**GA-R-296** — The hint of a re-plan refused for unordered stage numbers says to sort the rows of committed stages by number.

**GA-R-297** — The hint of a re-plan refused for unordered stage numbers says to leave out each row of a committed stage numbered `s<f>` or higher, where `s<f>` is the first stage the re-plan may replace.

## Stage tiers

**GA-R-069** — The planner proposes one tier per stage: own review, batched or skipped.

**GA-R-070** — The gate 2 stop lets the user change each stage's tier.

**GA-R-071** — A stage with host writes, persisted state or new public surface cannot take the skipped tier.

**GA-R-072** — A stage that changes the spec gets its own review, whatever its planned tier.

**GA-R-073** — A blocker found in a batch review gives the next stage its own review.

**GA-R-074** — A batch closes at 3 stages or 1,200 changed lines, whichever comes first.

**GA-R-075** — A batched stage commits and pushes when its checks pass, with no stop unless its implementer has open questions, which reach the user in one batch before the commit.

**GA-R-081** — A slice run takes its stages' tiers from its own plan.

**GA-R-086** — A batch is a run of consecutive batched stages. It closes before a stage of another tier.

**GA-R-087** — A batch open at the run's last code stage closes there.

**GA-R-088** — A skipped stage commits and pushes when its checks pass, with no stop and no review before gate 3, unless its implementer has open questions, which reach the user in one batch before the commit.

**GA-R-089** — A stage marked to stop at gate 2 takes the own tier.

**GA-R-093** — A board rebuilt from the draft PR gives each stage the tier and stop mark settled at gate 2.

**GA-R-124** — A stage's tier alone decides its review, whatever the brief's size.

**GA-R-131** — The stages guide directs a batched or skipped stage whose question answers come after its tier decision to run `ferrule stage tier` again before its commit.

**GA-R-199** — A board rebuilt from the draft PR gives each stage its full title, a title containing ` — ` included.

**GA-R-200** — A board rebuilt from the draft PR gives a done stage whose title contains ` — ` the commit its stage line names.

**GA-R-207** — `ferrule stage tier` reads the stage's changes in the run's worktree, which is the project root when the run's `worktree` field is empty.

## Checks

**GA-R-082** — Every stage runs the format check and its new tests.

**GA-R-083** — A review point runs the tests of the changed crates and clippy.

**GA-R-084** — Gate 3 runs the full gauntlet.

**GA-R-085** — The implementer does not run a suite the workflow's own checks already ran.

**GA-R-090** — `ferrule ci gauntlet` at the full level logs its pass or failure on the run card when the worktree holds no uncommitted change.

**GA-R-091** — A gauntlet step's `{crates}` argument runs at a review point as the crates the diff since the review point's base touches.

**GA-R-115** — A batched or skipped stage's checks also run the review-level steps, `{crates}` as the crates its own diff touches.

**GA-R-176** — `ferrule ci gauntlet --stage` runs each test the stage adds or rewrites with the test command `ferrule stage red` would pick for that test and the same timeout, all of one command's tests in one call, a batched call, when its `run` holds a repeat group or a join, else one call per test.

**GA-R-185** — A stage-check call that exits zero passes, even when its output matches its command's failure pattern, the regular expression of the command's `failed` key.

**GA-R-186** — A stage-check call with a failure pattern that exits non-zero reports as failed each test whose pattern, `{test}` replaced by the test's name without its prefix, escaped so it matches literally whatever the command's escaping setting, matches a line of the call's output.

**GA-R-187** — A stage-check call that fails with no test attributed reports every test of that call as failed.

**GA-R-188** — A failing stage-check call reports its failed tests as one `step=` value, `test:<name>` entries joined by commas, so a single failing test reads `step=test:<name>` as before.

**GA-R-189** — The first failing stage-check call ends the checks. The calls after it do not run.

**GA-R-190** — `ferrule ci gauntlet` at the push or the review level, when the level selects no configured step, passes with `steps=none` on its line, whether or not a stage's own tests ran.

## Stage questions

**GA-R-104** — The implementer asks its open questions in one batch before review.

**GA-R-105** — The implementer asks a question at once only when it is blocked.

**GA-R-106** — Items a reviewer raises for the user are relayed after the first review pass.

**GA-R-107** — A user's answer that changes code gets a recheck of that change only.

**GA-R-108** — A user's answer that changes no code triggers no review rerun.

## Stage stops

**GA-R-109** — A spec change with `origin=user` counts as kept.

**GA-R-110** — An item the user has settled does not reappear at a later stop.

**GA-R-111** — A `Confirm:` line that has been superseded does not reappear at a later stop.

**GA-R-112** — A stage stop is shown only when the user has a real decision to make. Otherwise the run continues.

**GA-R-113** — No stop is triggered by the number of lines a stage changed.

**GA-R-114** — A missing `glow` does not stop the run. Stops are shown as plain text instead.

## Design checks

**GA-R-162** — After the architect answers `ready`, a comprehension check runs before the architecture stop is shown.

**GA-R-163** — The comprehension check reads only the run's `spec-diff.md`, `architecture.md` and the loop's marked findings, and the project's `GLOSSARY.md`, with no project instruction file in its context.

**GA-R-145** — The comprehension check states in its own words what the change proposes and how the existing system works.

**GA-R-146** — The comprehension check reports a finding for each section it cannot paraphrase and each term the documents use without defining.

**GA-R-147** — After the architect answers `ready`, a zoom-out check runs before the architecture stop is shown.

**GA-R-148** — The zoom-out check reports a finding where the change is not needed, could be simpler, or is already covered by existing code or a dependency.

**GA-R-149** — Each zoom-out finding names what could be removed or reused.

**GA-R-150** — The zoom-out check may read the project's code.

**GA-R-151** — Neither design check changes any file but its own result file.

**GA-R-152** — The architecture stop shows every finding of the last check run and every finding marked `Needs user` in the loop in full, numbered per check as C<n> for comprehension and Z<n> for zoom-out, the marked ones after the last run's.

**GA-R-182** — The architecture stop shows, per check, how many times it ran in the loop, how many findings the architect fixed, and whether the cap of 3 runs was reached.

**GA-R-153** — The architecture stop names the file paths of the comprehension paraphrase and the zoom-out reasoning.

**GA-R-154** — The checks add no stop of their own: the architecture stop is shown once the automatic check runs of GA-R-177–GA-R-181 end.

**GA-R-177** — When a check run reports a finding, the architect is resumed with those findings before the architecture stop is shown, with no user action.

**GA-R-178** — The architect answers each passed-back finding as fixed or `Needs user`. A finding it names as neither counts as not fixed.

**GA-R-179** — A finding marked `Needs user` is never passed back again in the same loop and is shown at the architecture stop.

**GA-R-184** — A design check does not report a finding its loop has already marked `Needs user`.

**GA-R-180** — The checks run at most 3 times between a `ready` that follows the user's answer (or the architect's first `ready`) and the architecture stop.

**GA-R-181** — The architecture stop is shown once a check run reports no finding, or after the third run whatever its findings.

**GA-R-155** — A run whose architecture is skipped at gate 1 runs neither check (GA-R-118).

**GA-R-160** — A run whose brief is approved at gate 2's stop runs neither check (GA-R-123).

**GA-R-156** — Each time the architect answers `ready`, both checks run on the current `spec-diff.md` and `architecture.md`.

**GA-R-157** — A check that produces no result in the last run before the stop leaves the architecture stop shown as usual, with a line saying that check did not run.

**GA-R-158** — The combined early stop counts as the architecture stop for every design-check entry (GA-R-116, GA-R-126).

**GA-R-161** — An epic run's epic stop counts as the architecture stop for every design-check entry.

**GA-R-159** — A check that produced a result without findings is shown at the architecture stop with a line saying it found none.

**GA-R-164** — The `ferrule hook checker` help states that the guard refuses every Bash write except a rewrite of the run's `check-comprehension.md` or `check-zoom-out.md` (GA-R-151).

**GA-R-165** — Each check that produced a result logs one `design-check` event on the run card once the architecture stop it preceded is answered (GA-R-158, GA-R-161: the combined early stop and the epic stop count as that stop).

**GA-R-166** — An event's `findings` counts that check's findings the stop showed, marked ones included, and `changed` counts those a `change` answer at the stop names. Any other answer logs `changed=0`.

**GA-R-167** — A check that produced no result logs no `design-check` event (GA-R-157).

**GA-R-183** — Each check run followed by a pass-back logs, at the architect's next `ready`, one `design-check` event per check that produced a result, counting its findings and how many of them the architect fixed.

**GA-R-168** — `ferrule gate change <slug> <arch|epic> -- <answer>` logs the `design-check` events of the stop the `change` answer replies to.

**GA-R-169** — A confirmed abandon (RU-R-047) of a run waiting at the architecture stop logs that stop's `design-check` events with `changed=0` before archiving.

**GA-R-170** — `ferrule gate approve` at the architecture stop removes both check result files once it logs the stop's `design-check` events.

**GA-R-171** — `ferrule gate change` keeps both check result files after it logs the stop's `design-check` events.

**GA-R-172** — Each time the architect answers `ready`, both check result files are removed before the checks rerun (GA-R-156).

**GA-R-173** — `ferrule gate change` prints the relay of the `change` answer, which names the paths of the check result files present in the run directory.

**GA-R-174** — `ferrule gate ready <slug> <arch|epic>` removes both check result files of the run. An absent file is no error.

**GA-R-175** — `ferrule gate ready` refuses every run `ferrule gate change` refuses, for the same reason, and removes nothing.

**GA-R-236** — The architect guide and the zoom-out check state the deletion test: a module whose removal makes its complexity vanish is a pass-through.

**GA-R-237** — The architect guide and the zoom-out check treat an interface with one implementation as unproven and one with two as justified.

**GA-R-238** — For a major new interface, the architect offers the user two or three competing designs, and they are drafted only when the user accepts.

**GA-R-249** — Each model that `[design] models` lists drafts one competing design.

**GA-R-250** — Ferrule refuses a `[design] models` that does not list two or three different models.

**GA-R-251** — A new interface is major when it is public surface or has at least two callers or implementations, and the architect sees at least two workable shapes for it.

**GA-R-253** — The zoom-out check reports a pass-through module and an unproven interface as findings.

**GA-R-254** — The architect leaves out a pass-through module and an unproven interface, or records why the design needs it.

## Diagnosis

**GA-R-217** — A run whose goal is a bug fix gets a diagnosis before its brief, architecture and plan, unless the user says to skip it.

**GA-R-218** — A diagnosis names one command that fails on the symptom the user described and that the diagnoser has run.

**GA-R-219** — A diagnosis reduces the reproduction to the parts without which the bug no longer shows.

**GA-R-220** — The diagnoser writes 3 to 5 possible causes, each with a prediction that a test can refute, before it tests any of them.

**GA-R-221** — `diagnosis.md` states the cause and where the regression test belongs.

**GA-R-222** — The diagnosis is shown at the run's first stop and adds no stop of its own.

**GA-R-223** — A bug that the diagnoser cannot reproduce stops the run, shows what was tried and lets the user supply more information, continue without a reproduction or end the run.

**GA-R-224** — The diagnoser leaves the user's checkout unchanged.

**GA-R-225** — `diagnosis.md` holds no secret value.

**GA-R-248** — The run card of a bug fix records `diagnosis` as `reproduced`, `not-reproduced` or `skipped`.

## Prototypes

**GA-R-244** — The author and the architect may offer a small throwaway prototype as one option of a question, and it is built only when the user chooses it.

**GA-R-245** — A prototype is deleted once its question is answered.

**GA-R-246** — The answer to a prototype's question is recorded as a decision of the run.

**GA-R-252** — A prototype is small when it answers one question, starts with one command, adds no dependency to the project and has at most about 200 lines.

## Throwaway code

**GA-R-247** — The Write and Edit calls of the agent that diagnoses and builds prototypes are refused outside `.ferrule/scratch/` and a run's `diagnosis.md` and `question.md`.
