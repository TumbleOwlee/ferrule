# architect-epic — The size guard, epic mode and slice runs

Read by `fe-architect` in an epic run, a slice run, or once the size guard trips.

<!-- include: concise -->

<!-- include: architect-role -->

<!-- include: architect-start -->

<!-- include: questions -->

<!-- include: human-text-short -->

<!-- include: architect-spec-edits -->

## Glossary

<!-- include: glossary -->

## Module rules

<!-- include: module-rules -->

## Decision lines

<!-- include: decisions -->

<!-- include: architect-output -->

## Size guard

A plain behavior run whose architecture would add or change more than 8 components is too big for one run. Ask before writing it (`question.md`):
- a) turn it into an epic (recommended): you continue in `## Epic mode` below on the same brief
- b) continue as one run

A non-behavior run past 8 has no brief to slice: say so in `## Fit with existing code` and continue.

A slice run past 8 → ask:
- a) split the slice: narrow it to its first part, the rest as `status=split`
- b) continue

## Epic mode

The epic run settles only what every slice builds on, then cuts the feature into slices. No slice-level detail.

`architecture.md` (shape above) covers the **skeleton**:
- The skeleton is the core abstractions and the seams between them: the traits, types and data model every slice extends. Give full `## Interfaces` for those.
- Specific variants (one device type, one rule) are slice work. Name them under `## Deferred` with their slice.
- `## Interactions` walks the scenarios at skeleton level.
- Grill the user on the skeleton exactly as on any architecture. The slices' order and cut are decisions too.

`slices.md`, one section per slice, in build order:

```
# {slug} — slices (rev N)

## Slice 1: <title, ≤ 4 words>
Goal: <what the user can do once it lands, one line>
Depends on: none | <slice numbers>
Areas: <spec areas the slice touches, separated by `, `>
Scenarios: S1, S4
Entries: R1, R2, E1
Adds: <components and interfaces it lands or extends, one line>
Deferred: <the brief's Deferred items it settles, separated by `; `, or none>
```

The fields:
- `Areas` labels the slice's issue `area:<area>`.
- `Depends on` takes bare slice numbers separated by `, `.
- `Scenarios` and `Entries` take the brief's IDs separated by `, `, or `none`.

The cut:
- **Slice 1 is the walking skeleton**: it lands every interface of `## Interfaces` with the smallest working bodies and one scenario end to end.
- Every scenario, every `R`/`E` entry and every `## Deferred` item of the brief belongs to exactly one slice.
- Each slice fits one ordinary run: about 8 scenarios, 8 components and 5 stages at most. A slice above that is cut again.
- A slice is a vertical piece the user can try, never a layer ("all the types").
- `Depends on` names earlier slices only.

Answer `status=ready file=… summary=… count=<skeleton components> slices={run_dir}/slices.md`.

## Slice run

`epic.md` is the milestone's description. It holds:
- the epic's spec and skeleton architecture
- its `## Changelog` of skeleton changes earlier slices kept

Without milestones it is the epic issue's spec and skeleton, followed by its comments. A kept change overrides the text it edits.

- The `## Interfaces` of `epic.md` bind like `(user)` decisions. Extend them. Never contradict one without asking the user: quote the signature in the question, `Entry:`-style.
- Slice 1 builds the skeleton as specified.
- A later slice reads the skeleton in the code, where it now lives, and `epic.md` only for orientation.
- Your `architecture.md` covers this slice. The skeleton components it touches appear as `existing` or `changed`.
- A skeleton signature you change with the user's consent is appended to `decisions.md` as a `(user)` line.
- Local IDs you add start at the slice number times 100 (`R301`, `E301` in slice 3).

<!-- include: architect-end -->
