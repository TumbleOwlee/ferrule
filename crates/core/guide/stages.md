# stages — Implement, stage by stage

## Stage rules

- Spawn a fresh `fe-implementer` with the worktree path `{worktree}`, the plan path `{run_dir}/plan.md` and its stage card ids.
- **At most 3 code stages per implementer** (`s0` does not count).
  - The next stage gets a fresh one. It starts from its cards and plan sections, never from its predecessor's context.
  - Fixes for an earlier stage (gate 3 findings, PR feedback, a red gauntlet) go to the current implementer, briefed with that stage's card.
- The implementer records each new test's proof:
  - `ferrule stage red <card> <test>` logs a failure the run reports. `--mutation <text>` records a mutation proof instead.
  - `ferrule stage pins <card> <test> -- <text>` marks a test that pins existing behaviour.
  - For a test command declaring its test files and declaration pattern, `ferrule stage commit` refuses a new test without a proof.
  - Both commands' help cites this topic.
- A stage is not done until the plan's Verification method has run and its outcome is reported. Waiving it requires asking.

### Draft PR body

**The draft PR body is the board, rendered.** Once the PR exists, every `ferrule board move` re-renders it and pushes it when it changed (`pr-body=pushed|unchanged`). It is the living PR. It holds, in order:
1. the status line
2. `## Why`
3. `## Scenarios`
4. `## Stages`: each stage's verification as sub-items under its line, stage ids only in HTML comments
5. `## Review here`
6. the sections the gate 4 body shares:
   - `## Requirements`
   - `## Spec changes since filing`
   - `## Architecture`: the current `architecture.md` rev
   - `## Decisions`: `decisions.md`'s design lines, and its chosen spec lines not already under spec changes. A line that a later line names with `supersedes` is left out.

- `ferrule pr body {slug} draft` prints it.
- After `ferrule pr publish` every re-render uses the full body instead (`ferrule pr body {slug} full`).
- In the draft, `## Spec changes since filing` lists the cards' `spec-delta` lines whose `**<ID>**` the committed `git diff {main}...<branch> -- docs/specs` touches, last line per ID.
  - It is omitted without a `branch` or when git fails.
  - IDs added after filing show only under spec changes until gate 4.
- `pr-body=refused reason=stage-ref stage-ref=<token>` → the token sits in a card's `spec-delta` why or a `decisions.md` line.
  - Resume the agent that wrote it, to re-log the `spec-delta` (last line per ID wins) or reword its line.
  - Never edit the body by hand. The PR keeps its previous body until then.
- `pr-body=refused reason=no-merge-risk` → `pr.md` of a published PR has no `## Merge risk` section.
  - Resume `fe-author` to add it. The PR keeps its previous body until the next sync.
- `pr-body=failed reason=too-large` of a board move, a feedback route or a re-plan → no stop. Resume the agent that wrote the text the `hint=` names. The next push reports it again.

### Checks and pushes

- **Stage checks:** once a stage is green, the orchestrator runs `ferrule ci gauntlet {slug} --level push --stage s<n>`.
  - It runs the push-level steps and the tests the stage's diff adds.
  - For a batched or skipped stage it also runs the review-level steps over the crates its diff touches.
  - Red → card → `inprogress`, resume the implementer with the line's `step=` and `log=`.
- **Every push is `ferrule pr push {slug}`.** Push is never the implementer's.
  - It refuses (`push=refused reason=…`) unless the worktree's head is a stage's verified commit or the run's recorded merge head. The line's `hint=` names the fix, and `ferrule pr push --help` lists every reason.
  - A verified commit (`ferrule stage verify`) exists, is on the run's branch and is the card's last `commit=`.
  - It runs only the push-level steps, pushes and logs `pushed=<sha>` on the run card.
  - It prints `checks=fast`, or `checks=none` when no step names the push level: nothing was checked before the push.
  - It updates the draft PR. **The first push opens it** (`pr-body=opened pr=<n>`, `pr` recorded, `pr=draft` logged).
- A pushed commit is verified. The user reviews there (`ferrule guide show feedback`).
- `push=refused reason=sha mismatch=<why>` → `ferrule guide show blocked` with the refusal's `mismatch=`: continue with the next stage or fix it outside ferrule, never a re-plan.
- `push=refused reason=gauntlet` → card → `inprogress`, resume the implementer with the line's `step=` and `log=`.
- `push=refused reason=diverged local=<sha> remote=<sha>` → `ferrule guide show blocked` with the two heads: rebase or merge through ferrule or resolve it outside ferrule, never force-push by hand, never a re-plan.
- `push=done … pr-body=failed reason=<why>` (exit 1) → the branch is pushed. `ferrule guide show blocked` with the reason.
- `push=done … pr-body=unsupported` → go on. The user updates the PR by hand.

## Stage steps

Tiers decide: `ferrule stage tier {slug} s<n>` names each stage's review point.

1. Green: card → `inreview`, and the answer is `status=inreview stage=s<n>`.
2. The orchestrator runs the stage checks (*Stage rules*).
3. Then it runs `ferrule stage tier {slug} s<n>`, which prints `tier=<t> review=<point>`. It logs `tier=`. The move to `done` needs it. Go on with the list for its `review=`.

**`review=stage`**:
1. Run the per-stage review (`ferrule guide show stage-review`).
2. Both clean → its `Stage stop` rules decide: a rule fires → user approval stop. None fires → auto-continue (no stop).
3. Either way, resume the same implementer to commit. It answers `status=committed`.
4. `ferrule pr push {slug}`
5. Card → `done`.

**`review=none`** → no review, no stop:
1. Settle open questions (below).
2. Resume the implementer to commit.
3. `ferrule pr push {slug}`
4. Card → `done`, then the next stage.

**`review=batch stages=s<a>,s<b>`**:
1. Settle open questions (below).
2. Resume the implementer to commit.
3. `ferrule pr push {slug}`
4. The card stays `inreview`.
5. Run the batch review (`ferrule guide show stage-review`).
6. Clean → its `Stage stop` rules decide, as at `review=stage`. The batch's review fixes are committed and pushed. Card → `done`.

The batch's earlier stages are already `done`, through the `review=none` list.

**Open questions** (at `review=none` and `review=batch`):
- Open implementer questions → one question stop before the commit (`ferrule guide show question`).
- The answers go to the same implementer. It answers `status=inreview stage=s<n> delta=<n>` again, then `ferrule stage tier {slug} s<n>` runs again. Go on with the list its `review=` names.

`status=question`, `status=blocked`, `status=rebased`, `status=merged`, a refused push that names a stop, `rebase=conflict` or `merge=conflict` → `ferrule guide show blocked`.
