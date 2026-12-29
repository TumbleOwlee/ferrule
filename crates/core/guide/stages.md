# stages — Implement, stage by stage

## Every stage

- A fresh `fe-implementer`, spawned with the worktree path `{worktree}`, the plan path `{run_dir}/plan.md`, its stage card ids.
- **At most 3 code stages per implementer** (`s0` does not count). The next stage gets a fresh one, which starts from its cards and plan sections, never from its predecessor's context. Fixes for an earlier stage (gate 3 findings, PR feedback, a red gauntlet) go to the current implementer, briefed with that stage's card.
- The implementer records each new test's proof: `ferrule stage red <card> <test>` logs a failure the run reports (`--mutation <text>` records a mutation proof instead), `ferrule stage pins <card> <test> -- <text>` marks a test that pins existing behaviour. For a test command declaring its test files and declaration pattern, `ferrule stage commit` refuses a new test without one. Both commands' help cites this topic.
- Not done until the plan's Verification method has run and its outcome is reported. Waiving it requires asking.
- **The draft PR body is the board, rendered.** Once the PR exists, every `ferrule board move` re-renders it and pushes it when it changed (`pr-body=pushed|unchanged`). It is the living PR: status line, `## Why`, `## Scenarios`, `## Stages` (each stage's verification as sub-items under its line, stage ids only in HTML comments), `## Review here`, then the sections the gate 4 body shares: `## Requirements`, `## Spec changes since filing`, `## Architecture` (the current `architecture.md` rev) and `## Decisions` (`decisions.md`'s design lines and its chosen spec lines not already under spec changes). `ferrule pr body {slug} draft` prints it. After `ferrule pr publish` every re-render uses the full body instead (`ferrule pr body {slug} full`).
- `## Spec changes since filing` in the draft = the cards' `spec-delta` lines whose `**<ID>**` the committed `git diff {main}...<branch> -- docs/specs` touches, last line per ID; omitted without a `branch` or when git fails. IDs added after filing show only under spec changes until gate 4.
- `pr-body=refused reason=stage-ref stage-ref=<token>`: the token sits in a card's `spec-delta` why or a `decisions.md` line; resume the agent that wrote it to re-log the `spec-delta` (last line per ID wins) or reword its line; never edit the body by hand; the PR keeps its previous body until then.
- `pr-body=refused reason=no-merge-risk`: `pr.md` of a published PR has no `## Merge risk` section; resume `fe-author` to add it; the PR keeps its previous body until the next sync.
- **Stage checks:** once a stage is green the orchestrator runs `ferrule ci gauntlet {slug} --level push --stage s<n>` (the push-level steps and the tests the stage's diff adds; a batched or skipped stage also the review-level steps over the crates its diff touches). Red → card → `inprogress`, resume the implementer with the line's `step=` and `log=`.
- **Every push is `ferrule pr push {slug}`** (push is never the implementer's): it refuses (`push=refused reason=…`, the line's `hint=` names the fix; `ferrule pr push --help` lists every reason) unless the worktree's head is a stage's verified commit or the run's recorded merge head (`ferrule stage verify`: the commit exists, is on the run's branch and is the card's last `commit=`); it runs only the push-level steps, pushes, logs `pushed=<sha>` on the parent card, prints `checks=fast` (`checks=none` when no step names the push level: nothing was checked before the push) and updates the draft PR — **the first push opens it** (`pr-body=opened pr=<n>`, `pr` recorded, `pr=draft` logged). A pushed commit is verified. The user reviews there (`ferrule guide show feedback`).
- `push=refused reason=sha mismatch=<why>` → `ferrule guide show blocked` with the refusal's `mismatch=`: continue with the next stage or fix it outside ferrule, never a re-plan. `reason=gauntlet` → card → `inprogress`, resume the implementer with the line's `step=` and `log=`.
- `push=refused reason=diverged local=<sha> remote=<sha>` → `ferrule guide show blocked` with the two heads: rebase or merge through ferrule or resolve it outside ferrule, never force-push by hand, never a re-plan.

## Per stage

Tiers decide: `ferrule stage tier {slug} s<n>` names each stage's review point.

Per stage:

1. Green: card → `inreview`, `status=inreview stage=s<n>`. The orchestrator runs the stage checks (*Every stage*), then `ferrule stage tier {slug} s<n>`, which prints `tier=<t> review=<point>`.
2. `review=stage` → the per-stage review (`ferrule guide show stage-review`); both clean → its `Stage stop` rules decide: a rule fires → user approval stop; none fires → auto-continue (no stop). Either way the same implementer (resumed) commits, answers `status=committed`; then `ferrule pr push {slug}`, card → `done`.
3. `review=none` → no review, no stop: settle open questions (below), then resume the implementer to commit, `ferrule pr push {slug}`, card → `done`, the next stage.
4. `review=batch stages=s<a>,s<b>` → settle open questions (below), then resume the implementer to commit, `ferrule pr push {slug}`, the card stays `inreview`; then the batch review (`ferrule guide show stage-review`), clean → its `Stage stop` rules decide as in step 2, the batch's review fixes committed and pushed, card → `done`. The batch's earlier stages are already `done` (step 3).

Steps 3 and 4, open questions: open implementer questions → one question stop before the commit (`ferrule guide show question`); the answers go to the same implementer, which answers `status=inreview stage=s<n> delta=<n>` again, then `ferrule stage tier {slug} s<n>` again: go on at the step its `review=` names.

`status=question`, `status=blocked`, `status=rebased`, `status=merged`, a refused push that names a stop, `rebase=conflict` or `merge=conflict` → `ferrule guide show blocked`.
