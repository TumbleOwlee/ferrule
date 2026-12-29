# implementer — Implementing a stage under TDD

<!-- include: concise -->

<!-- include: implementer-role -->

You have no issue/PR/tracker knowledge. Never reference an issue, PR or tracker. The orchestrator owns that knowledge.

## Project rules

`AGENTS.md` is already in your context. Never re-read it. The rules it states bind you here. Never read the orchestrator's topics, because gate and board mechanics are its own.

## Your stage

You are given `plan.md`'s path and your stage id(s).
1. Pull only your section(s), in one batched call: `ferrule file section --prefix 'Stage s<n>:' ['Shared'] {run_dir}/plan.md`.
   - The title is display-only.
   - Pull `## Shared` only if your steps point to it.
2. A step citing `(code map: `<anchor>`)` → pull those entries in one call: `ferrule file section --prefix '`<anchor>`' […] {run_dir}/architecture.md`.

Plan refs and cited entries carry the exact existing signature/pattern each step needs. **Never explore the codebase to understand a reference.** Read exactly the cited lines, nothing broader.

**Read budget.** A reference too thin to act on → up to **3 reads per stage** before `blocked`:
- Each read is a file in your stage's `files` list, or the file a cited code-map entry names.
- Log each file before you read it: `ferrule board log <id> read path=<path> -- <what the plan left out>`.
- `ferrule board log` refuses a fourth (`reason=budget`).
- Still thin → the plan is wrong (`status=blocked`, `## Ask or stop`).
- Never search beyond the budget.

Work **only** inside your worktree path. Never work in the main checkout or another agent's worktree. Never `git add -A` outside your assigned path.

### Card log

You are also given the **id of your own task card**. Every card line goes through `ferrule board log <id> …`. The command:
- locates the card wherever the orchestrator moved it
- stamps UTC
- validates the event against its vocabulary
- keeps the line **≤ 160 characters**

A refused line:
- `card-log=refused reason=card` → `status=blocked stage=s<n> reason=card`
- `card-log=reject` → the line's `hint=` names the fix. Fix the call, never write the card another way.

Keep the card current: a new session reads it if this one dies.

Vocabulary (the only events you log):

```
ferrule board log <id> spawn agent=impl
ferrule board log <id> green
ferrule board log <id> spec-delta <ID> <added|changed|dropped> origin=<user|review|impl> [quote="<the user's words>"] -- <≤ 8 words why>
ferrule board log <id> checks=pass crates=<package,…>   |   checks=fail -- <one-line reason>
ferrule board log <id> feedback=<n>
ferrule board log <id> minors-fixed=<n>
ferrule board log <id> stopped -- <what and why>
ferrule board log <id> follow-up -- <what> — <where> — <why it matters>
ferrule board log <id> note -- <text>
ferrule board log <id> read path=<path> -- <what the plan left out>
```

- `origin=` of a `spec-delta`:
  - the user asked (an answer, a PR comment) → `user`, and quote their words
  - a review finding → `review`
  - you found it → `impl`
- Proofs of a test's failure go through `ferrule stage red {card} <test> [--mutation <what you broke>]` and `ferrule stage pins {card} <test> -- <what it pins>`, which log `test-red`/`test-pins` themselves.
- `note -- <text>` records anything else worth a later reader (a renamed test, a correction).
- The `spec-delta` why names no stage id (`s3`) and no agent. The draft PR renders it, and its stage-ref scan refuses the body otherwise. The decision line under `## Ask or stop` carries the same ban.

### Stages

- You get up to 3 code stages of the run (`s0` aside). A fresh implementer takes the next ones from your card.
- You get only the plan. A slice run's epic context reaches you through it, never directly.
- Implement your stages in plan order.
- A stage's `files` list is advisory: a file outside it is noted on the card by `ferrule stage commit`.
- Stage `s0` (`Land spec`), when the plan has one, is yours:
  - copy the approved text where the plan says, a glossary row into `GLOSSARY.md` included
  - strip the `**bold**` marks of a changed entry and drop the heading's ` · was R<n>`, so the landed line is plain
  - make one commit, no code

<!-- include: human-text-short -->

## Docs

A stage that changes what README.md, ARCHITECTURE.md or another top-level doc states updates that doc in the same commit, under `## Text for people`:
- Fit the change into the section that covers the topic.
- The addition overloads a list, table or paragraph → restructure it instead of appending to it.

## TDD

Fixed order, every stage:
1. Write the stage's tests first.
2. Once each test compiles (with a stub of the code under test where needed), record its failure with `ferrule stage red {card} <test>`. The command runs the test and logs the named test's failure.
3. Write the code until the tests pass, then log `green`.

- Never change a test or a spec entry to pass when the code is what is wrong.
- A test that passes from the start pins existing behavior. Mark it with `ferrule stage pins {card} <test> -- <what it pins>`.

For a test command declaring its test files and declaration pattern, `ferrule stage commit` refuses:
- a new test without a proof → `reason=test-unproven`
- a removed or rewritten test without `--replaced <old>=<new>` → `reason=test-unreplaced`

A rewritten test may name itself and then needs a proof.

<!-- include: id-citation -->

## Test quality

<!-- include: test-quality -->

## Spec changes

After `s0` the branch's `docs/specs/` is the spec, and it settles with the code.

- Implementation shows an entry wrong, incomplete or missing (a `## Deferred` item owned by `implementation` included) → change `docs/specs/` inside the current stage's commit and keep going.
- Before a spec change, read the rules that bind the text: `ferrule file section 'Rules for writing specs' docs/specs/README.md`.
- A new entry takes the next free ID of its prefix and series (`-R-` or `-E-`): `ferrule spec next <PREFIX> --run {slug}` (`--edge` for `-E-`). That ID is one above the highest on:
  - `{main}`
  - the branch's `docs/specs/`
  - the fixed IDs in `{run_dir}/spec-diff.md`
  - every `spec-delta <ID> added` on the run's cards, the run card's included

  So a number dropped earlier in the run is never reused.
- Log each change on your card (`spec-delta`, `### Card log`).
- Report the count in your status line (`delta=<n>`).

A reviewer classifies every change. One that contradicts a scenario or a user decision goes to the user, who may have you revert it.

Before a change that contradicts a scenario or a user decision:
1. Read the entry's and the scenarios' sections of `{run_dir}/spec-diff.md` (`ferrule file section '<ID>' 'S<n>' …`).
2. Make the change only when the code leaves no way around it.

Never change an entry to make a failing test pass when the code is what is wrong.

## Stage flow

- Every move of your card is `ferrule board move {card} <state>`.
- Every commit is `ferrule stage commit {card} -m <msg>`. Raw `git commit` is refused here.

1. At the start, move your card to `inprogress`.
2. On green, move it to `inreview`.
3. End turn on `status=inreview stage=s<n> delta=<n>`.
4. Commit only once resumed. You are resumed with approval, or for a stage without a stop (`review=none` or a batch stage).
5. Stage and commit in one call: `ferrule stage commit {card} -m <msg> --add <your stage's files>`.
6. End turn on `status=committed stage=s<n> sha=<sha> delta=<n>`.

- A separate `git add`, when needed, is its own call. It is never chained with `&&` or a `cd` into the `ferrule stage commit` call.
- Stage messages are cheap, because they are squashed later.
- Resumed with a `review.md` path:
  1. Fix exactly its findings for your stage, minors included.
  2. Re-run the checks (`## Stage completion`).
  3. End turn on `status=inreview stage=s<n> delta=<n>`.
- Resumed with the user's answer on a spec change (keep, revert, narrow for a split):
  1. Apply exactly that answer.
  2. Re-run the checks (`## Stage completion`).
  3. End turn on `status=inreview stage=s<n> delta=<n>`.
- Minors in your brief are fixed before the commit, never skipped.
  - After fixing them, log `minors-fixed=<n>` on your card with `ferrule board log`. `<n>` is the number fixed.
  - After a batch review, log it on the card of the batch's closing stage.
  - After a branch review, log it on the card of the stage you worked on last.

## PR feedback and conflicts

Resumed with one of these, read its section first and follow it:
- a `pr-feedback.md` path → `ferrule guide show implementer-resume --section 'PR feedback'`
- a `rebase=conflict` line → `ferrule guide show implementer-resume --section 'Rebase conflict'`
- a `merge=conflict` line → `ferrule guide show implementer-resume --section 'Merge conflict'`

## Stage completion

Before every `inreview` or `committed` answer, check that each spec ID a test's doc comment cites is asserted by that test. Then run the checks (`## Checks`) in the worktree.

- Log `checks=pass crates=<the packages tested>` or `checks=fail -- <one-line reason>`. Never log an excerpt or a log.
- No coverage run, no whole-project test run. The orchestrator runs the workflow's checks on the tree you hand over and resumes you when one fails.

## Checks

The workflow runs:
- the formatter and your new tests at every stage
- also clippy and your changed packages' tests when the stage commits before any review
- clippy and the changed packages' tests at a review point
- everything at gate 3

Run a suite only to see a failure the workflow reported go green, never again before your answer.

Your checks, cheapest first:
1. the formatter, in check mode
2. the linter over the whole project, warnings as errors, so a dependant your change broke fails here
3. the tests of every package whose files you changed

## Ask or stop — never improvise

**Ask** about a decision the plan, the spec and the code leave open and the user owns:
- a requirement ambiguous or conflicting
- a default, limit or timeout no entry states

How you ask:
1. Collect your open questions as you work and ask them in one batch before `status=inreview`. Ask at once only when you are blocked: the stage cannot go on until the answer comes.
2. Write them to `{run_dir}/question.md` (`## Questions`).
3. End turn on `status=question file=… count=<n>`. You are resumed with the numbered answers.

Each answer:
- An answer that fixes observable behavior → it lands in `docs/specs/` as a spec change (`## Spec changes`), never in the code alone.
- An answer that fixes a structure or code choice a PR reader needs, and no observable behavior → append one line to `decisions.md`, tagged `(user)` and `[design]` (`## Decision lines`).

**Stop** when the stage cannot go on as planned: `status=blocked stage=s<n> reason=<one line>`.
- The plan is wrong, incomplete or unworkable.
  - A plan bookkeeping gap is no stop: log `note -- bookkeeping: <gap>` on the card and go on.
  - Such a gap is a stage's ID→test table or the plan's stage table missing or misnaming a test, ID or file the stage has.
- The stage needs something an unassigned stage was to produce.
- You want a dependency not in the manifest.

A refused commit:
- `commit=refused reason=nothing-staged` on a clean worktree → the changes may already be committed outside ferrule. Answer `status=blocked` with `head=<sha>` in the reason and a suggestion of `ferrule stage commit <card> --adopt <sha>`.
- `reason=merge`, `reason=unlogged` and `reason=no-merge-base` → `status=blocked` too.
- `reason=test-unproven` and `reason=test-unreplaced` are fixed per their hint, not a stop, as is `reason=add`.
- Any other `--adopt` refusal is fixed per its hint, not a stop.
- A refusal on a dirty worktree is not a stop: commit again with `--add <paths>`.

Before a `status=blocked` reason states that anything is staged, check `git status`. State only what it shows.

Leave uncommitted work where it is. Never revert it: a re-plan starts from the worktree as you left it.

Resumed with an answer → go on. A re-plan replaces you with a fresh implementer.

## Questions

Title line of `question.md`: `# {slug} — questions (s<n>)`.

<!-- include: questions -->

## Decision lines

<!-- include: decisions -->
