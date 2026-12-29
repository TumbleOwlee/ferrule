# stage-review — Per-stage review and the stage stop

## Per-stage review

A review point is one of these:
- the stage `ferrule stage tier {slug} s<n>` names (`review=stage`)
- the batch it closes (`review=batch stages=…`)

A stage with `review=none` has none.

1. Run `ferrule ci gauntlet {slug} --level review` first, for both scopes.
2. Spawn a fresh `fe-reviewer` with its scope:
   - Scope `stage s<n>`: base = the previous stage's commit (branch point for the first stage), or the newest `merge=` head on the parent card when that merge came after it and before this stage's commit.
   - Scope `batch s<a>,s<b>`: base = the commit before `s<a>`. The review reads the commits of every listed stage and the uncommitted fixes.
3. Pass every stage or batch status line to `ferrule gate next {slug} stage reviewed=s<n> <status line>`. A batch's stop prompt names its stages.
   - `reviewed=` is the stage you had reviewed, for a batch its closing stage.

   Its answer:
   - `fix` → the `count>0` list below.
   - `minors` → resume the stage's implementer with the verdict's minors (`ferrule guide show verify`). There is no review after the fix. Then comes the stage stop step printed below it.
   - `stage-stop` → the `Stage stop` rules below, forwarding the gauntlet line.

### Lines the move to `done` needs

The move to `done` needs each line that applies:

| Command | Line it logs |
|---|---|
| `ferrule stage tier` | `tier=` |
| `ferrule gate next` | `review=` |
| `ferrule board log`, by the implementer after review minors | `minors-fixed=<n>` |
| `ferrule stage stop` | `auto=` or `stop=` |
| `ferrule gate approve {slug} stage` | `approved=stage` |

### Findings

- First-pass `Needs user` items → relayed to the user at once, as a question batch, before any fix round. Each answer is appended to `decisions.md` as a `(user)` line.
- An answer that changes code:
  1. The implementer commits the reviewed stage first.
  2. Then it applies the answer.
  3. The same reviewer's follow-up pass reads only the diff from that commit (`recheck <sha>`).
- An answer that changes no code → no review rerun: resume the same reviewer with the answers to settle the verdict, then the `Stage stop` rules.
- `count>0`:
  1. Card → `inprogress`.
  2. Resume the implementer with the `review.md` path and stage id. It fixes every finding, minors included.
  3. Card → `inreview`.
  4. Re-run `ferrule ci gauntlet {slug} --level review`.
  5. The same reviewer does a follow-up pass. Rounds follow `ferrule guide show verify`.
- A batch's fixes are committed once, when clean, on the last stage's card, and pushed.
- A batch review status line with `blockers=` above 0 → `ferrule stage tier {slug} s<next> --after-blocker` before the next stage starts: that stage gets its own review.

### Branch review

**The last code stage's review point** is the branch review. Its scope is `branch`, with each pass a fresh reviewer.
- Its status line → `ferrule gate next {slug} gate3 …`. It answers `minors` first when the review left minors, then `stage-stop` or `pr`.
- With `live-repo` on the parent card:
  1. The implementer commits the last code stage first.
  2. `ferrule pr push {slug}`
  3. The card stays `inreview`.
  4. `ferrule run live-check {slug} start`
  5. the live check
  6. `ferrule run live-check {slug} end`
  7. Then the branch review. Its fixes are committed once and pushed, as a batch's are.
- `live-check=refused reason=open-stage` → commit and push the stage it names first.

## Stage stop

The rules run at review points only. For a green, clean-reviewed stage at one, run `ferrule stage stop {slug} s<n> --threads <n>`. It decides and logs it on the card. `--threads` comes from `ferrule pr feedback route {slug}` (`ferrule guide show feedback`).

Its rules, first hit wins. Each starts with the number that `stop=` logs:
- `1`: a `Needs user` item
- `2`: Verification beyond unit tests
- `3`: open PR threads
- `5`: a plan-marked stage

- No rule holds → the run continues with no stop.
- `s0` never stops. For `s0`, `ferrule stage stop` always answers `auto`. Run it too.
- A plan-marked stage stops after its review even with nothing to decide.

**The last code stage** commits and pushes the stage, or its review fixes when it closes a batch, before gate 4, whether or not its stop is shown:
- `auto` or `stop=1` (a `Needs user` item rides gate 4's stop) → commit, `ferrule pr push {slug}`, gate 4.
- Any other `stop=` → the `stage` stop. When approved → `ferrule gate approve {slug} stage`, commit, `ferrule pr push {slug}`, gate 4.
- Before gate 4, in both cases:
  1. Card → `done`.
  2. Run steps 3 and 5 of `ferrule guide show gate3`.

The commit and push below are those of `ferrule guide show stages --section 'Stage steps'`: the `review=stage` list at a stage review, the `review=batch` list at a batch review.

- `auto`:
  1. Commit and push.
  2. `ferrule prompt render {slug} auto --stage s<n>`: one line naming the pushed sha. No answer is awaited. The card move has updated the draft PR.
  - A user message while a stage is running is read before the next auto-continue. `stop` holds at the next green.
- `stop=<rule> reason=<word> [detail=…]`:
  1. `ferrule prompt render {slug} stage --stage s<n> --reason <word> [--detail …]`
  2. Approved → `ferrule gate approve {slug} stage`, then commit and push.
  - Waived in advance by the user → skip the prompt, run `ferrule gate approve {slug} stage`, then commit and push.
    - A waiver skips only the prompt. For `reason=verification` the by-hand check still runs and its outcome is reported.
    - A general waiver never covers a `Needs user` item.
