# resume — Resuming an interrupted run

## Resume an interrupted run

1. `git pull --ff-only` in the main checkout before you read anything.
2. Then `ferrule run preflight`: `preflight=refused` → stop and relay its `hint=`.

### No card

**No card, PR exists** (the user names the issue and its draft PR): run `ferrule run rebuild <issue> <pr>`.
- `rebuild=done … next=s<n>` → the reconcile table below, then `ferrule guide show replan` from `next=` with a fresh planner. `plan.md` is never rebuilt. `next=none` → `ferrule guide show gate3`.
- `rebuild=refused reason=no-stages` → the PR is ready: `ferrule ci wait`, then `ferrule guide show cleanup`.
- Any other refusal → report it.

No PR → gate 1 with "take issue #n" (on Jira "take issue KEY-1").

### Dead session

- A card in `inprogress` or `inreview` (`ferrule board list`) with no agent running means the session died mid-run.
- The user or `/fe-feature` triggers a resume. It is never automatic.
- `ferrule run status {slug}` shows where it stopped in one call: the cards, the worktree's commits and uncommitted files, the last gauntlet and `ci=`, and the latest log line.

### Phase

`kind: epic` with `issue` set → the epic stop was approved. Continue with `ferrule issue post {slug} --slice <n>` at the first slice whose position in `slices:` is missing or `-`. One filed before the crash is adopted, never filed twice.

Otherwise:
- No worktree on the card → the run died during gate 1, architecture or gate 2. There is nothing on disk to reconcile.
  - Resume the conversation from the last state of `spec-diff.md`, `architecture.md` or `plan.md` (`arch` set → gate 2).
  - A run resuming at the architecture or epic stop spawns both `fe-checker` agents again before it renders the stop, with two cases:
    - `check-loop.md` shows a pass-back pending (`Passed back:` equal to `Run:`) → rerun no checker. `ferrule gate next {slug} checks status=none` repeats the pass-back. Relay its `do:` line to the fresh architect, whose `ready` then carries `fixed=`/`needs-user=` as usual.
    - Otherwise → the checkers' lines go to `ferrule gate next {slug} checks` as usual.
- `issue` set but no worktree → gate 2 was approved: rerun `ferrule gate approve {slug} gate2`. The recorded issue is kept (`action=recorded`) and only what is missing is done.
- Past gate 2 → the table below.

**Any resumed implementation spawns a fresh agent**.

### Scratch checkout

The checkout is `.ferrule/scratch/{slug}/`.
- A bug fix whose card has no `diagnosis` field was interrupted in its diagnosis. Keep the checkout and spawn `fe-prober` again (`ferrule guide show diagnosis`, from step 1).
- The last `prototype` note of `ferrule board events {slug} --event note` starts `prototype for`: the prototype was interrupted. Keep the checkout and spawn `fe-prober` again (`ferrule guide show prototype`, step 3).
- Any other checkout is a leftover: `ferrule run scratch {slug} --remove`.

### Reconcile

**Reconcile before acting.** Card = intent, git and the host = fact. `ferrule run reconcile {slug}` checks these:
- Against git: worktree, branch, every `commit=`, every `done` stage and the newest verified commit (`pushed=` or `gauntlet=pass`).
- Then on the host: the issue, the PR and its body. `--local` skips those and the divergence check.

It prints `differ row=…` lines, then `reconcile=clean|differ … next=s<n>`. `ferrule ci gauntlet {slug}` at the pass sha answers `cached` when the card told the truth.

What a host row means follows. In these rows a Jira issue stands as its bare key: `issue KEY-1 is not open`.

| Row | Disagreement means |
|---|---|
| `issue #<n> is not open` | Closed by hand: ask the user before going on |
| `issue #<n> has <c> comments for <k> kept spec changes` | A kept change was never announced: `ferrule issue post {slug} --comment` |
| `pr #<n> is merged` or `closed` | The run is over: `ferrule ci wait {slug}`, then `ferrule guide show cleanup` |
| `pr #<n> is a draft but pr=ready is logged` | Publish died half-way: `ferrule pr publish {slug}` again |
| `pr #<n> body behind the board` | A move or a stage commit never rendered: the next `ferrule board move` or `ferrule pr push` brings it up to date |
| `diverged <b> local=<sha> remote=<sha>` | Origin's branch holds commits the local one lacks. Before any stage resumes, resolve it with `ferrule run rebase {slug} --onto <remote>`, `ferrule run merge {slug} --base <remote>` (the row's `remote=`) or outside ferrule, never by a force-push by hand |

- No `pr` on the card → the draft never opened. The next `ferrule pr push {slug}` opens it.
- A run whose PR conflicts with its base → `ferrule run rebase {slug}` or `ferrule run merge {slug}`, then `ferrule pr push {slug}`. A `rebase=conflict` or `merge=conflict` goes to the implementer as `ferrule guide show blocked` says.

### Outcome

1. Report differences first.
2. Agree → resume. Disagree → stop and report.

- A `replan from=` line with no later `replan=approved` or `replan=pre-authorized` on the parent card → the re-plan is pending. Rerun `ferrule guide show replan` from step 2 with a fresh planner. `plan.prev.md` is already the snapshot.
- Clean reconcile → resume only no-approval work, and halt at the first gate needing the user. No-approval work is: respawn the implementer for approved stages, CI wait and `ferrule guide show cleanup` after `pr=ready`.
- Recorded `gate1`/`arch`/`gate2` approvals stay valid, and the early-stop pre-authorization too:
  - `arch` set, no `gate2` → plan, then `ferrule gate next` decides gate 2's stop or notice.
  - `arch: skipped`, no `gate2` → plan, then gate 2's stop.
- A resumed run spawns every agent fresh. The architect, the author and the planner re-read their files.
