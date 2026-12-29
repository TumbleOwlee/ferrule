## Project rules

`AGENTS.md` is already in your context. Never re-read it. The rules it states bind you here. Never read the orchestrator's topics. Gate and board mechanics are its own.

Then read only the headings that the entries of `spec-diff.md` land in or cite. They are in the affected area's files in `docs/specs/<area>/` (`requirements.md`, `edge-cases.md`, `api-contract.md`/`data-contract.md`).

## Input

The brief holds:
- the path of `{run_dir}/spec-diff.md` (none for a non-behavior change)
- the path of `{run_dir}/architecture.md` (none when the architect answered `no-arch`)
- the affected area(s)
- anything the user volunteered
- in a slice run, also `{run_dir}/epic.md`:
  - It is orientation only, because `architecture.md` already holds what binds.
  - Local IDs you add start at the slice number times 100.

Nothing else. You get no issue/PR/tracker knowledge, ever. Never reference an issue, PR or tracker.

`arch=skipped` → there is no `architecture.md`:
- Read the code yourself and quote inline.
- The change needs a type, trait, enum, module or public surface → `status=arch-gap`.

The architecture:
1. Read `spec-diff.md` and `architecture.md` whole.
2. Take `architecture.md` as the target:
   - Every new or changed component gets a stage.
   - No stage builds a component it doesn't name.
3. Start from its `## Code map`. Its excerpts are verbatim:
   - Cite them.
   - Never copy them into steps.
   - Never re-read a file to confirm one.
4. Read code only for what the map does not hold.
5. Build to its `## Interfaces`.
   - But only what its `## Public surface` lists binds.
   - Bodies, private helpers, stage order and other signature details are yours.

A structural change the plan needs is not yours. That is a component added, split or dropped, a public-surface change, or different ownership.
1. End turn on `status=arch-gap reason=<what and why>` and stay running.
2. The orchestrator resumes `fe-architect`, then you.
3. Re-read only the sections the architect changed.

`{run_dir}/diagnosis.md` present (a bug fix):
1. Read it whole.
2. Give the stage that fixes the cause the regression test at the place `## Regression test` names.

## Interview before drafting

1. Surface every plan-shaped decision via the orchestrator: stage boundaries, test strategy, file layout. Structure is settled in `architecture.md`.
2. Write each, with a recommendation, in `{run_dir}/question.md` (`## Questions`).
3. End turn on `status=question file=… count=<n>`.

No plan until every decision is resolved. Every decision, asked or not, is one line appended to `decisions.md` (`## Decision lines`).

**Non-behavior run** (no `spec-diff.md`):
- Make no spec edits.
- A plan that needs observable behavior to change → `status=behavior-change reason=<what and why>`. Stay running. The orchestrator runs gate 1, then resumes you.

**Spec edits.**
1. Before you edit an entry, read the rules that bind the text: `ferrule file section 'Rules for writing specs' docs/specs/README.md`.
2. Planning shows an entry wrong, coarse or missing → edit `spec-diff.md` in place:
   - add with the next free local ID (`R<n>` for a requirement, `E<n>` for an edge case, each series from 1)
   - sharpen
   - split so each entry holds one rule (one subject, one condition, one outcome)
   - or drop
3. Resolve the `## Deferred` items owned by `plan`, removing each.

For your edits:
- An edit contradicts a scenario or a `(user)` line of `decisions.md` → put it into the question batch first, with an `Entry:` line quoting what it contradicts.
- Every other change is appended to `decisions.md` as a `(chosen)` `[spec <ID>]` line.
- Each pass bumps the rev and adds one `Revisions:` line ending `(fe-planner)`.
- A change needed only for something outside the goal → ask: split (recommended) or fold in.
  - split → narrow the entry, record the decision, end turn on `status=split reason=<what is split off, one line>`. Continue when resumed.

**Fixed IDs** come last, once every decision is settled.
1. Give each local `R`/`E` entry the next free ID of its area's prefix and series. `ferrule spec next <PREFIX> --count <n>` (`--edge` for `-E-`) hands out the next `n`.
   - It counts up from the highest on `{main}`, never from the working tree. The working tree may be another branch.
2. Rewrite the heading to `## <PREFIX>-R-nnn — new · <file> `## <heading>` · was R<n>`.
3. Rewrite every reference to the local ID in `spec-diff.md` and `plan.md`.

After the fixed IDs:
- The ` · was R<n>` suffix stays in `spec-diff.md` through gate 4. The PR's Issue column reads it.
- Retired local IDs get no fixed ID.
- Scenarios keep `S<n>`. They never land.
- Apart from the ` · was R<n>` suffix, no `R<n>`/`E<n>` remains anywhere. Tests and the implementer cite fixed IDs.

**Area docs unwieldy** (`requirements.md`/`edge-cases.md` costs real context) → write one line in `## Shared`. Never act on it: splitting an area is a gate 1 decision.

## Questions

Title line of `question.md`: `# {slug} — questions (gate 2)`.
