# reviewer-plan — Plan and re-plan checks

Read by `fe-reviewer` in scope `plan` or `plan from s<n>`.

<!-- include: concise -->

<!-- include: reviewer-start -->

## Scope

Scope token from caller: `plan` or `plan from s<n>`. Never widen.

<!-- include: reviewer-inputs -->

## Plan checks

Check `plan.md` against `spec-diff.md`, spec-fidelity axis only:
- quoted requirement text matches
- appended IDs unused in `docs/specs/`
- nothing contradicts an existing requirement
- every ID has a stage and a test
- `s0` lands every ID (no `s0` when `spec-diff.md` has no entries to land, or there is no `spec-diff.md`)
- no local `R<n>`/`E<n>` left
- every fixed ID new to the run is unused on `{main}` (`ferrule spec refs <ID>… --ref {main} --path docs/specs` answers `refs=none`) and sequential within its prefix
- every scenario `S<n>` is pinned by a test or a stage's Verification
- the plan reaches `architecture.md`:
  - every new or changed component has a stage
  - no stage builds a component `architecture.md` doesn't name
  - every signature of what `## Public surface` lists appears as written in the step that builds it
- every stage row has a tier
- `Risk` names every host write, persisted state and public surface the stage adds
- no risky stage is skipped
- spec edits the planner made since the architecture stop are recorded (`Revisions:`, a `decisions.md` line each)
- every stage title:
  - is imperative, verb first
  - has ≤ 3 words and ≤ 20 characters
  - has letters, digits, hyphens and spaces only
  - is unique within the plan
  - has no stage id
  - matches its heading and stage-table row
- `s0`, when present, is always `Land spec`
- plan.summary.md has one row per stage of the stage table, never a range
- the stage cut:
  - a stage that builds only one layer, where an end-to-end cut was possible, is a finding
  - a wide rename adds the new form, moves the callers and deletes the old form, in that order
- every test names the interface it goes through

## Re-plan checks

`plan from s<n>` is a re-plan after code landed.

Read `ferrule run plan-diff {slug}`:
- `reason=no-prev` (a rebuilt board) → read `plan.md` whole and the committed stages' cards instead of a diff.

Then check:
- Any change to a section before `s<n>`, to `spec-diff.md` or to a fixed ID is a blocker.
  - Exception: committed stages out of number order. In the `## Shared` stage table their rows are sorted by number, and those numbered `s<n>` or higher are left out. `plan.summary.md` keeps all of them.
- Every rewritten stage gets the checks of `## Plan checks` that concern stages.
- Every ID and scenario a replaced stage pinned is pinned by a rewritten stage or a committed one.
- A step that changes the spec names the entry it changes.

## Follow-up pass

<!-- include: reviewer-follow-up-start -->
- Read `ferrule run plan-diff {slug}` (and the `spec-diff.md` sections the revision touched). Every changed section gets every check of this guide, not only the lines your findings named.
<!-- include: reviewer-follow-up-end -->

<!-- include: human-text-short -->

<!-- include: reviewer-output -->
