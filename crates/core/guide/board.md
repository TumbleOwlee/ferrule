# board — Cards and run artifacts

## Task board

`.ferrule/state.db` holds:
- the cards (*Cards*)
- the gauntlet's pass cache
- one metrics line per finished run (`ferrule run metrics`)
- the archive of every finished run's cards and artifacts (`ferrule run cleanup`). `ferrule run export {slug}` writes one back out as files.

Metrics and archive are never cleaned up. Each live run's files sit in `{run_dir}` (*Artifacts*).

### Artifacts

The files of `{run_dir}/`:

| File | Purpose |
|---|---|
| `spec-diff.md` | The gate 1 brief, then the run's spec until `s0`. Local IDs until gate 2. Synced from the branch at gate 4 |
| `decisions.md` | Every decision of the run, one line each, appended by every agent. The one source of `Confirm:` and the PR's `## Decisions` |
| `diagnosis.md` | A bug fix: the cause of the bug, its reproduction and the place of its regression test |
| `architecture.md` | Components, structure, interactions, public surface and code map. The plan's target |
| `architecture.summary.md` | The architecture decisions the user approves, capped |
| `design-<k>.md` | One competing design each |
| `check-comprehension.md` | The result of the comprehension design check |
| `check-zoom-out.md` | The result of the zoom-out design check |
| `check-loop.md` | The state of the design checks before the architecture stop |
| `plan.md` | The gate 2 stages, steps and dependency tree. The implementer's contract |
| `plan.summary.md` | The gate 2 decisions the user approves, capped |
| `plan.prev.md` | `plan.md` as the last plan review saw it, for the follow-up pass |
| `review.md` | Review findings and history, keyed by stage id, append-only |
| `review.verdict.md` | Open findings per stage, rewritten every pass, capped |
| `gauntlet.log` | The full output of the last `ferrule ci gauntlet` |
| `question.md` | An agent's batch of decisions for the user (`ferrule guide show question`) |
| `slices.md` | Epic run: the ordered slices, each later its own issue (`ferrule guide show epic`) |
| `epic.md` | Slice run: the milestone's description. Without milestones: the epic issue's spec and skeleton architecture (`ferrule guide show epic`) |
| `slice-line.md` | Slice run on a tracker without milestones: the slice issue's **Part of epic** line |
| `milestone-change.md` | Slice run: a kept change as edits to the milestone's description |
| `issue.md` | Title, goal and out of scope (`ferrule guide show issue`) |
| `request.md` | The request issue's original body, stored once (gate 1 or reuse) |
| `issue-spec.md` | The brief of a reused issue, when ferrule wrote it |
| `issue-comment.md` | The changelog comment of the latest user-approved spec change after filing |
| `split-issue.md` | An issue split off (`ferrule guide show split`) |
| `follow-up-<k>.md` | Gate 4: an issue for something the run noticed outside its goal |
| `pr.md` | The gate 4 PR title and body (`ferrule guide show gate4`) |
| `pr-feedback.md` | Unresolved PR review threads (`ferrule guide show feedback`) |
| `ci.log` | The output of the last `ferrule ci wait` |

`{run_dir}` is in the **main checkout**.
- Every spawn brief passes its absolute path. An agent in a worktree would resolve a relative one inside the worktree.
- Every ferrule command finds the main checkout itself, from any worktree.

### Cards

A card's state is one of `open`, `inprogress`, `inreview`, `done`. Every move, the implementer's included, is `ferrule board move <card-id> <state>`. "card → `<state>`" in this guide means that call. The move does this:
- It refuses a transition the state table below forbids:
  - a stage to `done` without a `commit=` that a `pushed=` or `gauntlet=pass` on the parent verified
  - a stage started before its `blocked-by`
  - the parent before `gate2`
- It logs `moved=<state>`.
- Once the run has a PR, it re-renders the PR body (`pr-body=…`): the draft form until `ferrule pr publish`, the full form after.

`ferrule board show <id>` prints a card. `ferrule board list` prints every card with its state.

Cards live in the main checkout's database only. A worktree agent gets its own card's id and writes only that card.

| Card | Id | Owner |
|---|---|---|
| parent | `{slug}` | orchestrator, one per run |
| stage | `{slug}.s<n>` | the implementer working that stage |

Cards are agent-only: fields and a log of terse field=value tokens, no prose. Log lines are appended by `ferrule board log`, never rewritten.

```
id: {slug}.s3
parent: {slug}
title: <title>
blocked-by: [{slug}.s2]
files: [src/x.rs, tests/x.rs]
branch: <type>/{slug}
stop: no
---
2026-01-02T14:02 spawn agent=impl
2026-01-02T14:12 checks=pass crates=<packages tested>
```

Stage field `title` = the stage's display name, from the `## Shared` stage table of `plan.md`.

### Log lines

- A log line is `<ISO minute> <event> [key=value …]`. `ferrule board vocab` lists the events.
- Every line an agent writes goes through `ferrule board log <card-id> <event> [k=v …] [-- <text>]`. "log <event>" in this guide means that call.
- The events marked `ferrule` in `ferrule board vocab` (`gauntlet=`, `pr=`, `ci=`, `moved=`, `blocked-start`, …) are logged only by the ferrule command that owns them.
  - `board log` refuses them with `reason=owner` and names that command.
  - `blocked-start -- <blockers>` comes from `ferrule run init … --start-blocked`, the user's approval to start a slice with open blockers.
- A free-text remark on any card (a rename, a correction) is `note -- <text>`, never starting with an event's name. `ferrule board log` refuses that with `reason=typed use=<event>`.
- A mid-run addition to a stage's `files` is logged on its card as `files+=<path>[, <path>] user=approved reason=…`.
- `split=noted` and `split=settled` record a split the user chose (`ferrule guide show split`). The orchestrator logs both, the second only on the user's word.
- A minor handed to another stage is logged as `minor-moved=<verdict line>`, on the stage that gave it up.
- `follow-ups=[<n>, …]` on the parent card lists the filed follow-up issues. `ferrule pr publish` logs it.
- Every line is stamped in UTC, so a resumed session can order events across cards.

### Parent fields

| Field | Meaning | Set by |
|---|---|---|
| `kind` | `epic`, `slice` or `request`, absent on a plain run. `request` is a `/fe-request` run | `ferrule run init` (`request` with `--request`), `ferrule gate approve`, `ferrule board set` |
| `epic` | Slice run on a tracker without milestones: the epic's issue number | `ferrule run init` |
| `milestone` | Epic and slice runs: the milestone's number | `ferrule run init`, `ferrule issue post` |
| `slice` | Slice run: its position in the milestone, from 1 | `ferrule run init` |
| `slices: [<n>, …]` | Epic run: the child issues by slice position, `-` for one not filed yet | `ferrule issue post` |
| `issue` | The run's tracking issue | `ferrule gate approve`, `ferrule issue post` |
| `named-issue` | The issue `ferrule run init --issue` named | `ferrule run init` |
| `pr` | The PR number, set when the draft opens | `ferrule pr push` |
| `branch` | The run's branch | `ferrule gate approve` |
| `gate1` | Approval date, or `skipped` (a non-behavior change) | `ferrule gate approve`, `ferrule board set` |
| `arch` | Approval date, or `no-arch` or `skipped` (no architecture step) | `ferrule gate approve`, `ferrule board set` |
| `gate2` | Approval date | `ferrule gate approve` |
| `gate4` | Approval date, removed by `ferrule stage replan {slug} start` | `ferrule gate approve` |
| `split: [<n>, …]` | Issues split off | `ferrule issue post` |
| `upstream: [<repo>#<n>, …]` | Issues in upstream repositories. No ferrule command reads it | `ferrule board set` |
| `diagnosis` | `reproduced`, `not-reproduced` or `skipped`, on the run of a bug fix | `ferrule board set` |
| `steps` | `checked`: ferrule refuses the step after a skipped one | `ferrule run init` |

- `ferrule board field {slug} <field>` reads one field.
- `ferrule board set` refuses a value for `gate2`, `gate4`, `branch`, `worktree`, `issue`, `named-issue`, `pr`, `milestone`, `slice`, `plan-stop`, `live-repo` and `steps`, which only ferrule's own commands set.
- A field never holds the goal or normative text. The issue holds the goal, and `{run_dir}` the spec.

### States

| Card | `open` | `inprogress` | `inreview` | `done` |
|---|---|---|---|---|
| stage | created from plan | agent took it | green, under review | Committed, pushed and verified by the orchestrator. Reviewed and approved or auto-continued where its tier has a review point |
| parent | gate 1, architecture or gate 2 pending | implementing | The branch review and gate 4, until `ferrule run cleanup` archives it. `inprogress` again for a re-plan asked at gate 4 | Never. The run ends in `ferrule run cleanup` |

Rules:
- **No agent writes its own `done`.** It is the orchestrator's move (table above).
- **Runnable** = every `blocked-by` card `done`.
- Blocking derives from `blocked-by`. There is no blocked state.
- Reconciling cards with git: `ferrule guide show resume`.
- Cards end in `ferrule guide show cleanup`.
