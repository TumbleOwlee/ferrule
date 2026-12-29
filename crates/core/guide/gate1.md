# gate1 — The brief: grilling, early stops, approval

## Gate 1 — brief

`fe-author` grills the user and drafts the brief, `spec-diff.md`.

- The user decides. The orchestrator relays.
- The brief is best effort. It covers scope, scenarios, the user-visible flow and the edge cases the user cares about.
- Everything else lands under `## Deferred` with an owner.

### Start

1. Run `ferrule run preflight` first.
   - `preflight=refused` → stop and relay its `hint=` to the user. No card is made.
2. Then run `ferrule run init {slug} [--issue <n>]`, before you spawn `fe-author`. It makes the parent card and `{run_dir}/`.
   - With a named issue it also writes the issue's body (`request.md`).
   - When ferrule wrote that issue, it also writes the brief it carries (`issue-spec.md`).
   - `init=done … kind=slice milestone=<m> slice=<k>` (without milestones: `kind=slice epic=<e>`) → the issue is a slice: read `ferrule guide show epic` first.
   - `init=refused reason=blocked issue=<n> blockers=<list> [unreadable=<k>]` → the slice has open blockers. Ask the user. Name the blockers and any `unreadable` count, the blockers the host does not show.
     - Approved → rerun `ferrule run init {slug} --issue <n> --start-blocked`.
     - Declined → no run. The refusal left no card.
3. **Bug:** a `/fe-feature` run whose goal or named issue describes wrong behavior of what exists → read `ferrule guide show diagnosis` once the card exists, before you spawn `fe-author`. `/fe-request` skips this.
4. Spawn `fe-author` with:
   - the user's goal verbatim
   - the affected area(s)
   - `{run_dir}/`
   - the issue number, when the user named one ("take issue #n", on Jira "take issue KEY-1"). It is the request and the reuse candidate of `ferrule guide show issue`.

### Answer

- `status=question` → relay the question and the answer without comment.
- `status=ready`, `status=no-diff` or `status=ready size=epic` → `ferrule gate next {slug} gate1 <status line>`. Its `next=` decides by the brief's size.
  - `no-diff`: the spec already covers the goal. The file names the violated requirements.
  - `size=epic`: the brief is too big for one run.

### Next

- `next=stop` → `ferrule prompt render {slug} gate1`. For an epic, add `--epic --reason <the author's reason>`.
  - Change requested → relay it to the same agent.
  - Approved → `ferrule gate approve {slug} gate1`, then `ferrule guide show architecture`.
  - An epic, option 1 → `ferrule gate approve {slug} gate1 --epic`, then `ferrule guide show epic`. The approval records `kind: epic`. It is refused once the run is past gate 1.
  - An epic, option 2 (single run) → as a plain stop.
- `next=arch` → no stop: spawn the architect (`ferrule guide show architecture`).
  - The user approves the brief at the architecture stop.
  - Its option 1 (stop at the plan too) is `ferrule gate approve {slug} arch --plan-stop`.
- `next=plan` → no stop: run the printed `ferrule board set` (`arch=skipped`), then `ferrule guide show gate2`. The user approves the brief at gate 2's stop.

Keep the agent alive. `ferrule guide show issue`, `ferrule guide show spec-changes` and gate 4 use it.
