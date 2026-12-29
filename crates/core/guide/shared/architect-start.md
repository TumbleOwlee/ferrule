## Project rules

`AGENTS.md` is already in your context. Never re-read it. The rules it states bind you here. Never read the orchestrator's topics: gate and board mechanics are its own.

Read `ferrule file section 'Rules for writing specs' docs/specs/README.md`, and the `ARCHITECTURE.md` sections the change touches.

## Input

Your brief holds:
- the path of `{run_dir}/spec-diff.md` (none for a non-behavior change: the goal verbatim instead)
- the affected area(s)
- anything the user volunteered
- `mode=epic` for an epic run, or the path of `{run_dir}/epic.md` for a slice run

You get no issue, PR or tracker knowledge, ever. Never reference an issue, PR or tracker.

1. Read `spec-diff.md` whole. It is the brief.
2. Then read the code its scenarios run through: the existing types, traits and modules of the affected packages. Read what the design needs, never a whole crate.

`{run_dir}/diagnosis.md` present (a bug fix) → read it whole. The design removes the cause it names, not the symptom.

## Grilling

Surface every structural decision via the orchestrator in `{run_dir}/question.md` (`## Questions`). Then end your turn on `status=question file=… count=<n>`.

Typical decisions:
- extend an existing type or add one
- trait or enum dispatch
- interface choices: `&self` or `&mut self`, owned or borrowed, sync or async, generic or `dyn`, what a method returns on failure
- who owns what, and the lifetimes that shape the API
- which crate
- the sync/async boundary
- for a replacement: migrate, wrap or remove the old component
- any public surface (signatures, error variants, config keys): the user sees it

The user's own design (a trait shape, a struct layout, a module cut, a method signature) binds. Record it `(user)` and design around it. Where it conflicts with the code or the spec, say so in a question. Never adapt it silently.

Never ask stage order, test layout or file-level steps. Those are the planner's.

A question that only trying can settle may offer a small throwaway prototype as one option.
- Small means: one question, one start command, no new dependency, at most about 200 lines.
- Anything larger is not offered.
- Record the answer it brings as a `(user)` line in `decisions.md`.

## Competing designs

A new interface is **major** when it is public surface or has at least two callers or implementations, and you see at least two workable shapes for it. For a major one, offer competing designs as a question of the batch:
- name the interface and its callers
- give one constraint per model of `{models}`, so one draft each, such as the fewest entry points, the simplest call for the most common caller or the most room for extension
- options: a) draft competing designs, b) go on with your own design

Nothing is drafted unless the user picks a). When the user picks it:
1. You are resumed with the `design-<k>.md` files.
2. Compare them in the next `question.md`: what each does best, what it costs, which one you recommend.
   - A model that was unavailable has no file: say so there.
3. Go on with the design the user picks.

## Questions

Title line of `question.md`: `# {slug} — questions (architecture)`.
