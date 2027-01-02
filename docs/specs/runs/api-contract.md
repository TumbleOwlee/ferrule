# Runs — API contract

## ferrule run init flags

- `--request` — records the run as a `/fe-request` run (RU-R-001)
- `--start-blocked` — starts a slice run on an issue with open blockers, on the user's approval (RU-R-033)

## ferrule run init output

- `init=done slug=<slug> kind=slice milestone=<n> slice=<k>` — the issue is in milestone `<n>`, at rank `<k>` by issue number (RU-R-017)
- `init=done slug=<slug> kind=slice epic=<n or key>` — on a tracker without milestones, the issue names epic `<n or key>` (RU-R-079)

## ferrule run init refusals

- `init=refused reason=blocked issue=<n> blockers=<list> [unreadable=<k>] hint=<fix>` — no card is created (RU-R-032)

## ferrule run cleanup output

- `cleanup=done archive=<id> issue=<n>` — the run references issue `<n>` (RU-R-008)

## ferrule run cleanup refusals

- `cleanup=refused reason=issue-open issue=<n> hint=<fix>` (RU-R-003)
- `cleanup=refused reason=issue-unreadable issue=<n> detail="<host error>" hint=on the user's word only: ferrule board log <slug> issue-waived -- <why>` (RU-R-004)
- `cleanup=refused reason=no-ci hint=record CI first: ferrule ci wait <slug>; on the user's word only: ferrule board log <slug> ci-waived -- <why>` (RU-R-061, RU-R-067)

## ferrule run preflight

- `preflight=ok gh=<login>` (RU-R-072)
- `preflight=ok gh=skipped host=<host>` (RU-E-037)
- `preflight=refused reason=gh-login hint=run gh auth login, then start again` — exit 1 on refused (RU-E-035)
- `preflight=refused reason=gh-unknown detail="<error>" hint=<fix>` — exit 1 on refused (RU-E-036)

## ferrule run live-check

- `ferrule run live-check <slug> start|end` — both take the run's slug. `start` refuses with `reason=no-repo` (RU-R-043, RU-R-044, RU-E-019)
- `start` also refuses with `live-check=refused reason=open-stage stage=s<n> hint=<fix>`, naming the first stage with no logged commit (RU-E-038)

## ferrule run abandon

- `ferrule run abandon <slug> [--confirm]` (RU-R-045–RU-R-054)

## ferrule run abandon output

- `abandon=plan` followed by one line per effect: `uncommitted <path>`, `unpushed <sha> <subject>`, `close-pr <n>`, `delete-remote-branch <branch>`, `delete-branch <branch>`, `remove-worktree <path>`, then `hint=on the user's word only: ferrule run abandon <slug> --confirm` (RU-R-045, RU-R-046, RU-E-020, RU-R-059, RU-R-060, RU-E-030, RU-E-031, RU-E-032). The scratch checkout that `--confirm` deletes is not listed (RU-R-103)
- `abandon=done archive=<id>`, with ` issue=<n>` when the run references an issue and ` resumed` when an earlier abandon archived the run (RU-R-047, RU-R-056, RU-E-021)
- `abandon=already archive=<id>` — the run is fully abandoned, exit 0 (RU-E-026)

## ferrule run abandon refusals

- `abandon=refused reason=card` (RU-E-029), `reason=merged pr=<n> hint=…ferrule run cleanup…` (RU-E-023), `reason=epic` (RU-E-024), `reason=pr-unreadable detail="<host error>"` (RU-E-027), `reason=remote-unreadable branch=<branch>` (RU-E-028)
- `abandon=refused reason=close-pr-failed`, `reason=remote-delete-failed`, `reason=worktree-remove-failed`, `reason=branch-delete-failed`, each with ` detail="<error>"`. A rerun performs only the steps still missing (RU-E-021)

## ferrule run metrics output

- One line, fields separated by single spaces in this order: `<slug>`, `start=`, `end=`, `first-red=`, `stages=`, `stops=`, `question=`, `approval=`, `stage=`, `blocked=`, `replans=`, `overturned=`, `reads=`, `comprehension=`, `zoom-out=`, `kind=`, `reviews=`, `time=`, `ci=`
- `<slug>` — the run's slug
- `start=<t>` — the time of the run's first logged event
- `end=<t>` — the time the line was recorded
- `first-red=<t|->` — the time of the run's first `test-red` event, `-` without one
- `stages=<n>` — the run's stage cards
- `stops=<n>` — the `stop kind=` events on the run card
- `question=<n>` — the `stop kind=question` events
- `approval=<n>` — the `stop kind=approval` events
- `stage=<n>` — the `stop kind=stage` events
- `blocked=<n>` — the `stop kind=blocked` events
- `replans=<n>` — the `replan from=` events
- `overturned=<n>` — the sum of `count=` over the `overturned` events
- `reads=<n>` — the `read path=` events
- `comprehension=<checks>/<findings>/<changed>/<fixed>` — the `design-check scope=comprehension` events, stop and round events counted as checks, findings, changed and fixed summed, zeros without one (RU-R-077, RU-E-040)
- `zoom-out=<checks>/<findings>/<changed>/<fixed>` — the `design-check scope=zoom-out` events, stop and round events counted as checks, findings, changed and fixed summed, zeros without one (RU-R-077, RU-E-040)
- `kind=<plain|epic|slice|request>` — the run's kind, `plain` when the card has none, in place of `lane=` (RU-R-076)
- `reviews=plan:<n>,stage:<n>,batch:<n>,branch:<n>` — review passes per kind (RU-R-074)
- `time=brief:<m>,arch:<m>,plan:<m>,stages:<m>,branch:<m>,pr:<m>` — whole minutes per phase, `-` for a phase the run did not have (RU-R-075)
- `ci=<0|waived|->` — the last field: `0` for green CI, `waived`, or `-` in the cases of RU-R-012, RU-R-055, RU-R-065 and RU-R-078

## Card fields

- `named-issue` — the issue `ferrule run init --issue` named. Set only by ferrule, `ferrule board set` refuses it (RU-R-006)
- `kind=request` — a `/fe-request` run, set by `ferrule run init --request` (RU-R-001)
- `milestone` — the number of the run's milestone. Set only by ferrule (RU-R-016)
- `slice` — a slice run's rank in its milestone. Set only by ferrule (RU-R-017)
- `live-repo` — the repository named at gate 2. Set only by ferrule, `ferrule board set` refuses a value (GA-R-062, RU-E-018)
- `plan-stop: yes` — set by `ferrule gate approve <slug> arch --plan-stop`. Only ferrule sets it (GA-R-129)
- `diagnosis` — `reproduced`, `not-reproduced` or `skipped` on the run card of a bug fix (GA-R-248)
- `steps: checked`, set by `ferrule run init`. Only ferrule sets it, `ferrule board set` refuses a value and an empty value (GA-R-290). A run without it never gets a step refusal (GA-R-257, GA-E-069, GA-E-073)

## Card events

- `issue-waived` — run-card event with a required reason (RU-R-005)
- `ci-waived` — run-card event with a required reason (RU-R-063, RU-R-064)
- `blocked-start` — run-card event naming the open blockers the user approved starting with (RU-R-034)
- `live-check=open` and `live-check=closed` — run-card events only ferrule logs (RU-R-043, RU-R-044)
- `abandoned` — run-card event only ferrule logs (RU-R-047)
- `approved=<gate>` — run-card event logged by `ferrule gate approve` (RU-R-075)

## ferrule issue post output

- `milestone=<n> action=created|adopted|edited|recorded` — an epic filed on GitHub (RU-R-013)
- `milestone=<n> action=edited|recorded` — printed after `issue=<n> action=commented|recorded` by a comment post on a slice run in milestone `<n>`: `edited` the kept change was applied, `recorded` its changelog entry was already there (RU-R-020)

## ferrule issue post refusals

- `post=refused reason=milestone-closed milestone=<n> hint=<fix>` (RU-E-006, RU-E-015)
- `post=refused reason=milestone-stale hint=<fix>` (RU-E-011)
- `post=refused reason=bad-dependency value=<text> hint=<fix>`
- `post=refused reason=rejected length=<n> detail="<host error>" hint=<fix>` (RU-E-010)
- `post=refused reason=missing file=milestone-change.md hint=<fix>` — nothing is posted (RU-E-034)

## ferrule issue milestones

- `ferrule issue milestones` lists open milestones as `#<n> <title>`. `--view <n>` prints one description (RU-R-028, RU-R-039)

## Issue draft lines

- `Areas: <a>, <b>` — a line at the top of a split-off or follow-up draft body, and a slice's `Areas:` key in an epic's slices.md, naming the spec areas to label (RU-R-024)
- `Milestone: <exact title> | none` — a follow-up draft's milestone, read for a slice run only (RU-R-028, RU-R-039, RU-R-040, RU-E-015, RU-E-016)

## Run files

- `milestone-change.md` — a kept change on a slice run: a `Decision:` line, a `Summary:` line, then `@@ old`, `@@ new` and `@@ end` blocks of the text to replace in the milestone description (RU-R-020, RU-R-021)

## ferrule run scratch

- `scratch=done path=<path>` — the scratch checkout was added or already existed (RU-R-100, RU-E-055)
- `scratch=removed` — it was deleted, or there was none (RU-R-101, RU-E-056)
- `scratch=refused reason=card` — the slug has no run card (RU-R-100)
- `scratch=refused reason=worktree detail="<error>"` — git could not add or remove the checkout (RU-R-100, RU-R-101)

## ferrule run causes

- `causes=done n=<n>`, or `causes=refused reason=<why> hint=<fix>`, exit 1. `card`: no such run. `missing`: no `diagnosis.md`. `count`: not 3 to 5 causes with a prediction, a cause without one is not counted. `tested`: a cause is not marked `untested` (GA-R-276, GA-R-277)

## ferrule ci wait refusals

- `ci=refused reason=running waited=<n>s hint=<fix>`, exit 1. `<n>` is `ci_wait` in seconds (RU-R-109, RU-R-110)

## Skills

- `/fe-retro` — proposes changes from past runs. Only the user starts it (RU-R-095)
