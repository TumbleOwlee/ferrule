# Git writes — edge cases

## Test proof

**GW-E-015** — An adopted commit gets the new-test and removed-test checks of a normal stage commit.

**GW-E-016** — `ferrule stage commit --no-run` applies neither the new-test check nor the removed-test check.

**GW-E-017** — For a test command that declares no test files or declaration pattern, `ferrule stage commit` applies neither the new-test check nor the removed-test check to its tests and logs a note on the card.

**GW-E-018** — A test moved to another file of the same command with its body unchanged counts as neither new nor removed.

**GW-E-023** — An existing test counts as rewritten only when its body loses or changes a line, whitespace ignored. A test that only gains lines is not rewritten.

**GW-E-029** — On any project with no configured test command, `ferrule stage red` and `ferrule stage pins` refuse with `reason=no-command`.

**GW-E-031** — A `ferrule.toml` in which any test command has no argument containing `{test}` or a join is refused when it loads.

**GW-E-034** — A test command that declares no failure pattern and exits zero gets `red=refused reason=no-failure` from `ferrule stage red`.

**GW-E-037** — A `ferrule.toml` in which one test command's prefix starts another's is refused when it loads, naming both.

**GW-E-039** — A command with a failure pattern whose output does not match it gets `red=refused reason=no-failure` from `ferrule stage red`, whatever its exit code.

**GW-E-041** — A `ferrule.toml` whose failure or declaration pattern is not a valid regular expression is refused when it loads, naming the command.

**GW-E-042** — A `ferrule.toml` whose declaration pattern has no group named `name` is refused when it loads.

**GW-E-043** — A `ferrule.toml` in which a test command declares test files without a declaration pattern, or a pattern without files, is refused when it loads.

**GW-E-044** — With no configured test command, `ferrule stage commit` applies neither the new-test check nor the removed-test check and logs a note on the card.

**GW-E-047** — A `run` argument other than `{test}` itself that starts with `{`, ends with `}` and holds `{test}` between those braces is read as a repeat group, including one written before repeat groups existed.

**GW-E-048** — A join of a test command without regex escaping passes test names as given, unescaped, so a name holding the runner's filter syntax, such as a regex character, changes the filter for every name in that call.

**GW-E-049** — A repeat group cannot hold an argument containing whitespace: the text between its braces always splits there.

**GW-E-050** — A `run` argument holding `{test` followed by other text up to a `}`, such as `{test_name}`, is read as a join, including one written before joins existed.

**GW-E-051** — A `ferrule.toml` in which a test command's `run` holds `{test}` outside a repeat group anywhere beside a repeat group or join, in the same argument or another, is refused when it loads.

**GW-E-052** — A join inside a repeat group's word expands to all names joined in every repetition of the group.

**GW-E-053** — Regex escaping escapes only the test names: a join's separator and the rest of the argument holding a name pass as written.

**GW-E-054** — A `ferrule.toml` in which a test command sets the escaping key to an unknown value is refused when it loads with ``<command>: escape must be `regex`, got `<value>` ``, `<command>` being ``test command `<prefix>` `` for a command with a prefix, else `test command <n>`, its position counted from 1.

**GW-E-055** — A `/` in a test name stays unescaped under regex escaping, so go's `-run` still reads it as a subtest separator.

## Known gaps

**GW-E-001** — A remote that moves after the divergence check passes fails at the push with the existing `reason=push` refusal.

**GW-E-002** — After a merge outside ferrule resolves a divergence, `ferrule pr push` in a run refuses with `reason=sha` until the merge command records the merge or the next `ferrule stage commit` lands on top of it.

**GW-E-003** — No command adopts a merge commit made outside ferrule as a stage's `commit=`, so a stage whose changes were committed that way stays blocked.

**GW-E-004** — Outside a run (`ferrule stage commit --no-run`), a merge in progress whose index equals HEAD gets no nothing-staged refusal. `git commit` concludes it as before.

**GW-E-006** — A retry after the failed push of GW-E-001 gets the diverged refusal.

**GW-E-007** — A helper process that git leaves running after a divergence check finished within the 60-second limit keeps running.

**GW-E-008** — On Windows, a helper whose parent git had already exited when a divergence check reached its 60-second limit keeps running, contrary to GW-R-029.

**GW-E-009** — On targets that are neither unix nor Windows, every process a divergence check started keeps running after the check reaches its 60-second limit, contrary to GW-R-029.

**GW-E-010** — A process that left git's process group, such as a daemon that calls setsid, keeps running after a divergence check reaches its 60-second limit, contrary to GW-R-029.

**GW-E-011** — `--adopt` refuses a HEAD already logged as `commit=` on any of the run's cards.

**GW-E-013** — A rebase whose conflict resolution changed a stage's content is accepted when the commit messages match, and no review sees the resolution. Only the fast checks, CI and a gate 3 still ahead check it.

**GW-E-014** — A rebase that rewords a stage commit's message is refused, even when the content is unchanged.

**GW-E-020** — A test whose declaration its command's declaration pattern does not match is seen by neither the new-test check nor the removed-test check.

**GW-E-022** — Tests are told apart by their prefixed name as the declaration pattern captures it, so two tests of one name in different files of one command count as one test.

**GW-E-030** — A non-zero exit of a test command that declares no failure pattern is recorded as the named test's red whatever its cause, a failure of the environment it needs included.

**GW-E-033** — With a configured test command, a test marked ignored runs only when that command's own arguments include ignored tests. ferrule adds none.

**GW-E-035** — For a test command that declares no test detection, the `test-red` it records is read by no check: `ferrule stage commit` applies no test check (GW-E-017) and the stage checks run no new tests (GA-E-010). It stays on the card as the proof a reviewer reads.

**GW-E-036** — Done-move verification checks ancestry against the logged sha in the local repository, not the remote branch. A remote changed outside ferrule after the push is not noticed.

**GW-E-038** — A helper or fixture between two tests in one file of no supported language counts as part of the earlier test's body, so changing it rewrites that test.

**GW-E-040** — A `pushed=` or `gauntlet=pass` sha the local repository does not hold verifies only a stage commit equal to it, never one it would contain.

**GW-E-045** — Lines of an enclosing test after a nested test's declaration belong to no test's body.

**GW-E-046** — `ferrule stage commit --add` refused after staging (`reason=test-unproven`, `reason=test-unreplaced`, `reason=git`, see GW-R-069, GW-R-070) leaves the paths staged.

**GW-E-056** — A merge whose conflict resolution changed a stage's content is recorded, and no review sees the resolution. Only the gauntlet steps run at push, CI and a gate 3 (the whole-branch review before the PR is proposed) still ahead check it.

**GW-E-057** — The merge command records a merge made by hand whenever the base is contained in HEAD, whatever else that merge brought in.

**GW-E-058** — Commits made by hand on top of a hand-made merge are not recorded, so `ferrule pr push` keeps refusing with `reason=sha` until a stage commit lands on top of them.

**GW-E-059** — `ferrule stage commit --adopt <sha>`, which logs a commit made outside ferrule as a stage's `commit=` and refuses with `reason=unlogged` when an earlier commit since the branch point is logged on no card, refuses so for a commit made on top of a recorded merge, because the merge and the base commits it brought in are logged on no stage card.

**GW-E-060** — A review covering several stages at once whose stages span a recorded merge reads the changes the merge brought in, since its base sits before the merge.

**GW-E-061** — A rebase of a branch holding a recorded merge replays the stage commits without the merge, so conflicts the merge resolved come back as rebase conflicts.

**GW-E-062** — A log write that fails after `ferrule stage commit` has made its commit, a rejected line included, keeps the answer `card-log=failed`, exit 1.

**GW-E-063** — When git abbreviates the new head to more characters than the old one, a merge or rebase log line at the length limit can still be rejected after git changed the branch.

**GW-E-064** — Once a stage commit is logged, the rebase command checks its log line even when the rebase would leave nothing to log.

## Body checks

**GW-E-024** — A code span or fenced block whose whole content is a bare stage id or a bare agent name is refused with `reason=stage-ref`.

**GW-E-067** — An agent's name with a letter, digit or underscore directly before or after it names no agent. A hyphen there does not count.

**GW-E-068** — When `ferrule.toml` is unreadable after `ferrule board move` moved a card or `ferrule stage replan <slug> approve` approved a re-plan, the change stands, the error goes to stderr and the exit code is 0.

**GW-E-069** — In the case of GW-E-068, the command prints `pr-body=failed` when the run has a PR and no `pr-body=` line otherwise.

## PR decisions list

**GW-E-070** — Two decisions on the same spec entry both stay in the PR body's decisions list when neither names the other with `supersedes`, although a stop shows only the later one (GA-R-111).

## Body size

**GW-E-071** — A body still over the limit after every allowed cut is not sent, and the PR keeps its previous body.

**GW-E-072** — In the case of GW-E-071, `ferrule board move` prints `pr-body=failed reason=too-large`, the move stands and the exit code is 0.

**GW-E-073** — In the case of GW-E-071, `ferrule pr publish` refuses with `reason=too-large` and does not mark the PR ready.

**GW-E-074** — `ferrule pr body` prints the complete body, even when it is over the host's limit.

**GW-E-075** — In the case of GW-E-071, `ferrule pr feedback route`, which moves the stages with review comments back to work, and `ferrule stage replan <slug> approve`, which puts the new plan's stages on the board, print `pr-body=failed reason=too-large` and succeed.

**GW-E-076** — In a run without an issue, the line of every shortened section names the command of GW-R-178.

**GW-E-082** — In the case of GW-E-071, `ferrule pr open` refuses with `reason=too-large` and does not open the PR.

## Failed PR update

**GW-E-077** — On a host where ferrule cannot open or edit a PR, which is Bitbucket, `ferrule pr push` prints `push=done` with `pr-body=unsupported`, exits with code 0 and the run does not stop.

**GW-E-078** — When the first push meets a PR body that is refused because it names a stage or an agent (GW-R-080, GW-R-169), it prints `push=done` with `pr-body=refused`, opens no PR and exits with code 0.

**GW-E-079** — When a later push meets a PR body that is refused because it names a stage or an agent (GW-R-080, GW-R-169), it prints `push=done` with `pr-body=refused`, the PR keeps its previous body and the exit code is 0.

**GW-E-080** — When the host refuses the PR update after the change stands, `ferrule board move` and `ferrule stage replan <slug> approve` print `pr-body=failed` without a reason and exit with code 0.

**GW-E-081** — When the host refuses the PR update after the stages moved, `ferrule pr feedback route` prints `route=refused` with the host's reason and exits with code 1.

## Ready PR body

**GW-E-026** — A published PR whose run reopens stages through the PR feedback route or a replan keeps the full body. It is never returned to the draft body.

**GW-E-027** — A PR marked ready outside ferrule before `ferrule pr publish` has run keeps receiving the draft body from every body sync.

**GW-E-028** — A PR returned to draft outside ferrule after `ferrule pr publish` has run keeps receiving the full body from every body sync.

## Merge risk

**GW-E-065** — The PR of a bug fix without a reproduction says "not reproduced", or "not diagnosed" after a skipped diagnosis, in place of the output before the fix.

**GW-E-066** — When `ferrule pr push`, `ferrule board move`, `ferrule pr feedback route` or `ferrule stage replan <slug> approve` meets the refusal of GW-R-168 on a published PR, that command succeeds and the PR keeps its previous body.
