# Git writes

## Nothing staged

**GW-R-001** — `ferrule stage commit` with nothing staged refuses with `reason=nothing-staged head=<sha>`, never `reason=git`.

**GW-R-002** — The nothing-staged refusal on a dirty worktree, untracked files included, has a hint saying `git add` was forgotten.

**GW-R-003** — The nothing-staged refusal on a clean worktree has a hint saying the changes may already be committed.

**GW-R-004** — `ferrule stage commit --no-run` applies the nothing-staged check.

**GW-R-005** — The `ferrule stage commit` help lists the nothing-staged refusal.

**GW-R-006** — The implementer guide directs a clean-worktree nothing-staged refusal to `status=blocked` with `head=` and a suggestion of `ferrule stage commit <card> --adopt <head>` in the reason.

**GW-R-026** — The `--no-run` note of the `ferrule stage commit` help names the nothing-staged check as applying.

**GW-R-123** — `ferrule stage commit` with paths to stage stages them before the nothing-staged check and the commit.

**GW-R-124** — `ferrule stage commit` naming a path git cannot stage refuses with `reason=add path=<p>`, the first such path, and stages and commits nothing.

**GW-R-125** — `ferrule stage commit --add` conflicts with `--adopt`.

**GW-R-126** — `ferrule stage commit` refused with `reason=main`, `reason=rebasing`, `reason=card`, `reason=state` or `reason=branch` stages none of the `--add` paths.

**GW-R-127** — The implementer guide directs staging through `ferrule stage commit`'s path-staging option.

**GW-R-128** — The implementer guide states that a separate `git add` is never chained with `&&` or a `cd` into the `ferrule stage commit` call.

**GW-R-129** — The implementer guide directs checking `git status` before a `status=blocked` report states that anything is staged.

## Adopted commit

**GW-R-030** — `ferrule stage commit <card> --adopt <sha>` logs `commit=<sha>` on the card as a normal stage commit would, creating no commit and leaving the commit's message and history unchanged.

**GW-R-031** — `--adopt` refuses unless the card is `inreview`, the worktree is clean and it is on the run's branch.

**GW-R-032** — `--adopt` refuses unless `<sha>` is the branch's HEAD with exactly one parent.

**GW-R-033** — `--adopt` refuses unless every commit from the branch point with the base branch up to HEAD^ is logged as `commit=` on one of the run's cards.

**GW-R-035** — `--adopt` refuses a commit whose message carries attribution trailers, with a hint to amend the commit if it has not been pushed.

**GW-R-036** — An adopted commit goes through the same push checks, stage checks and review tier as a commit made by `ferrule stage commit`.

**GW-R-037** — `ferrule stage commit` requires `-m` unless `--adopt` is given, and `--adopt` together with `-m` or `--no-run` is a usage error.

**GW-R-038** — The `blocked` guide routes a nothing-staged blocked reason to the blocked stop with its standard options, so answering `a` resumes the stage to adopt the commit.

## Diverged push

**GW-R-007** — `ferrule pr push` refuses with `local=` and `remote=` when the remote branch's head is not an ancestor of the local head, unless a rebase was recorded in the run since its last push.

**GW-R-008** — Only exit code 1 from `git merge-base --is-ancestor`, run after `git fetch`, counts as diverged, never git's error text.

**GW-R-009** — The divergence check runs before the fast checks, so a diverged refusal runs none of them.

**GW-R-010** — A branch that `git ls-remote --exit-code` reports missing from the remote is pushed as a normal first push.

**GW-R-011** — A divergence check that cannot complete for any reason lets the fast checks and the push go on.

**GW-R-012** — `ferrule pr push --no-run` applies the same divergence check and gives the same refusal fields.

**GW-R-013** — The diverged refusal's hint names the rebase and merge commands as the ways to resolve it in a run and says never to force-push by hand.

**GW-R-021** — In a run, the `reason=dirty` and `reason=sha` refusals take precedence over the diverged refusal.

**GW-R-022** — A divergence check still unfinished after 60 seconds counts as one that cannot complete.

**GW-R-025** — A divergence check runs with git's terminal credential prompt turned off, so a remote asking for credentials counts as one that cannot complete.

**GW-R-029** — A divergence check that reaches the 60-second limit of GW-R-022 leaves none of the processes it started running once it returns.

## Diverged routing

**GW-R-014** — The stages guide sends a diverged refusal to the blocked stop and suggests no re-plan.

**GW-R-015** — The blocked stop for a diverged refusal shows the `local=` and `remote=` heads.

**GW-R-016** — The blocked stop for a diverged refusal says to rebase or merge through ferrule or resolve it outside ferrule and record it with the rebase or merge command, and never to force-push by hand.

**GW-R-017** — The blocked stop for a diverged refusal offers only `a) rebase through ferrule`, `b) merge through ferrule`, `c) resolved outside ferrule, push again` and `d) stop`.

**GW-R-018** — `ferrule run reconcile` reports a diverged branch as a `differ` row with `local=` and `remote=`, using the same check as `ferrule pr push`, unless a rebase was recorded in the run since its last push.

**GW-R-019** — `ferrule run reconcile` adds no diverged row when the check cannot complete.

**GW-R-020** — The resume guide states that a diverged row is resolved with the rebase or merge command or outside ferrule, never by a force-push by hand.

**GW-R-023** — `ferrule run reconcile --local` does not run the divergence check.

**GW-R-024** — `ferrule prompt render blocked` renders the diverged stop when given `--local` and `--remote`.

**GW-R-027** — The diverged stop names no stage.

**GW-R-028** — `ferrule prompt render blocked` given only one of `--local` and `--remote` is a usage error.

**GW-R-152** — The `blocked` guide answers the diverged stop's merge option by running the merge command with the refusal's `remote=` head as the base, then `ferrule pr push`.

**GW-R-155** — The `blocked` guide answers the diverged stop's rebase option by running the rebase command with the refusal's `remote=` head as the base, then `ferrule pr push`.

## Sha routing

**GW-R-082** — The stages guide sends a `reason=sha` push refusal to the sha stop and suggests no re-plan.

**GW-R-083** — The sha stop offers only `a) continue with the next stage, push after its commit`, `b) fixed outside ferrule, push again` and `c) stop`.

**GW-R-084** — The sha stop omits option `a`, keeping the letters `b` and `c`, when every stage card of the run has a `commit=` logged.

**GW-R-085** — The sha stop says the push stays refused until a stage commit lands on top of the current head.

**GW-R-086** — The sha stop names no stage.

**GW-R-087** — `ferrule prompt render blocked` renders the sha stop when given `--mismatch`.

**GW-R-088** — `ferrule prompt render blocked` given `--mismatch` together with `--local` or `--remote` is a usage error.

**GW-R-089** — The sha stop shows the refusal's `mismatch=` reason.

**GW-R-090** — The `blocked` guide sends the sha stop's `1: a` to the first stage in plan order whose card has no `commit=`, with `ferrule pr push` after its commit.

**GW-R-091** — The `blocked` guide sends the sha stop's `1: b` to `ferrule pr push` again.

**GW-R-151** — The sha stop says a merge of the base made by hand is recorded by running the merge command, then pushing again.

## Rebased branch

**GW-R-039** — A ferrule command rebases the run's branch onto a named base, moving only the commits from the branch point with the base branch up to HEAD.

**GW-R-040** — The rebase command refuses when the run's worktree has uncommitted changes, untracked files included.

**GW-R-041** — A rebase that hits a conflict is left in progress, and the command's output says to resolve the conflict, stage the files and run `git rebase --continue`, then run the rebase command again.

**GW-R-042** — Once the rebase completes, every commit logged as `commit=` on a stage card of the run between the branch point and the old head is mapped to the rebased commit at the same position, and that commit is appended to the same card as a new `commit=`, in the old order, its old `commit=` lines kept.

**GW-R-043** — The mapping refuses, logging no `commit=`, when the commits from the branch point with the base up to the newest `commit=` logged on the run's cards differ from those up to the rebased HEAD in count, order or commit message, merge commits left out of both.

**GW-R-044** — Only committed stages are mapped. A stage not yet committed commits on the rebased branch as usual.

**GW-R-045** — A mapped rebase makes the last `gauntlet=pass` no longer count, so a gate 3 still ahead runs the gauntlet on the rebased head.

**GW-R-046** — A mapped rebase leaves the stages' approved reviews in place.

**GW-R-047** — A rebase aborted with `git rebase --abort` leaves the branch and the stage cards as before and logs nothing.

**GW-R-048** — `ferrule stage commit <card>` refuses while a rebase is in progress in the run's worktree, with and without `--adopt`.

**GW-R-049** — `ferrule run reconcile` checks each stage's last `commit=`, so it reports clean after a mapped rebase.

**GW-R-050** — `ferrule pr push` in a run with a rebase recorded since its last push force-pushes with a lease on the remote head ferrule last pushed when origin's branch head is not an ancestor of HEAD.

**GW-R-154** — `ferrule pr push` in a run with a rebase recorded since its last push pushes without force when origin's branch head is an ancestor of HEAD.

**GW-R-051** — The force-push refuses, pushing nothing, when the remote head is not the one ferrule last pushed.

**GW-R-052** — The resume guide names the rebase and merge commands for a run whose PR conflicts with its base.

**GW-R-053** — The rebase command refuses, changing nothing, while a stage card of the run is `inprogress`.

**GW-R-054** — The rebase command logs nothing and says the branch is unchanged when the newest `commit=` logged on the run's cards is already on the branch after the rebase.

**GW-R-055** — `ferrule pr push --no-run` never force-pushes.

**GW-R-056** — Without a named base, the rebase command fetches the main branch from origin and rebases onto `origin/<main branch>`.

**GW-R-057** — The rebase command refuses, changing nothing, while a rebase or a merge is already in progress in the run's worktree, with a hint to conclude or abort it.

**GW-R-058** — The `blocked` guide sends a rebase stopped on a conflict to the implementer, briefed with the card of the stage whose `commit=` is the newest on the run's cards.

**GW-R-059** — The `implementer-resume` guide has an implementer briefed with a rebase conflict edit only the files git reports as conflicted, stage them, run `git rebase --continue` and report `status=rebased`.

**GW-R-060** — The `blocked` guide answers `status=rebased` by running the same rebase command again, with the same base, then `ferrule pr push`.

**GW-R-061** — `ferrule pr push` in a run refuses while a rebase is in progress in the run's worktree.

**GW-R-062** — In a run with a rebase recorded since its last push, a remote-head check that cannot complete lets the fast checks and the leased force-push go on.

**GW-R-064** — After a mapped rebase, `ferrule run status` prints `gauntlet=-` until a later gauntlet line is logged.
**GW-R-065** — After a mapped rebase, the PR body's status line takes its coverage only from a gauntlet line logged after the run's last `rebase=`.
**GW-R-066** — After a mapped rebase, a stage's auto-continue notice takes its coverage only from a `gauntlet=pass`, and its commit only from a push, each logged after the run's last `rebase=`.

**GW-R-158** — When the board would reject the rebase's log line, the rebase command ends with an internal error before it starts the rebase.

## Merged base

**GW-R-134** — A ferrule command merges a named base into the run's branch with a merge commit, leaving the commits on the branch unchanged.

**GW-R-135** — Without a named base, the merge command fetches the main branch from origin and merges `origin/<main branch>`.

**GW-R-136** — The merge command refuses, changing nothing, when the run's worktree has uncommitted changes, untracked files included, other than the staged changes of a merge in progress with no file still conflicted.

**GW-R-137** — The merge command refuses, changing nothing, while a stage card of the run is `inprogress`.

**GW-R-138** — The merge command refuses, changing nothing, while a rebase, a merge with a file still conflicted, or a merge of a commit the base does not contain is in progress in the run's worktree, with a hint to resolve or abort it.

**GW-R-139** — A merge that hits a conflict is left in progress, and the command's output says to resolve the conflict and stage the files, then run the same merge command again, with the same base.

**GW-R-140** — Once the merge completes, the merge command records the merge on the run with its head, base and previous head.

**GW-R-141** — When the base is already contained in HEAD and HEAD is a merge commit not yet recorded, the merge command records HEAD as the merge without creating a commit.

**GW-R-142** — When the base is already contained in HEAD and nothing is left to record, the merge command logs nothing and says the branch is unchanged.

**GW-R-143** — A recorded merge leaves the stages' approved reviews and their `commit=` lines in place.

**GW-R-144** — `ferrule pr push` in a run whose HEAD is the last recorded merge pushes it without the `reason=sha` refusal.

**GW-R-145** — A merge aborted with `git merge --abort` leaves the branch and the stage cards as before and logs nothing.

**GW-R-146** — `ferrule stage commit <card>` in a run refuses, with and without `--adopt`, while a merge is in progress in the run's worktree.

**GW-R-147** — The `blocked` guide sends a merge stopped on a conflict to the implementer, briefed with the card of the stage whose `commit=` is the newest on the run's cards.

**GW-R-148** — The `implementer-resume` guide has an implementer briefed with a merge conflict edit only the files git reports as conflicted, stage them and report `status=merged`, never concluding the merge.

**GW-R-149** — Run while a merge of a commit the base contains is in progress with no file still conflicted, the merge command first concludes that merge with git's default message, then goes on as GW-R-134 and GW-R-141 describe with the base this invocation names, or `origin/<main branch>` without one, so the merge is recorded.

**GW-R-150** — The `blocked` guide answers `status=merged` by running the same merge command again, with the same base, then `ferrule pr push`.

**GW-R-153** — A stage not yet committed when a merge is recorded takes the merge head as its diff base for its review, for the diff size that picks whether it is reviewed alone or with others, and for the gauntlet steps that run on changed files.

**GW-R-157** — When the board would reject the merge's log line, the merge command ends with an internal error before it starts a merge or commits a resolved one that is still in progress.

## Push checks

**GW-R-078** — `ferrule pr push` runs only the fast checks before pushing.

**GW-R-079** — The first push after a mapped rebase runs only the fast checks, like every other push.

**GW-R-156** — `ferrule pr push` prints `checks=none` in place of `checks=fast` when the push level selects no configured step.

**GW-R-164** — `ferrule pr push` in a run refuses, pushing and logging nothing, when the run's worktree has no branch or a branch other than the run's checked out.

## Stage done move

**GW-R-101** — `ferrule board move` refuses a stage card `inreview → done` with `reason=unverified` unless the card's last `commit=` is verified.

**GW-R-102** — A stage card's last `commit=` is verified when it equals, or is an ancestor of, a sha logged as `pushed=` or `gauntlet=pass` since the run's last `rebase=`.

**GW-R-103** — Shas logged as `pushed=` or `gauntlet=pass` before the run's last `rebase=` never verify a stage commit.

**GW-R-163** — `ferrule stage verify` looks for the commit in the run's worktree, which is the project root when the run's `worktree` field is empty.

## PR decisions list

**GW-R-067** — The PR body's decisions list omits a `(chosen)` decision tagged with a local spec ID the run's brief no longer holds.

**GW-R-170** — The PR body's decisions list omits a decision that a later decision names with `supersedes "<earlier choice>"`.

## Body size

**GW-R-171** — A PR body over the host's size limit, draft or full, is shortened to fit the limit before it is sent.

**GW-R-172** — Shortening a PR body first empties the `Requirement` column of the requirements table, then cuts the scenarios, then cuts the other sections from the longest to the shortest.

**GW-R-173** — A shortened requirements table keeps its `ID`, `Issue` (the entry's ID in the tracking issue) and `Kind` (new, changed, violated or dropped) columns.

**GW-R-174** — Shortening a PR body ends as soon as the body fits the limit.

**GW-R-175** — Each shortened section of a PR body holds a line that says how much is missing and where to read it.

**GW-R-176** — The line of shortened scenarios names the issue the PR closes.

**GW-R-177** — The line of a shortened requirements table names the issue the PR closes and `docs/specs/`.

**GW-R-178** — The line of every other shortened section names `ferrule pr body <slug> draft` or `full`, whichever form was sent, on the machine of the run.

**GW-R-179** — Shortening never cuts the status line, the stage list (GA-R-203), `## Why`, `## Merge risk` (GW-R-168), a bug fix's test output under `## Before and after` (GW-R-167) or the closing line (GW-R-161). The status line is the body's first line, with the spec revision and the run's progress.

**GW-R-180** — `ferrule run reconcile` reports no PR body difference while a PR not yet published carries the shortened form of the run's current draft body.

## Failed PR update

**GW-R-181** — When `ferrule pr push` pushed the branch but the PR could not be updated or opened, except after an internal error (exit 4) and in the cases of GW-E-066, GW-E-077, GW-E-078 and GW-E-079, it prints `push=done` with `pr-body=failed reason=<why>` and exits with code 1.

**GW-R-182** — The next `ferrule pr push` after a failed PR update tries again to update or open the PR, even when the branch has no new commit.

**GW-R-183** — After a push with `pr-body=failed`, the run stops with `ferrule prompt render <slug> blocked --pr-body <reason>`.

**GW-R-184** — The stop of GW-R-183 offers to push again, to continue and let the next push try again, or to stop.

**GW-R-185** — `ferrule prompt render <slug> blocked` given `--pr-body` together with `--mismatch`, `--local` or `--remote`, the flags of the other push stops, is a usage error.

## Test proof

**GW-R-068** — A ferrule command records each new test's real failure on the run.

**GW-R-069** — For a test command that declares its test files and declaration pattern, `ferrule stage commit` refuses a new test of that command that has no recorded failure, no mutation proof and no mark that it pins existing behaviour under its exact prefixed name.

**GW-R-070** — For a test command that declares its test files and declaration pattern, `ferrule stage commit` lists every existing test or assertion of that command the commit removes or rewrites.

**GW-R-071** — For a test command that declares its test files and declaration pattern, `ferrule stage commit` refuses a removed or rewritten test or assertion of that command that has no named replacement.

**GW-R-072** — A rewritten test may name itself as its replacement and then needs a recorded failure, mutation proof or pins-existing mark, as a new test does.

**GW-R-073** — `ferrule stage red <card> <test> --mutation <text>` records the named test's failure as a mutation proof naming `<text>`.

**GW-R-074** — `ferrule stage pins <card> <test> -- <text>` records the mark that the test pins existing behaviour, with `<text>` naming what it pins.

**GW-R-075** — A recorded failure, mutation proof or pins-existing mark counts only for the stage card it was recorded on.

**GW-R-076** — `ferrule stage commit --replaced <old>=<new>` accepts any test name as the replacement and logs each pair on the card as a replaced-test note.

**GW-R-092** — `ferrule stage commit` logs every `--replaced` pair on the card, whatever the length of its test names.

**GW-R-096** — `ferrule stage red` runs the tests matching `<test>` with the configured test command whose prefix `<test>` starts with, `<test>` without that prefix in place of its placeholder.

**GW-R-098** — `ferrule stage red` with a test command that declares no failure pattern records the named test as failed when the command exits non-zero.

**GW-R-099** — A `ferrule stage red` run that exceeds the test command's timeout is refused with `reason=run`.

**GW-R-100** — The test command's timeout is 30 minutes when `ferrule.toml` sets none.

**GW-R-104** — With a single test command that declares no prefix, `ferrule stage red` passes every test name to it as given.

**GW-R-105** — A `ferrule.toml` configuring two or more test commands is refused when it loads unless every command declares a prefix.

**GW-R-106** — While any test command declares a prefix, `ferrule stage red` refuses a test name that starts with no configured prefix, naming the prefixes, and runs nothing.

**GW-R-107** — `ferrule stage red` with a command that declares a failure pattern records the named test as failed only when the command's output matches the pattern, `{test}` replaced by the name without its prefix, escaped so it matches literally whatever the command's escaping setting.

**GW-R-108** — `ferrule stage commit` finds new, removed and rewritten tests only in the files a test command declares, by that command's declaration pattern, each named with the command's prefix.

**GW-R-109** — In a file of no supported language, a test's body is the lines from its start up to the next declaration in the same file, or the file's end.

**GW-R-110** — `ferrule stage pins` refuses a test name that starts with no configured prefix while prefixes exist, naming the prefixes, and records nothing.

**GW-R-111** — A command's declaration pattern is matched against each test file its `files` globs select, whole, so one match may span lines, with `^` and `$` matching at every line's start and end.

**GW-R-112** — A test starts at the first line of its declaration pattern's match, so lines the pattern matches above the name, such as an attribute or a decorator, are part of the test.

**GW-R-113** — A file's language follows its extension: `.rs` Rust, `.py` Python, `.js` `.mjs` `.cjs` `.jsx` JavaScript, `.ts` `.mts` `.cts` TypeScript, `.tsx` TSX, `.go` Go. Any other extension has no supported language.

**GW-R-114** — In a file of a supported language, a test's body node is the innermost syntax node, other than the file's root, that holds the test's name, ends on a line after its declaration's match's last line and starts on or after that match's first line. The test's body ends at that node's last line, or at the match's last line when the test has no body node.

**GW-R-115** — In a file of a supported language, a test with a body node has its body end on the line before the next declaration in the same file when that declaration starts before the body node ends.

**GW-R-116** — In a file of a supported language, when the innermost syntax node, other than the file's root, that holds a test's name and ends on a line after its declaration's match's last line holds a part the parser could not read or had to supply, the test's body is the lines from its start up to the next declaration in the same file, or the file's end, in place of the body GW-R-114 and GW-R-115 give, wherever that node starts.

**GW-R-117** — A test's body holds at least the lines of its declaration's match, even when the next declaration starts on the match's last line.

**GW-R-130** — A repeat group, a whole `run` argument other than `{test}` itself that starts with `{`, ends with `}` and holds `{test}` between those braces, expands once per test name, in order, into the whitespace-separated words between its braces, `{test}` in each replaced by that name.

**GW-R-131** — A join `{test<sep>}` in a `run` argument, `<sep>` being the non-empty text up to the next `}`, expands in place to the test names joined by `<sep>`.

**GW-R-132** — A test command with regex escaping set puts each test name into its `run`, through a plain `{test}`, a repeat group or a join alike, without its prefix and with each of `\` `^` `$` `.` `|` `?` `*` `+` `(` `)` `[` `]` `{` `}` in it preceded by a backslash, in `ferrule stage red` and the stage checks alike.

**GW-R-133** — `ferrule stage red` and the stage checks name a test in their output by its full name, prefix included, never in its escaped form.

## Files list

**GW-R-077** — A stage changing a file outside its `files` list is noted on the card and blocks neither the commit nor the review, except as GW-R-159 and GW-R-160 state.

**GW-R-159** — When the board would reject a log line of a stage commit, `ferrule stage commit` ends with an internal error and commits nothing.

**GW-R-160** — When the board rejects a log line of `ferrule stage commit --adopt`, the command ends with an internal error and logs none of its lines.

## Body checks

**GW-R-080** — PR and issue body assembly refuses prose naming a stage id with `reason=stage-ref`.

**GW-R-081** — The stage-ref check skips a code span or fenced block whose content is anything other than a bare stage id or a bare agent name.

**GW-R-162** — The stage-ref check skips an "Original request" block up to the closing tag at which the original request ends.

**GW-R-169** — PR and issue body assembly refuses prose naming any agent ferrule installs with `reason=stage-ref`.

## Ready PR body

**GW-R-093** — Once `ferrule pr publish` has marked the run's PR ready, every later PR body sync of the run writes the full body, never the draft body.

**GW-R-094** — A full body written by a sync after publish reflects the run's state at that sync, as the draft body does before publish.

**GW-R-095** — A PR body sync before `ferrule pr publish` has run writes the draft body.

**GW-R-161** — The closing line of a PR body names a Jira issue by its bare key.

## Write permissions

**GW-R-118** — `ferrule setup install` writes an allow rule into `.claude/settings.json` for each of `ferrule stage commit`, `ferrule pr push`, `ferrule issue post`, `ferrule pr open`, `ferrule pr publish`, `ferrule board move` and `ferrule pr feedback reply`, whatever `[guard] allow` re-opens.

**GW-R-119** — `ferrule setup install` on an existing `.claude/settings.json` adds each missing allow rule and keeps every entry already present.

**GW-R-120** — Running `ferrule setup install` twice leaves the allow rules listed once each.

**GW-R-121** — `ferrule setup install` writes no allow rule for `ferrule run cleanup`, the replacement of `git worktree remove`, or `ferrule gate approve`, the replacement of `git worktree add`.

**GW-R-122** — `ferrule setup uninstall` removes the allow rules `ferrule setup install` added and keeps an allow rule the file held before.

## Merge risk

**GW-R-165** — The ready PR's body states whether the change is easy to roll back.

**GW-R-166** — The ready PR's body states what the change could break.

**GW-R-167** — The ready PR's body of a bug fix shows the failing output before the fix and the passing output after it, without secret values.

**GW-R-168** — Assembling the full PR body refuses a `pr.md` whose `## Merge risk` section is missing or empty.
