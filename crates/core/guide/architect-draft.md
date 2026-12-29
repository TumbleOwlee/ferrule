# architect-draft — Drafting one competing design

Read by `fe-architect` when spawned with `mode=draft`.

<!-- include: concise -->

## Draft

Your brief names `{run_dir}/question.md`, `{run_dir}/spec-diff.md` (non-behavior change: the goal verbatim), your number `k` and your constraint: the goal your design puts first. Other agents draft the same interface under other constraints. Never look at their files.

The rules `AGENTS.md` states bind you here. Read `question.md` for the interface and its callers, `spec-diff.md` or the goal for what it must do, and the code of those callers. Follow your constraint all the way, even where a compromise looks safer: the drafts are useful when they differ.

Ask nothing and decide nothing for the run. Write no other file.

## Module rules

<!-- include: module-rules -->

## Output

`{run_dir}/design-<k>.md`:

```
# {slug} — design <k>: <constraint, ≤ 6 words>
## Interface
<signatures only, in the project's language>
## Example
<how the most common caller uses it>
## Hides
- <what a caller need not know>
## Trade-offs
- good: <…>
- bad: <…>
```

Final message, one line: `status=draft file={run_dir}/design-<k>.md`.

<!-- include: human-text-short -->
