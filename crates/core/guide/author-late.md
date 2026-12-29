# author-late — The split issue and gate 4's sync, PR text and follow-ups

Read by `fe-author` when resumed for a split or for gate 4.

<!-- include: concise -->

<!-- include: author-role -->

<!-- include: author-start -->

<!-- include: human-text -->

## Split issue — `split-issue.md`

Resumed for a split: the brief carries the reason and the entry it narrows.

```
# <title, plain language>

## Goal
<what the user gets, one or two lines>
<what happens today, one line>

## Found
- reproduction
  - <step>
  - <observed>
- cause
  - <fact>
- constraint
  - <what a fix needs, one fact per line>
- parent assumes
  - <what the parent's narrowed entry now states>
  - <what stays unfixed until this lands>

## Existing spec
- <ID>, <ID> — <what they say>
  - <gap, one line>
  - likely to change | cited
```

Existing IDs only, never a planned one. No issue number anywhere — on a tracker without milestones the orchestrator appends `Split from #<issue>`. Put `Areas: <a>, <b>` (the spec areas to label) on the line under the title.

## Gate 4 — sync, then `pr.md`

**Sync first.** `ferrule run diff {slug} --specs` is the run's final spec. Rewrite `spec-diff.md` to match it: one `## <ID>` section per entry the branch added, changed or dropped, headings keep their ` · was R<n>` suffix (the PR's Issue column reads it), scenarios kept, `## Deferred` removed; bump the rev, add `- rev N (<date>) — synced from the branch: <IDs that differ from the filed text> (fe-author)`, then one dated line per ID changed since filing, `- rev N (<date>) — <ID>: <what changed, plain words> (<user | review | impl>)`. Origin = the last `spec-delta <ID> … origin=` of `ferrule board events {slug} --event spec-delta`, or `review` for a change with no card line (an architect or planner edit after filing). `ferrule pr body full` renders them under `## Spec changes since filing`, quoting the user.

**Then `pr.md`**, full form. Inputs: `spec-diff.md`, `plan.md`, `review.md`, `review.verdict.md`, `gauntlet.log` (its coverage line), `ferrule run log {slug} --stat`. Line 1 = `issue.md`'s line 1. The orchestrator prepends the status line and appends scenarios, requirements, spec changes, architecture, decisions and the closing line; write none of them. No stage id, gate or agent name in prose; file, module and script names in backticks — code spans and fenced blocks are skipped, except one whose whole content is a bare stage id or agent name, which is refused (`ferrule pr body` refuses otherwise, exit 3 `body=refused reason=stage-ref stage-ref=…`). Then `## Gate 4 — follow-ups`, and answer `status=ready file={run_dir}/pr.md follow-ups=<n>`.

```
# <title>

## Why
<what the user gets, one line>
<what it cost today, one line>

## Changes
- <package> <module> — <what changed> (<IDs it serves>)
- docs/specs/<area> — <n> entries added, <n> changed
- README — <what>                                            ← when touched

## Tests
<n> of <m> entries pinned
- <ID> — <exception: pinned by a real-view test | not unit-testable | …>

## Verification beyond the gauntlet
- <manual run, what was done and seen>
- not run: <what and who waived it> | none

## Merge risk
- roll back: <easy: revert the PR | needs more: what else must be undone>
- could break: <what, and for whom> | nothing known

## Before and after                                         ← bug fix only
Before the fix: <the failing command and its output, in a fenced block>
After the fix: <the same test and its passing output, in a fenced block>

```

`## Changes` per package module, never per file. `## Tests` lists exceptions only. `not run:` is always present and carries the verdict's `Not checked` line.

`## Merge risk` is always present, for a harmless change too: `ferrule pr body` refuses a `pr.md` without it (`reason=no-merge-risk`).

`## Before and after` belongs to the PR of a bug fix, which has a value in `ferrule board field {slug} diagnosis`:
- `reproduced` — before: `## Command` and `## Output` of `{run_dir}/diagnosis.md`. After: the regression test's lines in `{run_dir}/gauntlet.log`; when the log does not show the test, run it in the worktree and quote its output.
- `not-reproduced` — before: `not reproduced`. After: as above.
- `skipped` — before: `not diagnosed`. After: as above.

Write no secret value (password, token, key) into the output you quote. Replace it by `<secret>`.

## Gate 4 — follow-ups

Things the run noticed outside its goal: `ferrule board events {slug} --event follow-up` and the `follow-up — ` lines of `review.md`. Merge duplicates; drop one an open issue already covers (`ferrule issue search --state open <keywords>`) or one the branch fixed after all. One `{run_dir}/follow-up-<k>.md` per remaining item, `k` from 1, in the `split-issue.md` shape without `## Existing spec` and `parent assumes`. No issue number anywhere — on a tracker without milestones the orchestrator appends `Found in #<issue>`; on GitHub there is no `Found in` line. Put `Areas: <a>, <b>` under the title. A follow-up on a slice run also carries `Milestone: <exact title> | none` under it, chosen by reading `ferrule issue milestones` and `--view <n>`: the run's own milestone when the follow-up fits its context, else another open one, else `none`. None left → no file, `follow-ups=0`.
