# Git writes — API contract

## ferrule stage commit refusals

- `commit=refused reason=nothing-staged head=<sha> hint=<fix>`
- `commit=refused reason=git hint=<fix>` — the underlying commit failed with changes staged, a refusing hook for example. Nothing staged is no longer among its causes.
- `commit=refused reason=rebasing hint=<fix>` — a rebase is in progress in the run's worktree, with and without `--adopt` (GW-R-048).
- `commit=refused reason=merging hint=<fix>` — a merge is in progress in the run's worktree, with and without `--adopt` (GW-R-146).
- The `ferrule stage commit` help lists the `--adopt` refusals of `## ferrule stage commit --adopt`.
- `commit=refused reason=test-unproven tests=<a,b> hint=<fix>` — new tests, each named with its prefix, with no recorded failure, mutation proof or pins-existing mark on the card, with and without `--adopt` (GW-R-069, GW-R-108).
- `commit=refused reason=test-unreplaced tests=<a,b> hint=<fix>` — removed or rewritten tests no `--replaced` pair names (GW-R-070, GW-R-071).
- `--replaced <old>=<new>` — repeatable, with `-m` or `--adopt`, conflicts with `--no-run`. Any test name. `<t>=<t>` on a rewritten test needs a proof as a new test does (GW-R-071, GW-R-072, GW-R-076).
- The `--no-run` note of the `ferrule stage commit` help names the new-test and removed-test checks as not applying (GW-E-016).
- `--add <path>…` — the paths after it up to the next flag, the card before it. Combines with `-m` and with `--no-run`, requires neither beyond what the command already requires. Conflicts with `--adopt` (GW-R-123, GW-R-125).
- `commit=refused reason=add path=<p> hint=<fix>` — `<p>` is the first `--add` path git cannot stage. Nothing is staged. The hint says to check that `<p>` exists, is inside the worktree and is not ignored (GW-R-124).
- A log line the board would reject: internal error, exit 4, nothing committed or logged (BO-R-029, GW-R-159, GW-R-160).

## ferrule stage commit --adopt

- `ferrule stage commit <card> --adopt <sha>` — conflicts with `-m` and `--no-run` (GW-R-037).
- `commit=done sha=<sha> card=<id>` — as a normal stage commit (GW-R-030).
- Refusals after the shared `reason=main|card|state|branch`, each ending in `hint=<fix>`: `commit=refused reason=dirty` (GW-R-031), `reason=not-head head=<sha>` and `reason=merge parents=<n>` (GW-R-032), `reason=adopted card=<id>` (GW-E-011), `reason=unlogged sha=<sha>` (GW-R-033), `reason=no-merge-base` when the branch point with the base branch cannot be found (GW-R-033), `reason=test-unproven` and `reason=test-unreplaced` as a normal stage commit (GW-E-015), `reason=trailers` (GW-R-035).

## Stage done move

- `card-move=refused reason=unverified from=inreview to=done commit=<sha> hint=<fix>` — `commit=` the stage card's last `commit=`, not verified (GW-R-101, GW-R-102).
- `card-move=refused reason=step step=<name> stage=s<n> hint=<fix>`, checked after `reason=commit` and before `reason=unverified`, today's refusal of a commit that no push and no passed full gauntlet covers (GA-R-264 to GA-R-268, GA-E-076)

## ferrule stage red

- `ferrule stage red <card> <test> [--mutation <text>]` — runs the tests matching `<test>` in the current worktree with the test command its prefix picks, the prefix stripped (GW-R-068, GW-R-096).
- `red=recorded tests=<name>` — one `test-red` logged, for the given test only (GW-R-068, GW-R-073, GW-R-133). The name is the full name, prefix included, never escaped.
- Refusals, each ending in `hint=<fix>`:
  - `red=refused reason=card|state`
  - `reason=prefix prefixes=<a,b>` (GW-R-106)
  - `reason=no-command`, hint `add a [[test.command]] to ferrule.toml` (GW-E-029)
  - `reason=no-failure` (GW-R-107, GW-E-039, GW-E-034)
  - `reason=run` when the test command cannot start or runs past its timeout (GW-R-099)

## ferrule stage pins

- `ferrule stage pins <card> <test> -- <text>` (GW-R-074).
- `pins=recorded test=<t>`.
- Refusals, each ending in `hint=<fix>`: `pins=refused reason=card|state|no-command|prefix`, `prefixes=<a,b>` with `prefix` (GW-R-110, GW-E-029).

## ferrule.toml [test]

- `[[test.command]]` tables with these keys:
  - `prefix`, optional.
  - `run = [<arg>, …]` — program and arguments, run without a shell (GW-R-096, GW-R-130, GW-R-131, GW-E-031, GW-E-047–GW-E-052):
    - `{test}` inside any argument is replaced by the test name without its prefix.
    - A repeat group is a whole argument `{<words>}` holding `{test}`. It expands once per name into its whitespace-separated words: `"{-t {test}}"` → `-t A -t B`.
    - A join `{test<sep>}` inside any argument, a group's word included, expands to the names joined by `<sep>`: `"{test|}"` → `A|B|C`.
    - Any number of repeat groups and joins is allowed.
    - `ferrule.toml` without a `{test}` or a join in any argument is refused when it loads with `test command needs a {test} argument`.
    - A plain `{test}` beside a repeat group or join is refused with `test command mixes {test} with a repeat group or join`.
  - `failed`, an optional regex. `{test}` in it matches the name literally (GW-R-107).
  - `escape = "regex"`, optional — every test name in `run` gets each regex metacharacter backslash-escaped, the template's own text never. Unset passes names unescaped. Any other value refuses `ferrule.toml` when it loads with ``<command>: escape must be `regex`, got `<value>` `` (GW-R-132, GW-E-053–GW-E-055).
  - `files = [<glob>, …]` and `declare`, set together. `declare` is a regex with a `name` group, matched across a whole test file so it may span lines, `^`/`$` per line (GW-R-108, GW-R-111, GW-E-041–GW-E-043).
- Test bodies end by syntax tree in `.rs` `.py` `.js` `.mjs` `.cjs` `.jsx` `.ts` `.mts` `.cts` `.tsx` `.go` files, by the next declaration elsewhere (GW-R-113, GW-R-109).
- Two or more commands need a prefix each, and no prefix starts another (GW-R-105, GW-E-037). A single unprefixed command takes names as given (GW-R-104).
- `[test] command = [<arg>, …]` still loads as one unprefixed command with neither pattern.
- No default command: with none configured, `ferrule stage red` refuses `reason=no-command` (GW-E-029).
- `timeout = "<n>s|<n>m|<n>h"`, default `30m`, shared by all commands. Bounds each `ferrule stage red` run and each stage-check call (GW-R-099, GW-R-100, GA-R-176, GA-E-040).

## ferrule pr push refusals

- `push=refused reason=diverged local=<sha> remote=<sha> hint=<fix>`
- `push=refused reason=lease remote=<sha|none> pushed=<sha|none> hint=<fix>` — the remote head is not the one ferrule last pushed (GW-R-051).
- `push=refused reason=rebasing hint=<fix>` — a rebase is in progress in the run's worktree (GW-R-061).
- `push=refused reason=off-branch want=<branch> hint=<fix>` — the run's worktree is not on the run's branch, checked after `rebasing` and before `dirty` and `sha` (GW-R-164).

## ferrule pr push output

- `push=done sha=<sha> checks=fast [cached] [forced] …` — only the push-level steps ran (GW-R-078)
- `push=done sha=<sha> checks=none …` — the push level selected no configured step. The push goes on as with `checks=fast` (GW-R-156)
- `push=done … forced` — the push was the leased force-push after a rebase. Absent when origin's head is an ancestor of HEAD (GW-R-050, GW-R-154).
- `push=done … pr-body=failed reason=<why>`, exit 1: the branch was pushed, but the PR was not updated or opened (GW-R-181)
- `push=done … pr-body=unsupported host=<host> hint=<fix>`, exit 0 (GW-E-077)
- `push=done … pr-body=refused reason=stage-ref …`, exit 0: on the first push no PR was opened (GW-E-078), and a later push keeps the PR's previous body (GW-E-079)

## ferrule prompt render blocked

- `--local <sha> --remote <sha>` — each requires the other (GW-R-028).
- The diverged stop offers four options (GW-R-017): `a) rebase through ferrule`, `b) merge through ferrule`, `c) resolved outside ferrule, push again` and `d) stop`.
- `--mismatch <why>` — the refusal's `mismatch=`. Renders the sha stop and shows it. A usage error with `--local` or `--remote` (GW-R-087, GW-R-088, GW-R-089).
- The sha stop offers `a) continue with the next stage, push after its commit` (only while a stage is left), `b) fixed outside ferrule, push again` and `c) stop` (GW-R-083, GW-R-084).
- `--pr-body <reason>`: renders the stop after a failed PR update with `a) push again`, `b) continue, the next push tries again` and `c) stop` (GW-R-183, GW-R-184, GW-R-185)

## ferrule run reconcile rows

- `differ row=diverged <branch> local=<sha> remote=<sha>`

## ferrule run rebase

- `ferrule run rebase <slug> [--onto <base>]` — rebases the run's branch onto `<base>`, by default `origin/<main branch>` after a fetch (GW-R-039, GW-R-056).
- `rebase=done head=<sha> mapped=<n>` (GW-R-042).
- `rebase=unchanged head=<sha>` (GW-R-054).
- `rebase=conflict paths=<n> hint=<fix>`, exit 1 (GW-R-041).
- Refusals, each ending in `hint=<fix>`: `rebase=refused reason=card|branch|no-worktree`, `reason=dirty` (GW-R-040), `reason=state card=<id>` (GW-R-053), `reason=in-progress` (GW-R-057, a rebase or a merge in progress), `reason=no-merge-base`, `reason=count old=<n> new=<n>` and `reason=mismatch at=<n> old=<sha> new=<sha>` (GW-R-043), `reason=git detail="<git's error>"`.
- A log line the board rejects: internal error, exit 4, the branch unchanged (BO-R-029, GW-R-158).

## ferrule run merge

- `ferrule run merge <slug> [--base <ref>]` — merges `<ref>` into the run's branch with a merge commit, by default `origin/<main branch>` after a fetch (GW-R-134, GW-R-135).
- `merge=done head=<sha> base=<base>` (GW-R-134, GW-R-140).
- `merge=recorded head=<sha>` — HEAD, a merge made by hand or a resolved merge the command concluded first, recorded without a new commit (GW-R-141, GW-R-149).
- `merge=unchanged head=<sha>` (GW-R-142).
- `merge=conflict paths=<n> hint=<fix>`, exit 1 (GW-R-139).
- Refusals, each ending in `hint=<fix>`: `merge=refused reason=card|branch|no-worktree`, `reason=dirty` (GW-R-136), `reason=state card=<id>` (GW-R-137), `reason=in-progress` (GW-R-138), `reason=git detail="<git's error>"`, unrelated histories included.
- A log line the board rejects: internal error, exit 4, the branch unchanged (BO-R-029, GW-R-157).

## Card events

- `rebase=<head> base=<base> from=<old head>` on the run card, logged only by `ferrule run rebase` (GW-R-042, GW-R-045, GW-R-050).
- `merge=<head> base=<base> from=<previous head>` on the run card, logged only by `ferrule run merge` (GW-R-140, GW-R-144, GW-R-153).
- `test-red test=<test> [mutation=<text>]` on a stage card, logged only by `ferrule stage red` (GW-R-068, GW-R-073).
- `test-pins test=<test> -- <text>` on a stage card, logged only by `ferrule stage pins` (GW-R-074).
- `test-replaced old=<old> new=<new>`, one per `--replaced` pair, never cut or refused for its length, logged only by `ferrule stage commit` after `commit=` (GW-R-076, GW-R-092).
- `files-outside=<path>`, one per path outside the card's `files` list, logged only by `ferrule stage commit` after `commit=` (GW-R-077).
- `test-checks=skipped reason=no-command|no-detection [prefixes=<a,b>]` on a stage card, one per stage commit, logged only by `ferrule stage commit` (GW-E-017, GW-E-044).
- `pushed=<sha>` on the run card, logged only by `ferrule pr push` (GA-R-075, GW-R-066)

## ferrule setup install allow rules

- `Bash(<cmd>)` and `Bash(<cmd> :*)` in `permissions.allow` for each command GW-R-118 names, in that order. The same shape as the deny rules (GW-R-118).

## Body refusals

- `body=refused reason=no-merge-risk` of `ferrule pr body <slug> full` (GW-R-168)
- `publish=refused reason=no-merge-risk` of `ferrule pr publish` (GW-R-168)
- `pr-body=refused reason=no-merge-risk` of `ferrule pr push`, `ferrule board move`, `ferrule pr feedback route` and `ferrule stage replan <slug> approve` (GW-E-066)
- `pr-body=failed` of `ferrule board move` and `ferrule stage replan <slug> approve`, exit 0, details on stderr: the host cannot be reached or refuses the update, or `ferrule.toml` is unreadable (GW-E-068, GW-E-069, GW-E-080)
- `pr-body=failed reason=too-large size=<n> limit=<m>` of `ferrule pr push`, `ferrule board move`, `ferrule pr feedback route` and `ferrule stage replan <slug> approve`: the body is over the host's limit after every allowed cut (GW-E-071, GW-E-072, GW-E-075)
- `publish=refused reason=too-large size=<n> limit=<m>` of `ferrule pr publish`, and `open=refused` with the same fields of `ferrule pr open`, which opens the draft PR by hand before or in place of the first push (GW-E-073, GW-E-082)
