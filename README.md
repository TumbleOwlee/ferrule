![Banner](./images/ferrule-banner.svg)

# Ferrule - A spec-driven workflow for coding agents

[![Claude](https://img.shields.io/badge/Claude-D97757?logo=claude&logoColor=fff)](#) [![Release](https://github.com/TumbleOwlee/ferrule/actions/workflows/release.yml/badge.svg)](https://github.com/TumbleOwlee/ferrule/actions/workflows/release.yml)

Ferrule turns a behavior change into a gated run:

1. A brief, an architecture and a plan
2. Test-driven stages in an isolated worktree
3. An independent review
4. A pull request

A dedicated agent does each step, and you approve it. The rules live in typed, tested Rust instead of prompts and shell scripts, so an agent cannot quietly skip them.

> **Status:** early and under active development (v0.1). Commands and file formats may still change between releases.

**Contents:** [Motivation](#motivation) · [Workflow](#workflow) · [Quick start](#quick-start) · [Installed files](#installed-files) · [Commands](#commands) · [Guide topics](#guide-topics) · [Configuration](#configuration) · [The guard](#the-guard) · [Development](#development)

## Motivation

Coding agents are good at writing code and bad at following process. An agent told to work spec-first does so until a shortcut looks faster. Then it commits straight to main, reviews its own code or edits the spec after the fact.

Ferrule moves the process out of the prompt:

- **State is on a board, not in the conversation.** Every step moves a card in `.ferrule/state.db`. An interrupted run can be resumed, reconciled or rebuilt.
- **Instructions arrive per step.** `ferrule gate next` names the one guide topic that applies now. No agent carries the whole workflow in its context.
- **Mechanical steps are commands.** Ferrule assembles commits, pushes, issues and PR bodies from the run's files. No agent retypes them.
- **Verification is re-run, not trusted.** Ferrule checks each reported commit and runs the project's checks itself. The reviewer is never the agent that wrote the code.
- **Shortcuts are refused.** A shell guard blocks the raw git and `gh` calls ferrule replaces. Git hooks protect the main branch.

## Workflow

A run starts with `/fe-feature` in Claude Code. You approve at each gate. Between gates, the agents work on their own.

```mermaid
flowchart LR
    G1["Gate 1<br/>Brief"] --> AR["Architecture"]
    AR --> G2["Gate 2<br/>Plan and issue"]
    G2 --> ST["Stages<br/>TDD in a worktree"]
    ST --> G3["Gate 3<br/>Branch review"]
    G3 --> G4["Gate 4<br/>Pull request and CI"]
    G4 --> CL["Cleanup"]
```

| Step | Agent | Result |
|---|---|---|
| Diagnosis, for a bug | `fe-prober` | The command that shows the bug, its cause and the place for the regression test |
| Gate 1: brief | `fe-author` | Scenarios, requirements and edge cases, worked out with you in questions |
| Architecture | `fe-architect`, `fe-checker` | Types, modules, ownership and interactions, with a short summary to approve |
| Gate 2: plan | `fe-planner` | Stages with their files and dependencies, and fixed spec IDs |
| Stages | `fe-implementer` | Test-first commits, one stage at a time, pushed to a draft PR |
| Gate 3: review | `fe-reviewer` | A review against the spec, the architecture and the repo's standards |
| Gate 4: PR | `fe-author` | The final PR text and follow-up issues |

- **Prototypes.** The author or the architect may offer a small throwaway prototype when a question is easier to answer by trying. `fe-prober` builds it, and it is deleted after your answer.
- **Competing designs.** For a major new interface the architect offers two or three designs, each drafted by another model. You pick one.
- **Design checks.** `fe-checker` checks the architecture before you see it, once for comprehension and once for the wider picture. Findings go back to the architect, for at most 3 check runs.
- **Gate 2 approval.** Your approval files the tracking issue and creates the worktree.
- **End of a run.** A run ends when the PR is ready and CI is green. Merging stays with you.

### Early stops

The size of the brief decides how often a run stops before the stages:

| Entries in the brief | The brief is approved |
|---|---|
| 0 or 1 | With the plan |
| 2 or 3 | With the architecture |
| More than 3 | At a stop of its own |

### Epics

A feature too big for one run becomes an epic. The epic's run settles the shared core and cuts the feature into slices. Each slice is filed as an issue and later done as a normal run.

### Entry points

| Skill | Use it to |
|---|---|
| `/fe-bootstrap` | Draft the first `PRD.md`, `ARCHITECTURE.md`, `GLOSSARY.md`, spec areas and gauntlet, once after install |
| `/fe-feature` | Drive one behavior change through the full workflow |
| `/fe-request` | Turn a requirement into an approved brief and a tracking issue, and stop there |
| `/fe-review` | Review someone else's open PR against its ticket's spec |
| `/fe-retro [<n>]` | Propose changes to the project's checks and rules from its past runs. Only you can start it |

## Quick start

1. Install the binary from a [release](https://github.com/TumbleOwlee/ferrule/releases) for Linux or Windows, or with Cargo:

   ```sh
   cargo install --git https://github.com/TumbleOwlee/ferrule --tag v<version> --locked ferrule
   ```

2. Set up a repository and commit what this writes:

   ```sh
   cd <repository>
   ferrule setup install
   ```

3. In Claude Code, run `/fe-bootstrap` once, so the repository has a spec to work against.
4. Run `/fe-feature` with the change you want.

## Installed files

`ferrule setup install` detects the project's stack and writes these files. All of them are committed except `.git/hooks/`.

| Path | Content |
|---|---|
| `.ferrule/ferrule.toml` | Project settings, with a gauntlet for the detected stack |
| `.ferrule/ferrule.lock` | The installed version and a hash of every generated file and block |
| `.ferrule/ferrule` | The shim the hooks call. It runs `ferrule`, or names the install command when it is missing |
| `.ferrule/.gitignore` | Ignores the board, run files, worktrees and scratch checkouts |
| `.ferrule/lefthook.yml` | The git hooks, for a project that uses lefthook |
| `.claude/agents/fe-*.md` | The agents: author, architect, checker, planner, implementer, reviewer and prober |
| `.claude/skills/fe-*/SKILL.md` | The [entry points](#entry-points) |
| `.claude/settings.json` | Hooks and permission rules, merged into your file |
| `AGENTS.md` | A block between `<!-- ferrule:begin -->` and `<!-- ferrule:end -->` |
| `CLAUDE.md` | An `@AGENTS.md` line, when it has none |
| `docs/specs/README.md` | The rules for specs and their IDs, when the file is missing |
| `.git/hooks/{pre-commit,commit-msg,pre-push}` | The git hooks, for a project without lefthook or husky |

Ferrule creates `ferrule.toml` once. Later installs change only its `version`, and add `glow` as viewer when none is set and `glow` is on your `PATH`.

### Upgrading

Install the new binary and run `ferrule setup install` again. What happens to a generated file depends on its state:

| File | Result |
|---|---|
| Unchanged since the last install | Replaced |
| Edited by you | Kept, with the new version next to it as `<name>.ferrule-new` |
| Not written by ferrule | Refused, unless you pass `--force` |

`ferrule setup uninstall` removes what was added.

### Version pinning

The project records the version it was installed with. A binary of another version refuses every command except `setup` and names the fix:

- An older binary names the tag to `cargo install`.
- A newer binary asks you to run `ferrule setup install` and commit the updated files.

## Commands

Agents run most commands. You are likely to type `board list`, `run status` and `guide show` yourself.

`ferrule <command> --help` describes a command in full, with its output and refusals. `<slug>` is the run's name, `s<n>` a stage and `<card>` a run or stage card.

### Setup

| Command | Purpose |
|---|---|
| `ferrule setup install [--stack s] [--force]` | Set up or upgrade ferrule in this repository |
| `ferrule setup check` | Fail when the installed files differ from what the binary would write |
| `ferrule setup uninstall [--purge]` | Remove what `setup install` added. `--purge` also deletes the board and all run files |

### Guide

| Command | Purpose |
|---|---|
| `ferrule guide show <topic> [--section <heading>…] [--slug <s>] [--stage s<n>]` | Print a topic or some of its sections, filled in for a run |
| `ferrule guide list` | List every topic, for the orchestrator and for agents |
| `ferrule guide check` | Fail on a broken topic reference, section reference or tag |

### Run

| Command | Purpose |
|---|---|
| `ferrule run preflight` | Check that `gh` is logged in. Skipped when the code host is not GitHub |
| `ferrule run init <slug> [--issue <n>] [--request] [--start-blocked]` | Start a run, from an issue when one is named |
| `ferrule run status <slug>` | Show where a run stands: cards, worktree, gauntlet, CI and last event |
| `ferrule run diff <slug> [--specs] [--stat] [--base <ref>] [--uncommitted]` | Show the run branch's changes against main, or the uncommitted work |
| `ferrule run log <slug>` | Show the run branch's commits against main |
| `ferrule run plan-diff <slug>` | Show what changed in `plan.md` since the last plan review |
| `ferrule run reconcile <slug> [--local]` | Compare the board with git and the host before an interrupted run resumes |
| `ferrule run live-check <slug> start\|end` | Open or close the run's [live check](#live-checks) |
| `ferrule run rebase <slug> [--onto <base>]` | Rebase the run's branch and record the new commits |
| `ferrule run merge <slug> [--base <ref>]` | Merge the base into the run's branch, or record a merge made by hand |
| `ferrule run rebuild <issue> <pr>` | Recreate a lost board from the issue, the draft PR and git |
| `ferrule run scratch <slug> [--remove]` | Add a throwaway checkout of the main branch, or delete it |
| `ferrule run causes <slug>` | Log the causes of a bug, listed in `diagnosis.md` before one is tested |
| `ferrule run cleanup <slug>` | Remove the worktree, scratch checkout and branch, and archive the run |
| `ferrule run abandon <slug> [--confirm]` | List what abandoning the run removes. With `--confirm`, close the PR, delete the branches, worktree and scratch checkout, and archive the run |
| `ferrule run metrics [<slug>]` | Print a run's metrics, or those of every recorded run |
| `ferrule run export <slug> [--archive id] [--to dir]` | Write an archived run back out as files |

- `run init --request` marks a `/fe-request` run.
- `run init` refuses a slice with open blockers until you approve `--start-blocked`.
- `run rebase` and `run merge` use a freshly fetched `origin/<main>` unless you name a base.

### Gate

| Command | Purpose |
|---|---|
| `ferrule gate approve <slug> <gate> [--<flag>…]` | Record an approval. Gate 2 also files the issue, adds the worktree and creates the stage cards |
| `ferrule gate change <slug> <arch\|epic> -- <answer>` | Record that you asked for a change at the architecture or epic stop |
| `ferrule gate ready <slug> <arch\|epic> [--fixed <IDs>] [--needs-user <IDs>]` | Record the architect's answer to the design checks, before they run again |
| `ferrule gate next <slug> <position> <status…>` | Print the step after an agent's status line, with the guide topic to read |

`<position>` is `gate1`, `gate2`, `replan`, `stage`, `gate3`, `gate4`, `ci` or `checks`.

### Stage

| Command | Purpose |
|---|---|
| `ferrule stage verify <slug> s<n> <sha>` | Verify a reported commit before it is pushed |
| `ferrule stage stop <slug> s<n> [--threads n]` | Decide whether a clean stage stops for you or continues |
| `ferrule stage tier <slug> s<n> [--after-blocker]` | Decide how a stage is reviewed, and when |
| `ferrule stage commit <card> -m <msg> [--add <path>…]` | Commit a stage in review, never on the main branch |
| `ferrule stage commit <card> --adopt <sha>` | Record HEAD, committed outside ferrule, as the stage's commit |
| `ferrule stage commit --no-run -m <msg>` | Commit outside a run |
| `ferrule stage red <card> <test> [--mutation <text>]` | Run a test and record its failure as the stage's proof |
| `ferrule stage pins <card> <test> -- <text>` | Mark a test that pins existing behavior |
| `ferrule stage replan <slug> start\|approve [--stops s1,…]` | Start a re-plan, or swap the uncommitted stage cards for the new plan's |

- `stage commit` strips attribution trailers from the message.
- `--add` stages the paths before the commit.
- `--replaced <old>=<new>` names the replacement of a removed or rewritten test. It is repeatable and also works with `--adopt`.

### CI

| Command | Purpose |
|---|---|
| `ferrule ci gauntlet <slug> [--level push\|review\|full] [--stage s<n>] [--force]` | Run the project's checks in the run's worktree |
| `ferrule ci wait <slug>` | Wait for the PR's checks, record the result and print the errors of a failed run |
| `ferrule ci failed [<branch>] [--run <id>] [--job <name>] [--context <n>]` | Print the error lines of a failed CI run, by default the branch's latest |

- `--level` defaults to `full`. [Gauntlet](#gauntlet) explains the levels.
- `--stage` adds the tests the stage adds or rewrites. For a batched or skipped stage, it also adds the review-level steps for the stage's crates.
- A pass is cached until the code or the steps change. `--force` ignores the cache.

### Board

| Command | Purpose |
|---|---|
| `ferrule board list` | List every card |
| `ferrule board show <card>` | Print a card as markdown |
| `ferrule board field <card> <field>` | Print one value of a card: a field, `log:<key>`, `pass-sha` or `state` |
| `ferrule board events <slug> [--event <name>]` | Print the log lines of a run and its stages |
| `ferrule board vocab` | Print the events a log accepts |
| `ferrule board dump [--run <slug>] [--state s…] [--archived]` | Print the board as one JSON document |
| `ferrule board new <card> [--state s] [k=v…]` | Create a card |
| `ferrule board set <card> k=v…` | Set or clear a card's fields |
| `ferrule board log <card> <event> [pos…] [k=v…] [-- text]` | Append an event to a card's log |
| `ferrule board move <card> <state>` | Move a card when the rules allow it, and update the run's PR body |
| `ferrule board import <board-dir>` | Load a markdown board, all or nothing |

### Spec

| Command | Purpose |
|---|---|
| `ferrule spec id [--dir <dir>] <ID>…` | Find entries by ID, as `file:line:text` |
| `ferrule spec related <keyword>…` | Find entries that mention every keyword |
| `ferrule spec refs <ID>… [--path <p>] [--ref <ref>]` | Find every tracked line that cites the IDs |
| `ferrule spec next <PREFIX> [--edge] [--count <n>] [--run <slug>]` | Print the next free IDs |
| `ferrule spec collisions <worktree> [<ref>]` | List IDs that this branch and the target both define |
| `ferrule spec render <spec-diff> <part> [--only <ids>] [--with-unnumbered] [--issue-ids]` | Render the scenarios, requirements, entries, changes or deferred points of a spec diff |

### File

| Command | Purpose |
|---|---|
| `ferrule file headings <file>…` | List a markdown file's headings |
| `ferrule file section [--prefix] <heading>… <file>` | Print sections by heading. `Status` matches any level, `## Status` only that one |

### Prompt

| Command | Purpose |
|---|---|
| `ferrule prompt render <slug> <kind> [--<flag>…]` | Print a stop's whole message, or the record of what was approved |
| `ferrule prompt show [--no-lines] <file>…` | Open files in the viewer and record that you were shown them |
| `ferrule prompt lines [--seen n] <file>…` | Print the lines of approval files that a message quotes |

### Issue

| Command | Purpose |
|---|---|
| `ferrule issue search [--state open\|closed\|all] <keyword>…` | Find issues that mention every keyword |
| `ferrule issue view <n\|url\|KEY>` | Print an issue and an index of its comments |
| `ferrule issue request <n> [--spec\|--epic\|--slice-line\|--comments]` | Print a reused issue's original request, or one part of it |
| `ferrule issue body <slug> [--slice <n>]` | Print the tracking issue's body, assembled from the run's files |
| `ferrule issue milestones [--view <n>]` | List open milestones, or print one description. GitHub only |
| `ferrule issue post <slug> [--slice <n>\|--split\|--follow-up <k>\|--comment] [--reuse <n>]` | Post an issue or comment from the run's files |

- `issue view` and `pr view` print comments in full with `--comment <n|a-b>` or `--comments`.
- `issue post` adopts an open issue with the same title instead of filing a second one.

### PR

| Command | Purpose |
|---|---|
| `ferrule pr view <n>` | Print a PR and an index of its comments |
| `ferrule pr body <slug> draft\|full` | Print the PR body, assembled from the run's files and cards |
| `ferrule pr open <slug>` | Open the draft PR |
| `ferrule pr push <slug>` | Run the fast checks, push the verified commit, and open or update the PR |
| `ferrule pr push --no-run` | Push the current branch outside a run, never the main one |
| `ferrule pr publish <slug> [--follow-ups 1,3\|none]` | Finish gate 4: write the full body, mark the PR ready and file the follow-ups |
| `ferrule pr feedback route <slug>` | Fetch the review threads and reopen the stages they concern |
| `ferrule pr feedback fetch <n> <out>` | Write the unresolved review threads into a file |
| `ferrule pr feedback reply <n> <file> [<stage> <sha>]` | Post the replies from that file and resolve the fixed threads |

`pr publish` refuses while review threads are open, while a spec ID collides with one on main, or while `pr.md` has no merge risk.

### Hook

Claude Code and git call these. You never type them.

| Command | Purpose |
|---|---|
| `ferrule hook shell` | The [session guard](#session-guard) for every shell command |
| `ferrule hook attribution` | Remove attribution trailers from a shell command |
| `ferrule hook reviewer` | The read-only guard of the reviewer agent |
| `ferrule hook checker` | The read-only guard of the design-check agent |
| `ferrule hook prober` | The guard on the Write and Edit calls of the agent that diagnoses and builds prototypes |
| `ferrule hook session-start` | Name the cards an interrupted run left in progress |
| `ferrule hook git pre-commit\|commit-msg\|pre-push` | The [git hooks](#git-hooks) |

### Output

Every command prints `key=value` status lines. A refusal names its fix, usually in a `hint=` at the end of the line.

| Exit code | Meaning |
|---|---|
| 0 | Done |
| 1 | Refused, or nothing found |
| 2 | Usage error |
| 3 | Content refused, such as a body that names a stage or a summary over its limit |
| 4 | Internal error, printed on stderr as `ferrule: <error>` |

Commands that print a document style it on a terminal and print plain markdown when piped:

- `--format text|md` overrides the choice.
- `NO_COLOR` keeps the layout without colours.
- `prompt` output always prints as it is.

### Renamed commands

The old names still run for one release and are hidden from the help:

| Old | New |
|---|---|
| `card …` | `board …` |
| `card commit` | `stage commit` |
| `install`, `uninstall` | `setup install`, `setup uninstall` |
| `guide <topic>`, `--list`, `--check` | `guide show`, `guide list`, `guide check` |
| `run approve`, `run next` | `gate approve`, `gate next` |
| `run sha-check`, `run stage-stop`, `run replan` | `stage verify`, `stage stop`, `stage replan` |
| `run gauntlet`, `run ci`, `pr failed` | `ci gauntlet`, `ci wait`, `ci failed` |
| `spec section`, `spec sections` | `file section`, `file headings` |
| `issue file` | `issue post` |

## Guide topics

The workflow's instructions ship inside the binary as topics, one per orchestrator step and one per agent. Their sources are in `crates/core/guide/`. `ferrule gate next` names the next topic on a `guide:` line.

### Project overrides

Change a topic for your project with `.ferrule/guide/<topic>.md`:

- A file without headings replaces the whole topic.
- A file with headings replaces the sections of the same name and appends the others.
- A file with a new name is a topic of your own. Its first line is `# <topic> — <summary>`.

Run `ferrule guide check` after a change.

### Tags and placeholders

| Syntax | Effect |
|---|---|
| `<!-- done: <token> -->` | Marks a block as done once the run's card carries the token, such as `pr=ready` or `gate2` |
| `{slug}`, `{stage}`, `{card}`, `{run_dir}`, `{worktree}`, `{branch}`, `{issue}`, `{pr}`, `{main}`, `{models}` | Filled in from the run. An unknown value prints as `<slug>` |

A topic refers to a part of another one as `ferrule guide show <topic> --section '<heading>'`.

### Stage table

The `## Shared` section of `plan.md` starts with the stage table. `ferrule gate approve <slug> gate2` creates the stage cards from it:

```
| Stage | Title       | Files                          | Blocked by | Tier    | Risk       |
|-------|-------------|--------------------------------|------------|---------|------------|
| s1    | Add backoff | src/client.rs, tests/client.rs | s0         | batched | —          |
```

- `Stage` numbers rise from row to row, and gaps are fine. Both `ferrule gate approve <slug> gate2` and `ferrule stage replan <slug> approve` refuse a table that breaks this. `ferrule gate next` already refuses it on the planner's `ready`.
- `Tier` is how the stage is reviewed: `own`, `batched` or `skipped`.
- `Risk` lists `host-writes`, `persisted-state` or `public-surface`. A stage with a risk cannot be skipped.
- Without these two columns, every stage has the tier `own` and no risk.

## Configuration

`.ferrule/ferrule.toml` holds everything that differs between projects. Every key is optional.

```toml
main_branch = "main"

[backend]
tracker = "github"           # github | jira
host = "github"              # github | bitbucket

[[gauntlet.step]]
name = "test"
cmd = ["cargo", "test", "{crates}"]
at = ["review"]              # besides full: push | review
timeout = "30m"

[[gauntlet.step]]
name = "cov"
cmd = ["cargo", "llvm-cov", "--workspace", "--fail-under-lines", "80"]
coverage = "llvm-cov"        # how to read the coverage from the output

[test]
timeout = "30m"              # limit of one test call

[[test.command]]
prefix = "cargo:"            # optional with one command
run = ["cargo", "test", "--workspace", "--", "{test}", "--include-ignored"]
failed = '^test (?:\S+::)?{test} \.\.\. FAILED$'
files = ["**/*.rs"]
declare = '^\s*fn (?P<name>(?:ut|it)_\w+)\('

[viewer]
command = ["glow"]           # the file path is appended

[guard]
allow = ["gh api"]           # raw calls to allow again
cat_max_lines = 200          # most lines one cat may read
cat_max_words = 1500         # most words one cat may read

[design]
models = ["opus", "fable"]   # two or three models that draft competing designs

[hook.readonly]
mutating = ["cargo add"]     # commands the read-only guards also refuse
allow = ["make check"]       # commands they also allow

[thresholds]
read_budget = 3              # unplanned file reads per stage
summary_max_lines = 25       # limits of *.summary.md and *.verdict.md
summary_max_bytes = 2048
search_max = 40              # most hits a search prints
ci_wait = "2h"               # how long ci wait waits
```

The limits on summaries do not count the stage table of `plan.summary.md`. Without a viewer, files print to stdout.

### Hosts

| Host | Access | Credentials file | Keys |
|---|---|---|---|
| GitHub | `gh` | none | none |
| Jira | `curl` | `.ferrule/jira.local.json` | `baseUrl`, `email`, `apiToken` |
| Bitbucket | `curl` | `.ferrule/bitbucket.local.json` | `workspace`, `repoSlug`, `username`, `appPassword` |

A credentials file needs mode 600. `FERRULE_JIRA_CREDENTIALS` and `FERRULE_BITBUCKET_CREDENTIALS` can hold the same JSON instead.

### Gauntlet

The gauntlet is the project's own list of checks. Its steps run in order, and the first failure ends it. Each step runs at the `full` level and at the levels in `at`:

| Level | When | `{crates}` becomes |
|---|---|---|
| `push` | Before a push | `--workspace` |
| `review` | At a review point | `-p <crate>` for each crate the diff touches |
| `full` | At gate 3 | `--workspace` |

- In the checks of a single stage, `{crates}` covers the crates that stage touches.
- When the diff touches no crate, `{crates}` is `--workspace`.
- In a project that is not Rust, `{crates}` is dropped.

### Test commands

Ferrule runs single tests to prove that a new test fails first. Add one `[[test.command]]` per stack.

| Key | Meaning |
|---|---|
| `prefix` | Start of this command's test names, such as `cargo:my_test`. Required with several commands |
| `run` | The command. It must hold one of the test placeholders below |
| `failed` | A regex for the output line of a failure. Without it, a non-zero exit is the failure |
| `escape` | `"regex"` escapes test names, for runners with a regex filter such as `vitest -t` or `go -run` |
| `files`, `declare` | Where tests are and how one is declared. `stage commit` uses them to find new, removed and rewritten tests |

| Placeholder | Result for the tests A and B |
|---|---|
| `{test}` | One call per test |
| `{-t {test}}` | One call with `-t A -t B` |
| `{test\|}` | One call with `A\|B` |

A plain `{test}` cannot be combined with the other two. The old form `[test] command = [...]` still loads, as one command without `prefix`, `failed`, `files` or `declare`.

### State

| Path | Content |
|---|---|
| `.ferrule/state.db` | The board, a SQLite database in the main checkout. All worktrees share it |
| `.ferrule/state.dev.db` | A debug build's own copy of an older board |
| `.ferrule/runs/<slug>/` | A run's files: brief, architecture, plan, reviews and PR text |
| `.ferrule/worktrees/<slug>/` | A run's git worktree |
| `.ferrule/scratch/<slug>/` | A throwaway checkout for a diagnosis or a prototype |
| `.ferrule/guide/<topic>.md` | The project's [overrides](#project-overrides) |

A slug follows these rules:

- It has ASCII letters, digits, `-`, `_` and single dots, at most 64 bytes.
- It starts with a letter or a digit.
- It does not end in `.`, `.lock` or `.s<n>`.

`FERRULE_NOW` overrides the timestamp of log lines.

## The guard

Two layers keep an agent on the workflow: the session guard and the git hooks.

### Session guard

The session guard reads each shell command before Claude Code runs it. It refuses:

- **Writes to ferrule's own files:** the board, `ferrule.lock`, `ferrule.toml`, `.claude/settings.json` and `.claude/settings.local.json`. This way an agent cannot switch the guard off. You edit the settings yourself.
- **Raw git and `gh` calls that ferrule replaces.** The answer names the ferrule command to run instead.
- **Ways around it:** wrappers, `sh -c`, `eval`, aliases, git settings that run commands, interpreter one-liners, and a script written and run in one call.

Some calls are refused only in some forms:

| Call | Refused when |
|---|---|
| `git update-ref` | It changes a branch |
| `gh api` | It writes |
| `gh run view` | It has `--log` or `--log-failed`. Use `ferrule ci failed` |

**It is not a sandbox.** The guard reads text and runs nothing. It cannot follow a program that builds a command at run time, such as a script from an earlier call. It refuses a command it cannot read instead of guessing.

### Rebases and merges

`ferrule run rebase` and `ferrule run merge` replace the raw calls. While one is in progress in a run's worktree, only these git calls run there:

- `git add`, `git rm` and read-only git
- `git rebase --continue` and `git rebase --abort` during a rebase
- `git merge --abort` during a merge

### Live checks

A run may need to write to a real repository to test itself. Name that repository at gate 2 with `--live-repo <owner/name>`. While the run's live check is open, `gh api` may write to it, and to no other. Calls that change the host with `--hostname` or `GH_HOST` stay refused.

### Exceptions

`[guard] allow` in `ferrule.toml` allows a raw call again:

- An entry matches whole words at the start of a command. `gh issue` allows every `gh issue …`, and `gh iss` allows nothing.
- An entry with more words, such as `git push --dry-run`, allows only that form, and only in the guard. The [deny rule](#permission-rules) stays, because it cannot express a single form.
- An entry has no effect while a rebase or merge is in progress.

### Permission rules

`ferrule setup install` also adds rules to `.claude/settings.json`:

- **Deny** rules for the raw calls and for edits of the protected files. A call in `[guard] allow` gets no deny rule.
- **Allow** rules for these ferrule commands, so Claude Code does not check each call: `stage commit`, `pr push`, `pr open`, `pr publish`, `pr feedback reply`, `issue post` and `board move`.

### Git hooks

The git hooks hold whatever program calls git:

- `pre-commit` and `pre-push` refuse the main branch.
- `commit-msg` strips attribution trailers.

The guard refuses changes to `core.hooksPath`, which would bypass the hooks.

## Development

Ferrule is a Cargo workspace of two crates:

- `ferrule-core` in `crates/core` holds the rules and the guide topics.
- `ferrule` in `crates/app` holds the command line.

Read on:

- [ONBOARDING.md](ONBOARDING.md) takes a new developer from a clone to a first change.
- [ARCHITECTURE.md](ARCHITECTURE.md) describes the modules, the state and the data flow.
- `cargo doc --workspace --no-deps --open` builds the API docs.

CI runs these checks:

```sh
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## License

[MIT](LICENSE)
