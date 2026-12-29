# Gates — edge cases

## Guide rules

**GA-E-001** — The `fe-review` skill cites the reviewer guide, because its inline review acts as the reviewer.

**GA-E-002** — A project override of a section holding shared text changes that section in the overridden guide only.

**GA-E-003** — A project's existing `.ferrule/guide/decisions.md` is listed as a project topic.

**GA-E-004** — An installed agent file takes no run placeholder and no done tag from shared text.

**GA-E-057** — A guide that names the run's worktree shows the project root when the run's `worktree` field is empty.

**GA-E-058** — A guide that names the run's worktree shows `.ferrule/worktrees/<slug>` below the project root when the run has no `worktree` field, a run without a card included.

**GA-E-067** — In a table, the word limit of GA-R-255 applies to each cell and not to the row.

**GA-E-068** — The word limit of GA-R-255 does not apply to code blocks.

## Step checks

**GA-E-069** — A run started before the update never gets the refusal of GA-R-257.

**GA-E-070** — GA-R-272 does not apply to a project whose `ferrule.toml` names no gauntlet step.

**GA-E-071** — GA-R-267 does not apply to the run's last stage when its stop decision is `stop=1`, an open question of the review, because gate 4's stop asks that question.

**GA-E-072** — The spec sync of GA-R-273 does not apply to a run without a `spec-diff.md`.

**GA-E-073** — A run that `ferrule run rebuild` restored from its issue and PR, after its cards were lost, never gets the refusal of GA-R-257.

**GA-E-074** — The architecture axis of GA-R-270 is not needed in a run without an `architecture.md`.

**GA-E-075** — The smells axis of GA-R-270 is needed only for a branch review.

**GA-E-076** — A stage without a `commit=` line gets the refusal `reason=commit` of today and not one of GA-R-264 to GA-R-268.

**GA-E-077** — For a stage that a re-plan replaced, GA-R-265 and GA-R-268 read only the `review=` lines since that re-plan started.

**GA-E-078** — A run that never gets the refusal of GA-R-257 takes a stage status line without `reviewed=`. Its `review=` line names the lowest stage that is not `done`.

**GA-E-079** — Two `split=noted` lines with the same text count as one in GA-R-286.

## Plan gate

**GA-E-005** — `ferrule gate approve <slug> gate2 --live-repo` refuses a value that is not `<owner>/<name>`.

**GA-E-049** — Re-plan approve refuses, with `reason=no-stages` and a hint naming `ferrule run abandon`, a stage table that leaves the run with no stage, changing nothing.

**GA-E-050** — A re-plan asked at gate 4 whose stage table adds no stage is approved and retires no card.

**GA-E-051** — Re-plan approve refuses, with `reason=no-stages` and a hint naming the `## Shared` stage table, a plan.md whose stage table is missing or has no row while the run keeps a stage, changing nothing.

**GA-E-052** — Once a run has a stage card, the PR body lists and counts no plan-summary stage without a card, so a stage a pending re-plan adds shows only after re-plan approve.

**GA-E-054** — The PR body shows a stage as blocked while its `blocked-by` names a stage that has no card, as `ferrule board move` refuses to start it.

**GA-E-080** — Ferrule accepts gaps between the stage numbers of a plan.

**GA-E-081** — A run whose unordered stage numbers were approved before ferrule refused them keeps its order by number, so its next, first open and last stage can differ from the plan.

**GA-E-082** — `ferrule gate next <slug> gate2|replan status=ready` does not refuse a missing plan.md or one without a stage table, which the approval refuses.

## Stage tiers

**GA-E-006** — A stage of a plan written without tiers gets its own review.

**GA-E-007** — A run resumed mid-batch keeps the batch's committed stages in its review point.

**GA-E-008** — A stage promoted by a spec change closes the open batch, and one review covers the batch's stages and the promoted stage.

**GA-E-009** — On a project whose gauntlet steps name no level, a push and a review point run none of them and say so with `steps=none` or `checks=none`, and gate 3 runs them all.

**GA-E-012** — The stage that lands the brief's spec text does not count as changing the spec, so it keeps its planned tier.

**GA-E-013** — A stage that takes its batch to 1,200 changed lines or more is the last stage its batch's review covers.

**GA-E-014** — A plan whose stage names a risk word that is none of `host-writes`, `persisted-state` and `public-surface` is refused at gate 2 on any tier, naming the stage and the word, and nothing is written.

**GA-E-015** — A draft PR stage line that names no tier rebuilds that stage with the own tier.

**GA-E-053** — A board rebuilt from the draft PR reads only the last commit or status word of a stage line as the stage's status, so a title that ends in such text keeps it.

## Checks

**GA-E-010** — A stage's checks run no new tests of a test command that declares no test detection. The push-level steps still run.

**GA-E-011** — A `{crates}` argument runs as the whole workspace at a push without a stage, at gate 3 and when the diff touches no crate, and is dropped on a project whose stack is not Rust.

**GA-E-019** — A stage whose diff touches no crate runs no review-level steps at its checks.

**GA-E-020** — A stage change that breaks only a dependent crate's tests is caught at the review point or gate 3, not at the stage's checks.

**GA-E-040** — A call the stage checks run that exceeds the test command's timeout ends the checks with `gauntlet=fail step=test:<name>[,test:<name>…] reason=timeout`, naming every test of that call.

**GA-E-046** — A batched test whose name the runner's filter matches no test of passes the stage checks when the call exits zero.

**GA-E-047** — A failing test whose name holds a comma reads ambiguously in the fail line's `step=` value, which joins names by commas.

**GA-E-048** — A batched call whose command line exceeds the system's argument-length limit fails the stage checks naming every test of that call. The checks never split it.

## Review rules

**GA-E-016** — A clean review reporting `minors=0` routes straight to its stop, with no fix step.

**GA-E-017** — A stop or auto-continue notice states no minors fixed when a stop was already logged after the newest review.

**GA-E-026** — A plan or re-plan review reporting `findings` with `count=0` ends the review with no revise round.

## Stage stops

**GA-E-018** — A stage marked to stop at gate 2 stops after its review even when the user has no decision to make.

## Early stops

**GA-E-021** — A `lane` value already on a saved card is ignored.

**GA-E-022** — A `gate3` date already on a saved card is ignored.

**GA-E-023** — `ferrule gate approve <slug> delta` is a usage error (exit 2).

**GA-E-024** — An `approved=delta` or `stop kind=approval gate=delta` line already on a saved card imports and reads without error.

**GA-E-025** — `ferrule prompt render <slug> delta` is a usage error (exit 2).

## Design checks

**GA-E-027** — On a Claude Code release older than 2.1.271 the comprehension check runs with the project's instruction files in its context, since such a release ignores the setting that leaves them out.

**GA-E-028** — In a run without `spec-diff.md` (a non-behavior change), the comprehension check reads `architecture.md`, the loop's marked findings and the project's `GLOSSARY.md`.

**GA-E-029** — A check result written for other revisions of `spec-diff.md` or `architecture.md` than the current ones counts as no result.

**GA-E-030** — `changed` counts only findings named in a `change` answer, so a finding that changed the user's thinking without one is not counted.

**GA-E-031** — A `change` answer that names no finding logs `changed=0` for both checks.

**GA-E-032** — A stop shown again before it was answered (a held run resumed) logs `design-check` events only for its last showing.

**GA-E-033** — A finding ID named in a `change` answer that the stop did not show is not counted in `changed`.

**GA-E-034** — A finding ID named in a `change` answer counts whatever its letter case: `c2` names C2.

**GA-E-035** — A finding ID counts only as a whole word of the `change` answer: `C2,` and `(C2)` name C2, `C20` and `C2a` do not.

**GA-E-036** — A finding named more than once in one `change` answer counts once in `changed`.

**GA-E-037** — `ferrule gate change` on a run whose `arch` field already holds a value is refused and logs no `design-check` event.

**GA-E-038** — A repeated `ferrule gate approve` of an architecture stop already approved logs no `design-check` event.

**GA-E-039** — A check result whose `design-check` event a `change` answer has logged logs no further event when the stop is answered again before the result is replaced (GA-R-171, GA-R-165).

**GA-E-041** — A check that produces no result in a check run counts as reporting no finding in that run.

**GA-E-045** — A check that produces no result in a check run is not respawned before that run ends.

**GA-E-042** — A confirmed abandon while a pass-back awaits the architect's `ready` logs that run's events as the stop's, with `changed=0`, and no round event.

**GA-E-043** — A finding ID in the architect's answer that the passed-back run did not report counts neither as fixed nor as marked.

**GA-E-044** — A finding ID the architect names both fixed and `Needs user` counts as marked only.

**GA-E-055** — When `ferrule gate ready` cannot update a design check's result file or the run's `check-loop.md`, it logs no `design-check` event, so a rerun logs each event once.

**GA-E-056** — When `ferrule gate change` cannot update a design check's result file, it does not log that check's `design-check` event, so a rerun logs the event once.

**GA-E-064** — A competing design whose model is unavailable is left out, and the comparison says so.

## Diagnosis

**GA-E-059** — `/fe-request` runs no diagnosis. Its issue describes the symptom, and the `/fe-feature` run that takes the issue diagnoses it.

**GA-E-060** — A bug that shows only sometimes counts as reproduced when the command repeats the trigger until it fails reliably.

**GA-E-061** — When no test can reach the bug the way it occurs, `diagnosis.md` says so instead of naming a place for the regression test.

## Prototypes

**GA-E-062** — A question that only a large prototype could settle gets no prototype offer.

**GA-E-065** — A prototype that outgrows the limits of GA-R-252 is given up, and its question is asked again without the prototype option.

## Throwaway code

**GA-E-063** — The limit of GA-R-247 does not cover shell commands. The agent's guide alone keeps those out of the user's checkout.

## Branch review

**GA-E-066** — `/fe-review` names a smell that needs restructuring to the developer as a proposed follow-up and files no issue for it.
