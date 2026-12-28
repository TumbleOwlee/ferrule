# Onboarding

This guide takes a new developer from a fresh clone to a first change. It assumes you know Rust and git.

## Ferrule in short

Ferrule makes coding agents follow a process. A change becomes a **run** that passes several **gates**, and you approve each one. Ferrule keeps the run's state, does the git and GitHub writes, and refuses shortcuts.

This repository uses ferrule on itself. You work on the tool and with it.

## Setup

You need:

- Rust through `rustup`. `rust-toolchain.toml` picks the version.
- A C compiler. SQLite and the tree-sitter grammars are built from source.
- `git`
- `gh`, logged in, when you want to drive a run
- Claude Code, when you want to use the workflow

Build and test:

```sh
git clone https://github.com/TumbleOwlee/ferrule
cd ferrule
cargo build
cargo test --workspace
```

The tests need no network and no GitHub account. They use temporary repositories and a fake `gh`.

Try your build:

```sh
cargo run -- --help
cargo run -- guide list
cargo run -- board vocab
```

### The installed binary

The hooks in this repository call the `ferrule` on your `PATH`, not your build. Install the version that `.ferrule/ferrule.toml` names:

```sh
cargo install --git https://github.com/TumbleOwlee/ferrule --tag v<version> --locked ferrule
```

A binary of another version refuses every command except `setup` and names the fix.

## Reading order

1. The [workflow section](README.md#workflow) of the README.
2. [ARCHITECTURE.md](ARCHITECTURE.md), for the crates and the data flow.
3. [docs/specs/README.md](docs/specs/README.md), for how requirements are written and numbered.
4. The API docs: `cargo doc --workspace --no-deps --open`. Start at `ferrule_core`.
5. One command from end to end. `ferrule board move` is a good first one:
   - `crates/app/src/commands/board.rs` parses it and prints the answer.
   - `crates/core/src/card/board.rs` decides whether the move is allowed.
   - `crates/app/tests/card.rs` tests it through the binary.

## Terms

| Term | Meaning |
|---|---|
| Run | One change on its way through the workflow, named by a slug |
| Gate | A point where the user approves: brief, architecture, plan, PR |
| Stop | A pause for the user: an approval, a question or a blocked stage |
| Stage | One step of the plan, `s1`, `s2` and so on, with its own commit |
| Card | The board's record of a run or a stage |
| Event | One line of a card's log, such as `commit=<sha>` |
| Artifact | A file an agent writes for the run, such as `plan.md` |
| Gauntlet | The project's format, lint and test steps |
| Tier | How a stage is reviewed: `own`, `batched` or `skipped` |
| Epic, slice | A feature too big for one run, and one of its parts |
| Topic | One page of the workflow's instructions |
| Refusal | An answer that says no and names the fix |

## Making a change

A change to behavior goes through the workflow. Run `/fe-feature` in Claude Code and describe what you want. Use `/fe-request` when you only want to file the requirement.

A change that keeps the behavior, such as docs or a refactoring, needs no run. Work on a branch. The git hooks refuse commits and pushes to `main`.

Inside Claude Code, a guard refuses raw `git commit`, `git push` and most `gh` writes. Outside a run, use:

```sh
ferrule stage commit --no-run -m "<message>"
ferrule pr push --no-run
```

### Checks

CI runs these three commands. Run them before you push:

```sh
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

### Conventions

- Unit tests are named `ut_<behavior>` and sit next to the code. Integration tests are named `it_<behavior>` and sit in `crates/app/tests/`.
- A test's doc comment names the spec IDs it proves, such as `GA-R-116`.
- Public items in `ferrule-core` need a doc comment. Clippy fails without one.
- Comments never name a run, a finding, an issue or a PR of this repository.
- Code follows the spec. When they disagree, one of them has a bug.

## Tests

| Kind | Where | What it does |
|---|---|---|
| Unit | `crates/core/src` | Tests one module, with an in-memory board or a temporary repository |
| Integration | `crates/app/tests` | Runs the built binary |
| Golden | `crates/app/tests/fixtures/expected` | Compares stdout and exit code with a file |
| Consistency | `help.rs`, `guide_sync.rs` | Compares help texts and guides with the code |

Run one test:

```sh
cargo test --workspace -- ut_open_creates_and_migrates_once
```

When you change an output on purpose, rewrite the golden files and review each difference:

```sh
UPDATE=1 cargo test --workspace
git diff crates/app/tests/fixtures/expected
```

## Common tasks

### Add a command

1. Add the variant to the group's enum in `crates/app/src/commands/<group>.rs`. Its doc comment is the help text.
2. Put the rule into `ferrule-core` and return a value. Print it in the command.
3. Describe every status line and refusal in the command's help.
4. Map a source file with new status lines in `SOURCES` of `crates/app/tests/help.rs`.
5. Add the command to the README.

### Add a log event

1. Add it to `VOCABULARY` in `card/vocab.rs`.
2. Add a variant to `Entry` in `card/entry.rs` when ferrule writes it.
3. Add a variant to `Name` and `Typed` in `card/typed.rs` when code reads it.

### Change the database

Append a step to `MIGRATIONS` in `store.rs`. Never edit an existing step, because boards in use have already applied it.

### Change a guide topic

Edit `crates/core/guide/<topic>.md`. Put text that several topics share into `guide/shared/` and include it. A new topic also needs a line in the `topics!` list in `guide/mod.rs`.

### Add a setting

Add the field with its default to `config.rs`. Then describe it in the README's configuration section.

### Support another host

Implement `IssueTracker` or `CodeHost` in a new module under `remote/`. Then add it to `Tracker` or `Host` in `config.rs`, and to `issue_tracker` or `code_host`.

## Troubleshooting

| You see | Reason and fix |
|---|---|
| `ferrule=refused reason=version` | Your binary is not the pinned version. Follow the hint. |
| `ferrule=dev-copy` | Your debug build took a copy of an older board. Its writes stay in `.ferrule/state.dev.db`. |
| A line with `=refused` | A rule said no. The `hint=` at its end names the fix. |
| `ferrule: <error>` and exit code 4 | Something broke. This is no refusal. |
| `it_every_status_file_is_mapped` fails | A source file prints a new status line. Map it in `SOURCES` and document it in the help. |
| A golden test fails | An output changed. Check whether you meant it, then run with `UPDATE=1`. |

`ferrule run status <slug>` shows where a run stands. `ferrule board show <card>` prints a card with its log.
