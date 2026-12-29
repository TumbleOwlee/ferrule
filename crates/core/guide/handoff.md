# handoff — Agent status lines, files and summaries

## Agent hand-off

Every agent writes its full output to a file and ends its turn with a **status line** — nothing else.

```
status=<token> [file=<path>] [summary=<path>] [stage=s<n>] [issue=<n>] [reason=<one line>] [count=<n>] [delta=<n>] [user=<n>] [spec=<n>]
```

| Agent | `status` tokens | `file` | `summary` |
|---|---|---|---|
| fe-author | `question` (`count=` decisions) · `ready` (`count=` `R`+`E` entries at gate 1; `size=epic reason=` when the brief is too big for one run) · `no-diff` (`count=0`) · `reuse` (`issue=`) · `new` — both with `file=` `issue.md` | `{run_dir}/spec-diff.md`, `question.md`, `issue.md`, `issue-comment.md`, `split-issue.md`, `pr.md` | none — `ferrule prompt lines` quotes each file |
| fe-architect | `question` (`count=` decisions) · `ready` (`count=` new + changed components; `slices=` path when it wrote an epic; `fixed=` and `needs-user=` finding IDs when answering a design-check pass-back) · `no-arch` · `split` (`reason=`) · `behavior-change` (`reason=`, non-behavior run) · `draft` (`mode=draft`, one competing design) | `{run_dir}/architecture.md`, `question.md`, `slices.md` (epic), `design-<k>.md`; edits `spec-diff.md` | `{run_dir}/architecture.summary.md` |
| fe-checker | `done` (`count=` findings) | `{run_dir}/check-comprehension.md`, `check-zoom-out.md` | none — the stop quotes them |
| fe-prober | `ready` (`reproduced=` yes or no) · `question` (`count=1`) · `blocked` (`reason=`, a prototype over its limits) | `{run_dir}/diagnosis.md`, `question.md` | none — the next stop quotes the cause |
| fe-planner | `question` (`count=` decisions) · `arch-gap` (`reason=`) · `split` (`reason=`) · `behavior-change` (`reason=`, non-behavior run) · `ready` (`count=` stages, `spec=` `spec-diff.md` revs it wrote) | `{run_dir}/plan.md`, `question.md`; edits `spec-diff.md` | `{run_dir}/plan.summary.md` |
| fe-implementer | `inreview` (`delta=`) · `committed` (`sha=`, `delta=`) — `delta=` counts spec changes · `rebased` · `merged` (`stage=`, a conflict resolved) · `question` (`count=` decisions) · `blocked` (`reason=`) | stage card (`stage=`), `question.md` | none — the card is the summary |
| fe-reviewer | `clean` · `findings` (`count=` blockers+majors, `user=` `Needs user` items, `stage=` list) · `blocked` | `{run_dir}/review.md` | `{run_dir}/review.verdict.md` |

`file` is lossless, for the next agent: as long as it must be. `summary` is for the user: decisions and open findings only, rewritten whole on every pass, capped at 25 lines / 2 KB, the stage table of plan.summary.md not counted (`ferrule prompt show` refuses a larger one and exits 3 — the agent trims it).

- `question` = a batch of decisions in `{run_dir}/question.md` (`ferrule guide show question`).
- A refused ferrule command names its fix in `hint=`; `ferrule <cmd> --help` lists its outputs and refusals.
- An agent returning more than the status line is told to move the rest into its file and answer again.
- A status line naming a file the user must approve (`spec-diff.md`, `pr.md`, a `summary=` path) → the stop's `ferrule prompt render` call (`ferrule guide show approval`): it opens the files outside the context (`ferrule prompt show`) and quotes only their `ferrule prompt lines` lines. Exit 3 = a summary over its cap: the agent that wrote it trims it, never show the full file instead.

At gate 1, the design checks, gate 2, a re-plan, a stage or batch review, a branch review, gate 4 and CI the status line goes to `ferrule gate next {slug} <gate1|checks|gate2|replan|stage|gate3|gate4|ci> <status line>`: it logs the typed event (`plan-review=`, `review=`, `ci=`, `replan=pre-authorized`) and prints `next=`, `run:` the command, `do:` what to do and `guide:` the topic to read; `ferrule gate next --help` has the rules.

Reviewer scope tokens: `plan` (gate 2), `plan from s<n>` (`ferrule guide show replan`), `stage s<n>`, `branch` (gate 3).
