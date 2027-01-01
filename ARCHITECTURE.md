# Architecture

Ferrule is one binary that several programs call:

- The orchestrating agent and its subagents run it as a command line.
- Claude Code calls it as a hook before each shell command.
- Git calls it as a hook before a commit or a push.
- You call it to install it and to look at a run.

It has no daemon and no server. Each call reads its state from disk, answers and exits.

[README.md](README.md) describes the workflow and every command. [docs/specs/](docs/specs/README.md) states what must be true. This file describes how the code is built.

## System context

```mermaid
flowchart LR
    CC["Claude Code<br/>agents and hooks"] --> F["ferrule"]
    GIT["git hooks"] --> F
    USER["User"] --> F
    F --> DB[(".ferrule/state.db")]
    F --> RUN[".ferrule/runs/&lt;slug&gt;/"]
    F --> G["git"]
    F --> GH["gh<br/>GitHub"]
    F --> CURL["curl<br/>Jira, Bitbucket"]
    F --> STEPS["Gauntlet and<br/>test commands"]
```

Ferrule uses no HTTP or git library. It runs `git`, `gh` and `curl` as subprocesses.

## Crates

| Crate | Path | Role |
|---|---|---|
| `ferrule` | `crates/app` | The command line: arguments, help texts, output and exit codes |
| `ferrule-core` | `crates/core` | The rules, the state and the shipped texts |

`ferrule` depends on `ferrule-core`, never the reverse. The core crate does not know clap.

Two directories in `crates/core` hold text that is compiled into the binary:

- `guide/`: the workflow's instructions, one file per topic, with shared parts in `guide/shared/`
- `install/`: the agent, skill and support files that `ferrule setup install` writes

## Core modules

State and files:

| Module | Responsibility |
|---|---|
| `store` | Opens `state.db`, migrates it and runs transactions |
| `card` | The board: cards, allowed moves, the event vocabulary and the typed log |
| `artifacts` | Reads and writes the files of a run directory |
| `project` | Finds the project root, the main checkout and a run's paths |
| `config` | Loads `ferrule.toml` |

Rules of a command group:

| Module | Responsibility |
|---|---|
| `run` | Gates, stages, tiers, test proof, gauntlet, push, rebase, merge, rebuild, archive and the step checks |
| `prompt` | The message of each stop and the marker of what the user was shown |
| `issue` | Issue filing, a reused issue's request and an epic's changelog |
| `pr` | Publishing to the hosts and the review threads |
| `hook` | The shell grammar and the guards on commands |
| `install` | Generated files, the lock file, settings, git hooks and version checks |
| `guide` | Topics, project overrides and placeholders |
| `spec` | Spec entries and a run's `spec-diff.md` |

Shared:

| Module | Responsibility |
|---|---|
| `body`, `stage_list` | Assemble issue and PR bodies |
| `remote` | Issue trackers and code hosts |
| `git` | Runs git for the other modules |
| `markdown`, `term` | Read markdown and style it for a terminal |
| `refusal` | The one shape of a refused command |

`git`, `markdown`, `refusal` and `term` depend on no other module. The other modules are not strictly layered. `run`, `pr` and `prompt` call each other, for example, because an approval renders and publishes.

## Command flow

1. `legacy::rewrite` maps an old command name to its current one.
2. clap parses the arguments into `cli::Cli`.
3. `install::pinned` refuses when the project is pinned to another version. `setup` and the Claude Code hooks are exempt.
4. `main` calls the `run` function of the group's module in `commands/`.
5. That module opens the board, the settings and the hosts it needs, and calls the core.
6. The core returns a value. The command prints it and returns an exit code.

### Refusals and errors

A refusal and a failure take different paths:

| | Refusal | Failure |
|---|---|---|
| Meaning | The rules said no | Something broke |
| Examples | A gate out of order, a dirty worktree | The database, git or the filesystem failed |
| In code | A value that renders a `Refusal` | An `Err` that reaches `main` |
| Output | `<verb>=refused reason=… hint=<fix>` on stdout | `ferrule: <error>` on stderr |
| Exit code | 1, 2 or 3 | 4 |

The hint matters because the reader is usually an agent. It names the next command to run.

The version check runs before any command and prints its refusal on stderr.

## State

### Board

`.ferrule/state.db` is a SQLite database in the main checkout. A command in a worktree finds it through git's common directory, so all worktrees share one board.

| Table | Holds |
|---|---|
| `cards`, `card_fields` | One card per run and per stage, with its state and fields |
| `events`, `event_args` | Each card's log |
| `approvals` | What the user was last shown |
| `gauntlet_cache` | Passed gauntlets, by git tree and steps |
| `archives`, `archive_files`, `metrics` | Ended runs |

A card is `open`, `inprogress`, `inreview` or `done`. `card::board` decides which moves are allowed. A stage cannot be done before its commit is verified, for example.

The log is the source for most decisions. Three types describe an event:

- `vocab::Event` states where an event may appear and which words it takes. Every line is checked against it.
- `entry::Entry` is an event ferrule writes.
- `typed::Typed` is an event ferrule reads.

Migrations are a list in `store`. SQLite's `user_version` counts the ones applied. A database from a newer ferrule is refused.

A debug build never migrates the shared board. When the shared board is older, the build works on its own copy, `.ferrule/state.dev.db`.

### Run directory

`.ferrule/runs/<slug>/` holds what agents write: the brief, the architecture, the plan, reviews and PR text. `artifacts::Artifact` names each file. Code reads them through `RunDir`, never by a path of its own.

The board records progress and approvals. The files hold content.

`.ferrule/scratch/<slug>/` is a throwaway checkout of the main branch, on no branch. `run::scratch` adds it for a diagnosis or a prototype and deletes it afterwards.

## A run

```mermaid
sequenceDiagram
    participant A as Agent
    participant F as ferrule
    participant B as Board
    participant H as Git and host
    A->>F: gate approve slug gate2
    F->>H: file the issue, add the worktree
    F->>B: create the stage cards
    A->>F: stage commit card
    F->>H: git commit
    F->>B: commit=sha
    A->>F: pr push slug
    F->>B: is the head a verified stage commit?
    F->>F: push-level gauntlet steps
    F->>H: git push, open or update the PR
    F->>B: pushed=sha
    A->>F: gate next slug stage reviewed=s<n> status
    F-->>A: next step and guide topic
```

`run::next` decides what follows an agent's status line. It is the reason an agent never needs the whole workflow in its context.

`run::steps` refuses the step after an important one while the line it leaves is missing.

## Guards

`hook` checks each shell command before Claude Code runs it:

1. `shell` parses the command into simple commands. It looks into wrappers, substitutions and `sh -c`.
2. `classify` and `ghapi` tell what each command does.
3. `guard` refuses the raw calls ferrule replaces. `readonly` is stricter and allows only a fixed list, for the reviewer and checker agents.

The guards above read shell commands. `prober` reads the path of a Write or Edit call instead, for the agent that writes throwaway code.

The guard reads text and runs nothing. A command it cannot read is refused. The git hooks are the second layer, because they hold whatever program calls git.

## Hosts

`remote` puts two traits in front of the hosts:

| Trait | Covers | GitHub | Jira | Bitbucket |
|---|---|---|---|---|
| `IssueTracker` | Issues | yes | yes | no |
| `CodeHost` | Pull requests, threads, checks | yes | no | yes |

A code host also names the most bytes a PR body may have. ferrule shortens a longer body before it sends it.

`Hosts::from_config` builds one of each from `[backend]`. Credentials are read on the first call that needs them.

Trackers differ in how they model an epic. Each hands out its own `IssueFiling`, so callers never ask what a tracker can do:

- GitHub files an epic as a milestone.
- Jira files an epic as an issue.

## Concurrency

Several agents may run ferrule at the same time. Each call is its own process, and SQLite coordinates them:

- The database uses write-ahead logging, so readers do not wait for a writer.
- `Board::read` runs in one transaction and sees one snapshot.
- `Board::write` takes the write lock at its start and rolls back on an error.
- A second writer waits up to 5 seconds.

Calls to git and the hosts are not part of a transaction. Commands with several steps are built so that a rerun picks up what is already done. Gate 2 adopts an issue it filed earlier, for example.

Within a process, threads only move data to and from a subprocess. Gauntlet steps run one after another. Each gets its own process group, so a timeout also ends what the step started.

## Design rules

- **One reader per file format.** Commands do not parse a workflow file on their own.
- **No trust in reports.** Ferrule checks a reported commit against git and the board.
- **No cached run state.** Each read sees the latest write.
- **One source per text.** A text that several topics need lives in `guide/shared/`.
- **Help is part of the interface.** Tests compare the status lines in the code with each command's `--help`.
- **No silent skip.** A step that changes the result leaves a line, and ferrule refuses the next step without it.
