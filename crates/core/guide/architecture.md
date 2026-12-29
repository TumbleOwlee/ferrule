# architecture — The architecture step

## Architecture

`fe-architect` reads the code, grills the user on structure and drafts `architecture.md`; user decides, orchestrator relays. Spawn it with: `{run_dir}/spec-diff.md` path (non-behavior change: the goal verbatim instead), affected area(s), anything the user volunteered at gate 1.

- `status=question` → `ferrule guide show question`.
- The user accepted competing designs → before you resume the architect, spawn one `fe-architect` per model of `{models}`, in parallel, each on its model. Brief: `mode=draft`, `k` from 1, `{run_dir}/question.md`, `{run_dir}/spec-diff.md` (non-behavior change: the goal verbatim) and the k-th constraint of the question. Each answers `status=draft file=…`. A model that is unavailable is left out, never replaced. Then resume the architect with the answers, the `design-<k>.md` paths and the models left out. A prototype picked in the same answer runs after the drafts and before this resume.
- `status=split` → `ferrule guide show split`.
- `status=behavior-change` (non-behavior run) → `ferrule guide show principles --section 'Principles — implementation'`.
- `status=no-arch` → `ferrule board set {slug} arch=no-arch`; no stop; gate 2 (its stop approves the brief while `gate1` is pending).
- `status=ready slices=…` → the user chose an epic at the architect's size guard: `ferrule board set {slug} kind=epic`, then `ferrule gate ready {slug} epic` (flags after a pass-back); the design checks, then `ferrule guide show epic` step 3.
- `status=ready` → `ferrule gate ready {slug} arch`, then the design checks, then `ferrule prompt render {slug} arch` on `next=stop` of `ferrule gate next {slug} checks` (shows `architecture.summary.md`, `architecture.md` with the interface sketches, and the brief when still pending or moved). Change requested → `ferrule gate change {slug} arch -- <the user's answer>`, then relay its `do:` line verbatim to the same agent; its next `ready` runs the design checks again, after `ferrule gate ready {slug} arch`.
  - Approved → `ferrule gate approve {slug} arch` (records `gate1` too while it is pending); `ferrule guide show gate2`. Option 1, *stop at the plan too*: `--plan-stop`; without it the approval pre-authorizes gate 2's *On approval* once the plan review is clean.
- The agent stays alive until gate 2's approval, for the planner's `arch-gap`; a resumed run spawns a fresh one, which re-reads `architecture.md`.

<!-- include: design-checks -->
