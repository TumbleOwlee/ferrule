# Runs — edge cases

## Unpushed work

**RU-E-001** — A run without a PR still gets the uncommitted-changes and unpushed-commits refusals. The CI exemption does not cover unpushed work.

## Issue waiver

**RU-E-002** — A run whose card carries an `issue-waived` line is archived without reading its issue's state, even while the issue is open.

## CI waiver

**RU-E-033** — A `ci=` line logged after a `ci-waived` line voids that waiver: a non-zero one refuses cleanup again until a new `ci-waived` line follows it.

## Request runs

**RU-E-003** — A run started with `ferrule run init --request` is a `/fe-request` run even when its `--issue` is a slice of an epic. It is not a slice run.

## Issue reference

**RU-E-043** — An issue without an "Original request" block gives no original request when it has numbered scenario items or a "## Spec (rev" heading, because ferrule wrote it.

**RU-E-044** — An issue that ferrule wrote without scenarios and without an "Original request" block gives its whole text as the original request, because nothing marks it as ferrule's own.

**RU-E-045** — For its brief, an issue counts as written by ferrule when it has an "Original request" block, numbered scenario items, a "## Spec (rev" heading or a first line that starts with "**Status** ".

**RU-E-046** — An "Original request" block whose tags do not pair up reads to its last closing tag, or to the end of the text without one.

**RU-E-047** — A list item after a scenario item without bold marks is read as one of its steps, because Jira drops the indent.

## Epic milestones

**RU-E-004** — An issue in a milestone not made by ferrule, such as a release milestone, runs as a slice with that milestone's description as its only epic context.

**RU-E-005** — Two concurrent slice runs can overwrite each other's milestone description update. ferrule re-reads the description just before writing and the remaining window is accepted.

**RU-E-006** — Filing an epic whose title matches a closed milestone is refused and names that milestone.

**RU-E-007** — On a tracker with milestones, an issue carrying only the old `Part of epic` line and no milestone runs as a plain run.

**RU-E-008** — Ferrule never closes a milestone. The user closes it.

**RU-E-010** — A milestone description write GitHub rejects stops the filing, names GitHub's message and the text's length, and cuts nothing.

**RU-E-011** — A kept change whose old text is no longer in the milestone description is refused and leaves the description unchanged.

**RU-E-012** — A slice filing adopts an open issue of the same title only when that issue is already in the epic's milestone.

**RU-E-034** — A comment post on a slice run in a milestone without a milestone change file is refused, names the missing file and posts nothing.

**RU-E-041** — A "Part of epic" line with a Jira key is also read without the bold marks, which ferrule does not get back from Jira.

**RU-E-042** — A "Part of epic" line whose link preview leads to another Jira site names no epic, and the run starts as a plain run.

## Issue metadata

**RU-E-014** — An area outside the specs table gets no label and the filing continues.

**RU-E-015** — A follow-up whose draft names a milestone that is closed or absent at filing is refused, names that milestone and files nothing.

**RU-E-016** — A follow-up of a run that is not a slice run is filed in no milestone, whatever its draft names.

**RU-E-017** — A split-off that adopts an open issue already holding another parent keeps that parent.

## Blocked slices

**RU-E-009** — A blocker whose state cannot be read counts as open for RU-R-032.

**RU-E-013** — A run start that cannot read an issue's blockers at all is refused and starts no run.

## Preflight

**RU-E-035** — On GitHub, a preflight that finds `gh` not logged in stops the run before any work, naming the login command.

**RU-E-036** — On GitHub, a preflight that cannot tell whether `gh` is logged in stops the run before any work, naming the failure.

**RU-E-037** — A repository not hosted on GitHub gets no `gh` preflight check.

## Live check

**RU-E-018** — `ferrule board set` refuses the field naming the live-check repository.

**RU-E-019** — `ferrule run live-check <slug> start` refuses a run with no repository named at gate 2.

**RU-E-038** — `ferrule run live-check <slug> start` refuses while a code stage of the run has no logged commit.

## Abandon

**RU-E-020** — The abandon command skips the PR or remote branch step when the run has none, and lists nothing for it.

**RU-E-021** — A rerun after a failed abandon step performs only the steps still missing.

**RU-E-022** — An open referenced issue does not refuse the abandon command, unlike RU-R-003 for cleanup.

**RU-E-023** — The abandon command refuses a run whose PR is merged, changing nothing, with a hint naming `ferrule run cleanup`.

**RU-E-024** — The abandon command refuses an epic's parent run, changing nothing.

**RU-E-025** — The abandon command abandons an epic's slice run as it does any other run.

**RU-E-026** — The abandon command on a run already fully abandoned reports so, changes nothing and succeeds.

**RU-E-027** — The abandon command refuses a run whose PR state cannot be read, changing nothing.

**RU-E-028** — The abandon command refuses a run whose remote branch cannot be looked up, changing nothing.

**RU-E-029** — The abandon command refuses a run that has no card and no abandoned archive, changing nothing.

**RU-E-030** — The abandon command's plan lists a path holding a line break or other control character in git's quoted form, so each change stays one line.

**RU-E-031** — The abandon command's plan lists an untracked directory as one `uncommitted <dir>/` line, not one line per file in it.

**RU-E-032** — The abandon command's plan lists a move the index does not hold as two `uncommitted` lines, the old path and the new path.

## Metrics

**RU-E-039** — A stage or batch review's open line whose count equals the previous open line of the same scope and stage, with no review-cycle event between, counts as one pass with it.

**RU-E-040** — Metrics over runs with no `design-check` event report zero totals for both checks.

## Host failures

**RU-E-048** — `ferrule run rebuild` answers `reason=no-pr` for a missing GitHub PR, not `reason=not-found`.

**RU-E-049** — `ferrule run rebuild` answers `reason=no-issue` for a missing GitHub issue, not `reason=not-found`.

**RU-E-050** — A command that answers `reason=host` when GitHub, Jira or Bitbucket fails also answers it when `gh` or `curl`, the program that reaches the host, cannot start.

**RU-E-051** — When `ferrule pr feedback reply` cannot mark a posted reply in the feedback file, it prints the `pr=` line before it ends with exit 4.

**RU-E-052** — The `pr=` line of a `ferrule pr feedback reply` that stops part way counts as `fixed` and `declined` only the threads whose reply is done.

**RU-E-053** — The `pr=` line of a `ferrule pr feedback reply` that stops part way counts as `open` every thread of the file that is not counted as `fixed`.

**RU-E-059** — When `ci_wait` is over and the host has listed no check, `ferrule ci wait` answers `reason=host` with the hint that the host did not answer.

## Shortened PR body

**RU-E-058** — A run that `ferrule run rebuild` restores from a PR with a shortened architecture section gets the shortened section.

## Retrospective

**RU-E-054** — In a project without archived runs, `/fe-retro` says so and proposes nothing.

**RU-E-057** — A started proposal that changes `.ferrule/ferrule.toml` asks the user to make that edit, because no agent may write the file.

## Scratch checkout

**RU-E-055** — `ferrule run scratch <slug>` keeps a scratch checkout that already exists and prints its path.

**RU-E-056** — `ferrule run scratch <slug> --remove` succeeds when there is no scratch checkout.
