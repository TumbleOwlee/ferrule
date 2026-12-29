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

- Cite existing IDs only, never a planned one.
- Write no issue number anywhere. On a tracker without milestones the orchestrator appends `Split from #<issue>`.
- Put `Areas: <a>, <b>` (the spec areas to label) on the line under the title.

## Gate 4 — sync, then `pr.md`

### Sync

**Sync first.**
1. Run `ferrule run diff {slug} --specs`. It is the run's final spec.
2. Rewrite `spec-diff.md` to match it:
   - one `## <ID>` section per entry the branch added, changed or dropped
   - headings keep their ` · was R<n>` suffix (the PR's Issue column reads it)
   - scenarios kept
   - `## Deferred` removed
3. Bump the rev.
4. Add `- rev N (<date>) — synced from the branch at <sha>: <IDs that differ from the filed text> (fe-author)`.
   - `<sha>` is the head of the run's branch: `git -C {worktree} rev-parse --short HEAD`.
   - No ID differs → write `none` and still add the line.
   - `ferrule gate next` refuses your `ready` while `docs/specs/` differs from `<sha>`.
5. Add one dated line per ID changed since filing, `- rev N (<date>) — <ID>: <what changed, plain words> (<user | review | impl>)`.
   - Origin = the last `spec-delta <ID> … origin=` of `ferrule board events {slug} --event spec-delta`.
   - A change with no card line (an architect or planner edit after filing) → `review`.

`ferrule pr body full` renders those lines under `## Spec changes since filing`, quoting the user.

### PR text

**Then `pr.md`**, full form.
1. Read the inputs: `spec-diff.md`, `plan.md`, `review.md`, `review.verdict.md`, `gauntlet.log` (its coverage line), `ferrule run log {slug} --stat`.
2. Write `pr.md` in the shape below. Line 1 = `issue.md`'s line 1.
3. Write the follow-ups (`## Gate 4 — follow-ups`).
4. Answer `status=ready file={run_dir}/pr.md follow-ups=<n>`.
   - `ferrule gate next` compares `follow-ups=<n>` with the number of `follow-up-<k>.md` drafts.

The prose:
- The orchestrator prepends the status line and appends scenarios, requirements, spec changes, architecture, decisions and the closing line. Write none of them.
- No stage id, gate or agent name in prose. `ferrule pr body` refuses otherwise: exit 3, `body=refused reason=stage-ref stage-ref=…`.
- File, module and script names go in backticks.
- Code spans and fenced blocks are skipped, except one whose whole content is a bare stage id or agent name, which is refused.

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

- `## Changes` has one line per package module, never per file.
- `## Tests` lists exceptions only.
- `not run:` is always present and carries the verdict's `Not checked` line.

`## Merge risk` is always present, for a harmless change too: `ferrule pr body` refuses a `pr.md` without it (`reason=no-merge-risk`).

`## Before and after` belongs to the PR of a bug fix, which has a value in `ferrule board field {slug} diagnosis`:
- `reproduced` → before: `## Command` and `## Output` of `{run_dir}/diagnosis.md`. After: the regression test's lines in `{run_dir}/gauntlet.log`. When the log does not show the test, run it in the worktree and quote its output.
- `not-reproduced` → before: `not reproduced`. After: as above.
- `skipped` → before: `not diagnosed`. After: as above.

Write no secret value (password, token, key) into the output you quote. Replace it by `<secret>`.

## Gate 4 — follow-ups

1. Collect the things the run noticed outside its goal: `ferrule board events {slug} --event follow-up` and the `follow-up — ` lines of `review.md`.
2. Merge duplicates.
3. Drop one an open issue already covers (`ferrule issue search --state open <keywords>`) or one the branch fixed after all.
4. Write one `{run_dir}/follow-up-<k>.md` per remaining item, `k` from 1, in the `split-issue.md` shape without `## Existing spec` and `parent assumes`.

In each file:
- Write no issue number anywhere. On a tracker without milestones the orchestrator appends `Found in #<issue>`. On GitHub there is no `Found in` line.
- Put `Areas: <a>, <b>` under the title.

On a slice run a follow-up also carries `Milestone: <exact title> | none` under `Areas:`. Read `ferrule issue milestones` and `--view <n>`, then choose:
- the run's own milestone, when the follow-up fits its context
- else another open one
- else `none`

None left → no file, `follow-ups=0`.
