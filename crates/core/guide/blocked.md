# blocked — Questions, blocked stages, refused pushes, failed PR updates and conflicts

## Question and blocked stage

- `status=question` → `ferrule guide show question`, headed with the stage id. The answers go to the same implementer.
- `status=blocked` → one stop, the card stays where it is: `ferrule prompt render {slug} blocked --stage s<n> --reason <reason>`.
  - `1: a <text>` → relayed to the same implementer
  - `1: b` → `ferrule guide show replan`, the reason verbatim
  - `1: c` → the run halts, the board stays for `ferrule guide show resume`
- A blocked reason that suggests `--adopt <sha>` takes this same stop with its standard options. `1: a` relays to the same implementer, which runs `ferrule stage commit <card> --adopt <sha>` and reports `status=committed`. The adopted commit then takes the stage checks, `ferrule stage tier` and its review point like any commit.
- A diverged push refusal → one stop, the card stays where it is: `ferrule prompt render {slug} blocked --local <sha> --remote <sha>`, the heads from the refusal line.
  - The stop says to rebase through ferrule or merge through ferrule, or resolve it outside ferrule and record it with the rebase or merge command, and never force-push by hand.
  - `<remote>` below is the refusal line's `remote=` head.
  - `1: a` → `ferrule run rebase {slug} --onto <remote>`, then `ferrule pr push {slug}`
  - `1: b` → `ferrule run merge {slug} --base <remote>`, then `ferrule pr push {slug}`
  - `1: c` → `ferrule pr push {slug}` again, the same refusal returning to the same stop
  - `1: d` → the run halts, the board stays for `ferrule guide show resume`
- A sha push refusal → one stop, the card stays where it is: `ferrule prompt render {slug} blocked --mismatch <why>`, `<why>` from the refusal line's `mismatch=`.
  - The stop says the push stays refused until a stage commit lands on top of the current head.
  - `1: a` →
    1. The refused stage's flow goes on past its push, per the *Stage steps* of `stages`.
    2. Then take the first stage in plan order whose card has no `commit=` (`ferrule board show {slug}`).
    3. Its implementer is resumed when the card is `inprogress`, else started per the *Stage rules* of `stages`.
    4. `ferrule pr push {slug}` after its commit.
  - `1: b` → `ferrule pr push {slug}` again, the same refusal returning to the same stop
  - `1: c` → the run halts, the board stays for `ferrule guide show resume`
  - A merge of the base made by hand is recorded with `ferrule run merge {slug}`, then pushed with `1: b`.
- A failed PR update (`push=done … pr-body=failed reason=<why>`) → one stop, the card stays where it is: `ferrule prompt render {slug} blocked --pr-body <why>`.
  - `1: a` → with `reason=too-large`, first resume the agent that wrote the text the `hint=` names. Then `ferrule pr push {slug}` again, the same failure returning to the same stop.
  - `1: b` → go on with the step after the push, in the guide that asked for the push (`stages`, `stage-review`, `gate3`, `gate4`, `feedback` or this one). The next push tries again.
  - `1: c` → the run halts, the board stays for `ferrule guide show resume`.

### Conflicts

- `rebase=conflict paths=<n>` → resume the implementer. Brief it with the card of the stage whose `commit=` is the newest on the run's cards (`ferrule board events {slug}`), the line and the worktree. It resolves the conflict and answers `status=rebased stage=s<n>`.
- `status=rebased` → the same `ferrule run rebase {slug}` again, with the same base (`--onto` as the first run named it), then `ferrule pr push {slug}`. A `rebase=refused` line → its `hint=` names the fix.
- `merge=conflict paths=<n>` → resume the implementer. Brief it with the card of the stage whose `commit=` is the newest on the run's cards (`ferrule board events {slug}`), the line and the worktree. It resolves and stages the conflict and answers `status=merged stage=s<n>`.
- `status=merged` → the same `ferrule run merge {slug}` again, with the same base, then `ferrule pr push {slug}`. A `merge=refused` line → its `hint=` names the fix.
