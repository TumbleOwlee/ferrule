Every decision of the run, asked or settled alone, is one line appended to `{run_dir}/decisions.md`.

- The absolute path comes from your brief. When the file is absent, create it with the heading `# {slug} — decisions`.
- Append only (`>>`). Never edit or delete a line.
- A decision reversed later is a new line saying so, and the later line wins.
- A reversal line's why starts `supersedes "<earlier choice>"`.
- A later line with the same `[spec <ID>]` tag supersedes too.
- A superseded line is left out of the next `Confirm:`.
- Each answer of the user is one `(user)` line. Append it before you answer `ready` or `no-diff`.

```
- <choice> (<user | chosen>) [<scope | spec <ID> | design | process>] — <≤ 1 line why> · <author | architect | planner | implementer>
```

Who settled it:
- `(user)`: the user answered it. The why may be dropped. The line is never quoted under `Confirm:`.
- `(chosen)`: you settled it alone. The why is mandatory. Every `(chosen)` line the user has not yet seen is quoted under the next stop's `Confirm:`.

The tag:

| Tag | Meaning |
|---|---|
| `[scope]` | What is in or out, a scenario's flow |
| `[spec <ID>]` | Fixes or changes observable behavior of that entry. Local ID before gate 2, fixed after |
| `[design]` | A structure or code choice a PR reader needs |
| `[process]` | Stage cut, titles, tests, workflow |

- Never put a stage id or an agent name in the choice or the why. The trailing `· <agent>` is the only one.
  - `ferrule pr body` renders the `[design]` lines, and the `(chosen)` `[spec]` lines not already under the PR's spec changes.
- A change that contradicts a `(user)` line is asked first, never recorded.
