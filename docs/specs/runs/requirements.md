# Runs

## CI exemption

**RU-R-001** — `ferrule run cleanup` applies no CI check to a `/fe-request` run.

**RU-R-002** — `ferrule run cleanup` applies no CI check to a `/fe-feature` run that opened no PR and references no open issue.

**RU-R-012** — The metrics line of a run `ferrule run cleanup` archives without a CI check records `ci=-`.

**RU-R-078** — The metrics line of an epic run records `ci=-`, whether or not its card carries a `ci=` line.

## CI waiver

**RU-R-061** — `ferrule run cleanup` refuses a PR run whose card carries neither a `ci=` line nor a `ci-waived` line.

**RU-R-062** — `ferrule run cleanup` refuses a PR run whose last `ci=` line is non-zero and is followed by no `ci-waived` line.

**RU-R-063** — `ferrule run cleanup` of a PR run whose card carries no `ci=` line goes through once the card carries a `ci-waived` line.

**RU-R-064** — `ferrule run cleanup` of a PR run goes through when a `ci-waived` line follows its last non-zero `ci=` line.

**RU-R-065** — The metrics line of a run `ferrule run cleanup` archives on a `ci-waived` line with no `ci=` line records `ci=-`, as RU-R-012.

**RU-R-067** — The `no-ci` refusal of RU-R-061 ends in a hint that a `ci-waived` line, logged on the user's word only, lets cleanup through.

## Open issue refusal

**RU-R-003** — `ferrule run cleanup` refuses a `/fe-feature` run that opened no PR while its referenced issue is open.

**RU-R-004** — `ferrule run cleanup` refuses a `/fe-feature` run that opened no PR when its referenced issue's state cannot be read, with a hint that it goes through on the user's approval.

**RU-R-005** — Once the run's card carries an `issue-waived` line, `ferrule run cleanup` of a run RU-R-004 refused goes through without reading the issue's state.

## Issue reference

**RU-R-006** — A `/fe-feature` run started with an issue references that issue.

**RU-R-007** — A `/fe-feature` run that files its tracking issue references the filed issue.

**RU-R-082** — A heading in a Jira text reads as a Markdown heading of the same level.

**RU-R-083** — A link preview in a Jira text that leads to an issue on the same Jira site reads as that issue's key.

**RU-R-084** — Any other link preview in a Jira text reads as its URL.

**RU-R-085** — A hand-written issue without an "Original request" block gives its whole text as the original request.

**RU-R-086** — The brief read from an issue holds nothing from its "Original request" block.

**RU-R-087** — A run rebuilt from its issue takes nothing from the issue's "Original request" block.

**RU-R-088** — A run takes a brief from its issue only when ferrule wrote the issue.

**RU-R-089** — The "Original request" block of an issue reads to its own closing tag, past the blocks inside it.

**RU-R-090** — A run rebuilt from its issue keeps the scenarios whose IDs stand without bold marks.

## Closing notice

**RU-R-008** — The closing notice of a run without a PR that references an issue reads `Done · <slug> · issue #<n> · cleaned up · archived`, with `issue <key>` in place of `issue #<n>` for a Jira issue.

**RU-R-009** — The closing notice of a run without a PR that references no issue reads `Done · <slug> · cleaned up · archived`.

**RU-R-066** — The closing notice of a PR run archived on a `ci-waived` line reads `Done · <slug> · PR #<pr> ready · CI waived · cleaned up · archived`.

## Epic milestones

**RU-R-013** — On GitHub, an epic run files one milestone titled as the epic, and no epic issue.

**RU-R-014** — The milestone description holds the epic's brief and skeleton architecture.

**RU-R-015** — The milestone description lists no slices. The issues in the milestone are its slices.

**RU-R-016** — Every slice issue is filed in its epic's milestone.

**RU-R-017** — A run started on an issue in any milestone is a slice run of that milestone, except as RU-E-003 states.

**RU-R-018** — A slice run's context holds its milestone's description.

**RU-R-019** — An epic run started on an existing issue (RU-R-006) closes that issue with a comment linking the milestone and leaves its title and body unchanged, so RU-R-003 does not refuse its cleanup.

**RU-R-020** — A spec change kept by a slice run updates the milestone description in place.

**RU-R-021** — The milestone description ends in a changelog section with one compact entry per kept change or split-off: UTC timestamp, author, decision and a summary of the applied change.

**RU-R-079** — On a tracker without milestones, an issue whose "Part of epic" line names an issue number or a Jira key starts a slice run of that epic.

**RU-R-080** — The "Part of epic" line that ferrule writes names a numbered epic as `#<n>`.

**RU-R-081** — The "Part of epic" line that ferrule writes names a Jira epic by its bare key.

## Issue metadata

**RU-R-022** — On a tracker with milestones, an issue ferrule files carries no line or title prefix stating its epic, its slice position or what it depends on.

**RU-R-023** — A slice that depends on another slice is filed with a `blocked by` relationship to that slice's issue.

**RU-R-024** — An issue ferrule files carries one label `area:<directory>` for each spec area it affects, `<directory>` being the area's directory under `docs/specs/`.

**RU-R-025** — A split-off issue has the issue it came from as its `parent` relationship, except as RU-E-017 states, and carries no `Split from` line.

**RU-R-026** — A split-off issue of a slice run is filed in that slice's milestone.

**RU-R-027** — A follow-up issue has a `relates to` relationship to the issue it came from and carries no `Found in` line.

**RU-R-028** — A follow-up of a slice run is filed in the run's milestone when its context fits that milestone.

**RU-R-039** — A follow-up of a slice run whose context does not fit the run's milestone is filed in another open milestone whose context fits it.

**RU-R-040** — A follow-up of a slice run whose context fits no open milestone is filed in no milestone.

**RU-R-029** — The gate 4 stop shows the milestone proposed for each follow-up, or that it has none.

**RU-R-030** — A rerun after a failed milestone, label or relationship write performs only the missing writes.

**RU-R-036** — A kept spec change that adds an area to the run's brief adds that area's label to the run's issue and removes none.

**RU-R-041** — A label ferrule creates in the repository gets a random color.

**RU-R-042** — A label the repository already has is left as it is.

**RU-R-037** — A rerun of an epic filing adopts an open milestone of the same title.

## Blocked slices

**RU-R-032** — A slice run starting on an issue with an open `blocked by` issue first asks the user, naming each open blocker.

**RU-R-033** — A slice run on a blocked issue starts only after the user approves.

**RU-R-034** — The user's approval to start a blocked slice is recorded on the run's card.

**RU-R-038** — Resuming a run whose blocked start the user approved does not ask again.

## Documentation

**RU-R-010** — The cleanup guide states the CI exemptions of RU-R-001 and RU-R-002 beside the epic's.

**RU-R-011** — The `ferrule run cleanup` help states the CI exemptions of RU-R-001 and RU-R-002 and the refusals of RU-R-003 and RU-R-004.

**RU-R-031** — The epic guide states that a GitHub epic is a milestone and that slices are the issues in it.

**RU-R-035** — The epic guide's closing notice of an epic filed as a milestone reads `Epic · <slug> · milestone #<m> · slices #a, #b, … filed · start with /fe-feature on #a`.

**RU-R-058** — The feature guide names the abandon command for a run the user gives up: without its confirm option first, with it only on the user's word.

**RU-R-068** — The gate 4 guide states that when `ferrule ci wait` still answers `no-checks` after retries, the workflow tells the user and logs `ci-waived` only on the user's word.

**RU-R-112** — The gate 4 guide states that the workflow runs `ferrule ci wait` again after `reason=running`.

**RU-R-113** — The gate 4 guide states that the workflow moves no stage card after `reason=running`.

**RU-R-114** — The gate 4 guide states that when the checks still run after the second wait, the workflow tells the user and logs `ci-waived` only on the user's word.

**RU-R-070** — The `ferrule run cleanup` help states the CI refusals of RU-R-061 and RU-R-062 and the waivers of RU-R-063 and RU-R-064.

**RU-R-071** — The `ferrule run metrics` help names every case in which the metrics line records `ci=-`: an epic run (RU-R-078), the runs of RU-R-012, an abandoned run (RU-R-055) and a run waived with no `ci=` line (RU-R-065).

## Preflight

**RU-R-072** — The run's preflight checks that `gh` is logged in and reports the viewer.

## Live check

**RU-R-043** — `ferrule run live-check <slug> start` opens the run's live check.

**RU-R-044** — `ferrule run live-check <slug> end` closes the run's live check.

**RU-R-073** — The live check runs at the end of the run, after the last code stage is committed and pushed and before the branch review of gate 3.

## Abandon

**RU-R-045** — A ferrule abandon command, run without its confirm option, changes nothing.

**RU-R-046** — The abandon command, run without its confirm option, lists the run's uncommitted changes, its unpushed commits, the PR it would close, the remote branch it would delete, the local branch it would delete and the worktree it would remove.

**RU-R-047** — With its confirm option, the abandon command archives the run's cards as abandoned.

**RU-R-048** — With its confirm option, the abandon command removes the run's worktree when one exists.

**RU-R-049** — With its confirm option, the abandon command deletes the run's local branch.

**RU-R-050** — With its confirm option, the abandon command comments on the run's PR that the run was abandoned, then closes it.

**RU-R-051** — With its confirm option, the abandon command deletes the run's remote branch.

**RU-R-052** — The abandon command leaves the run's issue open and unchanged.

**RU-R-053** — The abandon command works on a run whose worktree is gone.

**RU-R-054** — The abandon command's help states that its confirm option is given only on the user's word.

**RU-R-055** — The metrics line of an abandoned run records `ci=-`, as RU-R-012 does for a cleanup without a CI check.

**RU-R-056** — The closing notice of a confirmed abandon of a run that references an issue reads `Abandoned · <slug> · issue #<n> open · archived`, with `issue <key>` in place of `issue #<n>` for a Jira issue.

**RU-R-057** — The closing notice of a confirmed abandon of a run that references no issue reads `Abandoned · <slug> · archived`.

**RU-R-059** — Each `uncommitted` line of the abandon command's plan names its file by the plain path, without git's quotes or escapes.

**RU-R-060** — The abandon command's plan lists a staged rename as one `uncommitted` line naming the new path.

## Metrics

**RU-R-074** — A run's metrics record its review-pass counts, one per review kind: plan, stage, batch, branch.

**RU-R-075** — A run's metrics record the time spent per run phase: brief, architecture, plan, stages, branch review, PR.

**RU-R-076** — The metrics line records the run's kind, `kind=<plain|epic|slice|request>`, in place of `lane=`.

**RU-R-077** — `ferrule run metrics` reports, per check, the number of checks run and the totals of findings, changed and fixed.

## Host failures

**RU-R-091** — A command that answers `reason=host` when GitHub fails answers `reason=not-found` instead when GitHub says that the issue or PR does not exist.

**RU-R-092** — A command that fails on a local step, such as writing a run file or starting the checks that `ferrule pr push` runs before it pushes, never answers `reason=host`.

**RU-R-093** — A command that cannot write a file of the run's directory ends with an internal error (exit 4) that names the file.

**RU-R-094** — When the checks that `ferrule pr push` runs before it pushes cannot run because of a local error, it ends with an internal error (exit 4) that names the checks.

**RU-R-106** — The hint of a `reason=host` answer says that the host did not answer only when no answer came.

**RU-R-107** — When the host did answer, the hint of a `reason=host` answer says that the host refused the request or sent an unreadable answer.

**RU-R-108** — `ferrule run rebuild` answers a failed host call with the same reason as every other command, such as `reason=credentials` when the credentials are missing, except that a missing PR, branch or issue keeps its own reason.

**RU-R-109** — When the PR's checks are still running after `ci_wait`, the longest wait set in `ferrule.toml`, `ferrule ci wait` answers `ci=refused reason=running waited=<n>s` and exits with code 1.

**RU-R-110** — The hint of `reason=running` says that the checks are still running and names two fixes: run `ferrule ci wait <slug>` again, or raise `ci_wait` in `ferrule.toml`.

**RU-R-111** — A `ferrule ci wait` that answers `reason=running` logs no `ci=` line.

## Retrospective

**RU-R-095** — `/fe-retro` reads the archived runs of the project with their metrics and prints proposed changes, each with the runs it rests on.

**RU-R-096** — `/fe-retro` proposes changes only to the project's own files: its format, lint, test and CI checks, `AGENTS.md` and its guide overrides.

**RU-R-097** — `/fe-retro` proposes an automated check instead of a new rule wherever a check can catch the mistake.

**RU-R-098** — After printing, `/fe-retro` asks for each proposal whether to create an issue, drop it or start a run for it right away.

**RU-R-099** — `/fe-retro` changes no project file itself.

**RU-R-104** — The `/fe-retro` proposals that the user starts right away go into one run together.

**RU-R-105** — `/fe-retro` reads the newest 10 archived runs, `/fe-request` runs aside, unless the user names another number.

## Scratch checkout

**RU-R-100** — `ferrule run scratch <slug>` adds a checkout of the main branch, on no branch, in `.ferrule/scratch/<slug>/`.

**RU-R-101** — `ferrule run scratch <slug> --remove` deletes the run's scratch checkout with everything in it.

**RU-R-102** — `ferrule run cleanup` deletes the run's scratch checkout.

**RU-R-103** — A confirmed `ferrule run abandon` deletes the run's scratch checkout.
