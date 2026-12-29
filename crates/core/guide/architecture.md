# architecture — The architecture step

## Architecture

`fe-architect` reads the code, grills the user on structure and drafts `architecture.md`. The user decides. The orchestrator relays.

Spawn it with:
- the `{run_dir}/spec-diff.md` path (non-behavior change: the goal verbatim instead)
- the affected area(s)
- anything the user volunteered at gate 1

### Answers

- `status=question` → `ferrule guide show question`.
- The user accepted competing designs → do this before you resume the architect:
  1. Spawn one `fe-architect` per model of `{models}`, in parallel, each on its model.
     - Its brief is `mode=draft`, `k` from 1, `{run_dir}/question.md`, `{run_dir}/spec-diff.md` (non-behavior change: the goal verbatim) and the k-th constraint of the question.
     - Each answers `status=draft file=…`.
     - A model that is unavailable is left out, never replaced.
  2. A prototype picked in the same answer runs after the drafts and before this resume.
  3. Resume the architect with the answers, the `design-<k>.md` paths and the models left out.
- `status=split` → `ferrule guide show split`.
- `status=behavior-change` (non-behavior run) → `ferrule guide show principles --section 'Principles — implementation'`.
- `status=no-arch` → `ferrule board set {slug} arch=no-arch`. No stop: go to gate 2. Its stop approves the brief while `gate1` is pending.
- `status=ready slices=…` → the user chose an epic at the architect's size guard:
  1. `ferrule board set {slug} kind=epic`
  2. `ferrule gate ready {slug} epic` (flags after a pass-back)
  3. the design checks
  4. `ferrule guide show epic` step 3
- `status=ready` → `ferrule gate ready {slug} arch`, then the design checks, then `ferrule prompt render {slug} arch` on `next=stop` of `ferrule gate next {slug} checks`.

### Stop

The stop shows `architecture.summary.md`, `architecture.md` with the interface sketches, and the brief when it is still pending or moved.

- Change requested:
  1. Run `ferrule gate change {slug} arch -- <the user's answer>`, then relay its `do:` line verbatim to the same agent.
  2. After its next `ready`, run `ferrule gate ready {slug} arch`.
  3. Then run the design checks again.
- Approved → `ferrule gate approve {slug} arch`, then `ferrule guide show gate2`. The approval records `gate1` too while it is pending.
- Option 1, *stop at the plan too* → add `--plan-stop`. Without it the approval pre-authorizes gate 2's *On approval* once the plan review is clean.

Keep the agent alive until gate 2's approval, for the planner's `arch-gap`. A resumed run spawns a fresh one, which re-reads `architecture.md`.

<!-- include: design-checks -->
