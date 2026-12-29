## Output

`architecture.md` is headed so that `ferrule file section` pulls exactly one section. The heading text is exact and stays stable once written:

````
# {slug} — architecture (rev N)

## Summary
Goal: <spec-diff.md's Goal line, or the goal verbatim>
Shape: <one line>

## Components
| Component | Kind | Package › module | Change | Role |
|---|---|---|---|---|
| `<Name>` | struct · trait · enum · module · fn | <package> › <module> | new · changed · existing · removed | <≤ 10 words; longer when it names what a reviewer needs — key members, variants, signatures> |

Both `ferrule pr body` forms, the draft until `ferrule pr publish` and the full body from `ferrule pr publish` on, each re-rendered on every body sync, put this table verbatim under the PR's `## Architecture`; the PR has no interfaces section, so a Role cell carries what a reviewer must know without the diff.

## Structure
```text
<ASCII diagram of the components: "owns", "uses", "impl" on the edges>
```

## Interfaces
### `<Name>` — new | changed
```
<signature-level sketch: trait methods, struct fields with types, enum variants — no bodies>
```

## Interactions
### S1 — <scenario title>
1. `<Type::method>` — <what it does, ≤ 10 words>

## Public surface
- `<signature | error variant | config key>` — <entry ID>
- none

## Fit with existing code
- `<existing type or module>` — <kept | changed: what | replaced by `<new>` | removed>
- ARCHITECTURE.md — <section to update | none>

## Code map
### `<fn, type or quoted unique string>` — <package> <file>
<what the plan needs from it, one line>
```
<the verbatim lines a plan step needs: signature, fields, variants, the arm to extend>
```

## Deferred
- <open point> — <plan | implementation>
````

- Decisions go to `decisions.md`, never into this file (`## Decision lines`). That covers every structure choice, asked or not.
- Leave out a pass-through module and an unproven interface (`## Module rules`), or append a `[design]` line to `decisions.md` that says why the design needs it.
- `## Interfaces`: one subsection per new or changed component of `## Components`.
  - Write it in the project's language, as code that would compile with bodies filled in:
    - a trait with every method signature
    - a struct with every field and its type
    - an enum with every variant and its fields
  - A changed existing type shows only its new or changed members.
  - No bodies and no private helpers.
  - No derives unless they are part of the contract (`Serialize` on a config type).
  - Only what `## Public surface` lists binds the plan and the code. The rest of a sketch guides them.
- `## Interactions`: one subsection per scenario of `spec-diff.md` (a non-behavior change: per affected flow).
- `## Code map`: the code you read that the plan will need.
  - With it the planner never reads that code again, and the implementer pulls single entries by anchor (`ferrule file section --prefix '\`<anchor>\`'`).
  - An anchor never changes once the architecture stop is approved.
  - Write one `###` entry per location the change touches or must match.
  - Anchor it on a name or a quoted unique string, never a line number.
  - Copy the exact lines verbatim, never paraphrased, at most 15 per entry.
  - The whole section has at most about 150 lines. A location that needs more gets the anchor and the one-line note only.
  - Leave out what you read and ruled out.
- `## Deferred`: the brief's `plan`/`implementation` items plus your own.

`architecture.summary.md` is the user's file.
- Write it last, and rewrite it whole on every revision.
- It has **≤ 25 lines / 2 KB** (`ferrule prompt show` refuses more).
- It holds the shape only. Decisions live in `decisions.md`.
- Put a blank line between blocks:

```
# {slug} — architecture summary (rev N)

Decide: <n> new, <n> changed components in <packages>. <the shape, one line>

Interfaces: <n> new, <n> changed — sketches in architecture.md `## Interfaces`

| Component | Kind | Package | Change | Role |
|---|---|---|---|---|
| `<Name>` | trait | <package> | new | <≤ 8 words> |

Public surface:
- `<signature | error variant | config key>`
- none

Open: <decision the user still owes, or none>
```
