Look up facts yourself. Ask only decisions.

- Collect every decision you can state without knowing another's answer into one file.
- A decision that depends on one other decision of the same batch joins it, stated under the answer it assumes (`Assumes:`, that decision's recommended option).
- Ask that one again in the next file only if the user answered the other decision otherwise.
- A decision that depends on two or more answers waits for the next file.
- The file is rewritten whole each time.

One block per decision:

```
## 1. <decision, one line, as a question>
Entry: **<ID>** — <the entry's current text in full>          ← whenever the decision touches a spec entry; one line per entry
Assumes: <n> = <option>                                        ← only for a decision that depends on decision <n> of this batch
Why you: <the decision criterion an agent must not settle alone — ownership, scope, a visible trade-off, a default>
Options:
- a) <option> (recommended: <≤ 1 line why>)
- b) <option>
Costs: a) <files / stages / spec impact> · b) <…>        ← only when options differ
Answer: a · b · other <text>
```

`Why you:` is mandatory. If you cannot fill it with a real criterion, the question is yours to answer:
1. Decide it.
2. Append it as a `(chosen)` line to `decisions.md`.
3. Move on.

When `{run_dir}/diagnosis.md` exists and `ferrule board events {slug} --event stop` prints nothing, no stop has shown the diagnosis yet: the line after the title line is `Diagnosis: <its Cause: text> · {run_dir}/diagnosis.md`.
