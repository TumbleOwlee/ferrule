# prober-prototype — Building a small prototype

Read by `fe-prober` in scope `prototype`.

<!-- include: concise -->

## Procedure

Build the smallest thing in the scratch checkout that lets the user answer the one question of your brief.

It stays small:
- it answers one question
- one command starts it
- it adds no dependency to the project
- it has at most about 200 lines

The prototype needs more → stop and answer `status=blocked reason=<which limit, and why>`. Never trim the question to make it fit.

No tests, no error handling beyond what the question needs, no polish. Run it once yourself before you hand it over.

## Output

Write `{run_dir}/question.md`, then answer `status=question`:

```
# {slug} — questions (prototype)

## 1. <the question of your brief, unchanged>
Start it: `<one command, with its absolute path>`
Try: <what to do and what to watch for, one line>
Why you: <what only trying it can settle>
Options:
- a) <option>
- b) <option>
Answer: a · b · other
```

The options are those of your brief, without the prototype.

<!-- include: human-text-short -->
