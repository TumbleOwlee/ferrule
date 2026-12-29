**`plan.md`:**
- stage scope → `ferrule file section 'Shared' {run_dir}/plan.md`, then one batched call for the in-scope stages' sections: `ferrule file section --prefix 'Stage s<n>:' [...] {run_dir}/plan.md`
- `branch`/`plan` scope → whole file
- The plan is the authority on what a stage was to do. Never re-derive intent from the diff.

**`spec-diff.md`:** its headings are `## <ID>` and `## S<n>` (scenarios).
- Stage scope → the in-scope stage sections' ID→test tables name the IDs. Read them in one batched call: `ferrule file section '<ID>' [...] {run_dir}/spec-diff.md`, plus the `## S<n>` sections a changed entry serves.
- An ID the diff cites, that no in-scope table lists and no `spec-delta` line adds, is a finding when it is scope creep.
- A plan bookkeeping gap is no finding. Such a gap is an ID→test or stage table missing or misnaming a test, ID or file.
- `branch`/`plan` scope → whole file.

**`epic.md`** (slice run only, given by the caller):
- Read the epic's skeleton `## Interfaces`, then its kept changes, which override. They are the `## Changelog` or the epic's comments.
- Architecture conformance also checks the skeleton. A skeleton signature the slice changed without a `(user)` line in `decisions.md` → `Needs user`.

**`architecture.md`** (absent when the run had no architecture step, then skip the axis):
- stage scope → `## Components`, `## Interfaces`, `## Public surface`
- `branch`/`plan` scope → whole file

**`decisions.md`** holds the run's decisions, one line each. The `(user)` lines bind like approved text.
