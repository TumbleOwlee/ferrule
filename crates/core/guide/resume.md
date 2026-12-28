# resume — Resuming an interrupted run

## Resume an interrupted run

**Step 0.** `git pull --ff-only` in the main checkout before reading anything. Then `ferrule run preflight`: `preflight=refused` → stop and relay its `hint=`.

**No card, PR exists** (the user names the issue and its draft PR): `ferrule run rebuild <issue> <pr>`. `rebuild=done … next=s<n>` → the reconcile table below, then `ferrule guide show replan` from `next=` with a fresh planner (`plan.md` is never rebuilt; `next=none` → `ferrule guide show gate3`). `rebuild=refused reason=no-stages` → the PR is ready: `ferrule ci wait`, then `ferrule guide show cleanup`. No PR → gate 1 with "take issue #n" (on Jira "take issue KEY-1"). Any other refusal → report it.

A card in `inprogress` or `inreview` (`ferrule board list`), no agent running = session died mid-run. Resume triggered by the user or `/fe-feature`, never automatic. `ferrule run status {slug}` shows where it stopped in one call: the cards, the worktree's commits and uncommitted files, the last gauntlet and `ci=`, and the latest log line.

`kind: epic` with `issue` set → the epic stop was approved: continue with `ferrule issue post {slug} --slice <n>` at the first slice whose position in `slices:` is missing or `-` (one filed before the crash is adopted, never filed twice). Otherwise: no worktree on the card → died during gate 1, architecture or gate 2, nothing on disk to reconcile — resume the conversation from `spec-diff.md`/`architecture.md`/`plan.md`'s last state (`arch` set → gate 2); a run resuming at the architecture or epic stop spawns both `fe-checker` agents again before it renders the stop, with two cases: `check-loop.md` showing a pass-back pending (`Passed back:` equal to `Run:`) reruns no checker — `ferrule gate next {slug} checks status=none` repeats the pass-back, relay its `do:` line to the fresh architect, whose `ready` then carries `fixed=`/`needs-user=` as usual; otherwise the checkers' lines go to `ferrule gate next {slug} checks` as usual. `issue` set but no worktree → gate 2 was approved: rerun `ferrule gate approve {slug} gate2`; the recorded issue is kept (`action=recorded`) and only what is missing is done. Past gate 2 → table below. **Any resumed implementation spawns a fresh agent**.

**Scratch checkout** (`.ferrule/scratch/{slug}/`): a bug fix whose card has no `diagnosis` field was interrupted in its diagnosis. Keep the checkout and spawn `fe-prober` again (`ferrule guide show diagnosis`, from step 1). The last `prototype` note of `ferrule board events {slug} --event note` starts `prototype for`: the prototype was interrupted. Keep the checkout and spawn `fe-prober` again (`ferrule guide show prototype`, step 2). Any other checkout is a leftover: `ferrule run scratch {slug} --remove`.

**Reconcile before acting.** Card = intent, git and the host = fact: `ferrule run reconcile {slug}` checks worktree, branch, every `commit=`, every `done` stage and the newest verified commit (`pushed=` or `gauntlet=pass`) against git, then the issue, the PR and its body on the host (`--local` skips those and the divergence check), printing `differ row=…` lines, then `reconcile=clean|differ … next=s<n>`; `ferrule ci gauntlet {slug}` at the pass sha answers `cached` when the card told the truth. What a host row means:

In these rows a Jira issue stands as its bare key: `issue KEY-1 is not open`.

| Row | Disagreement means |
|---|---|
| `issue #<n> is not open` | closed by hand: ask the user before going on |
| `issue #<n> has <c> comments for <k> kept spec changes` | a kept change was never announced: `ferrule issue post {slug} --comment` |
| `pr #<n> is merged` or `closed` | the run is over — `ferrule ci wait {slug}`, then `ferrule guide show cleanup` |
| `pr #<n> is a draft but pr=ready is logged` | publish died half-way: `ferrule pr publish {slug}` again |
| `pr #<n> body behind the board` | a move or a stage commit never rendered: the next `ferrule board move` or `ferrule pr push` brings it up to date |
| `diverged <b> local=<sha> remote=<sha>` | origin's branch holds commits the local one lacks: resolve it with `ferrule run rebase {slug} --onto <remote>`, `ferrule run merge {slug} --base <remote>` (the row's `remote=`) or outside ferrule, never by a force-push by hand, before any stage resumes |

No `pr` on the card: the draft never opened; the next `ferrule pr push {slug}` opens it.

A run whose PR conflicts with its base → `ferrule run rebase {slug}` or `ferrule run merge {slug}`, then `ferrule pr push {slug}`; a `rebase=conflict` or `merge=conflict` goes to the implementer as `ferrule guide show blocked` says.

Report differences first. Agree → resume. Disagree → stop and report.

A `replan from=` line with no later `replan=approved` or `replan=pre-authorized` on the parent card → the re-plan is pending: rerun `ferrule guide show replan` from step 2 with a fresh planner; `plan.prev.md` is already the snapshot.

Clean reconcile → resume only no-approval work (respawn the implementer for approved stages, CI wait and `ferrule guide show cleanup` after `pr=ready`); halt at the first gate needing the user. Recorded `gate1`/`arch`/`gate2` approvals stay valid — the early-stop pre-authorization too: `arch` set, no `gate2` → plan, then `ferrule gate next` decides gate 2's stop or notice; `arch: skipped`, no `gate2` → plan, then gate 2's stop. A resumed run spawns every agent fresh (the architect, the author and the planner re-read their files).
