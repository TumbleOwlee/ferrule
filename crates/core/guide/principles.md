# principles — Rules every run follows

## Principles

Every run, `/fe-request` included.

- Replaces any generic workflow skill (`/workflow`); `docs/specs/` is already the PRD and design record.
- Branch off `{main}`, never commit to `{main}`. `<type>/{slug}`, type ∈ {`feat`, `fix`, `docs`}. **Enforced:** `ferrule hook git pre-commit` refuses a commit on `{main}` and `ferrule hook git pre-push` a push targeting it.
- **Orchestrator never changes spec or code and never reads spec, code, or any agent-written file.** It spawns agents, relays one question at a time between agent and user, and runs ferrule for every mechanical step: `ferrule run init|cleanup`, `ferrule gate approve`, `ferrule stage replan`, `ferrule ci wait`, `ferrule issue post`, `ferrule pr push|publish`, `ferrule board move`, `ferrule ci gauntlet`. Every other output is an agent's file (`ferrule guide show handoff`).
- **Gate 1 is a best-effort grilling, drafted by `fe-author`.** Existing spec + the request's user stories, nothing about current code. It settles scope, scenarios and the edge cases the user cares about; every other point is deferred to the agent that settles it, never anticipated.
- **Issue and PR are the orchestrator's alone**, assembled by ferrule from the run's files (`ferrule issue post`, `ferrule pr push`, `ferrule pr publish`), never retyped. Issue = goal, requirements, scenarios; PR = everything about how; neither names a stage or an agent. No agent but `fe-author` learns an issue or PR number exists — spawn briefs never carry one.
- **An agent's self-reported verification is not verification.** Re-run the tools.
- **A split of an area whose spec costs real context is `fe-author`'s to propose** at gate 1 and the user's to approve, never silent.
- **Instructions arrive per step.** `ferrule gate next` names the topic for what comes next as `guide: ferrule guide show <topic> --slug {slug}`; read it then, not before.

## Principles — implementation

Gate 2 onward.

- **A non-behavior change, a change that needs no observable behavior to change, skips gate 1** and starts at `ferrule guide show architecture`: no `spec-diff.md`; parent card records `gate1: skipped`. Architecture or planning finds a behavior change (`status=behavior-change`) → stop, run gate 1 with the reason, resume the same agent with the `spec-diff.md` path.
- Gate 2 onward delegates to agents. **All agents Sonnet or better.**
- **The draft PR is the user's review surface** (`ferrule guide show stages --section 'Every stage'`; promoted at gate 4, `ferrule guide show gate4`). Feedback re-enters the run only through `ferrule guide show feedback`.
- **One git worktree per run**, `{worktree}` — inside the project directory (agent-reachable), ignored with the rest of `.ferrule/`. Created only by `ferrule gate approve {slug} gate2` (first thing to touch disk); removed by `ferrule run cleanup` at the end of the run.
- **One implementer at a time**, stages in plan order.
- **A follow-up in the same scope resumes the agent that did the first pass** (`SendMessage`) — reviewer, planner, architect, author — never a respawn; fresh only when that agent is gone (a resumed session) and where a topic says so: every gate 3 `branch` review, a re-plan's planner, each new implementer.
- **The run ends when the PR is ready and CI is green** — then `ferrule run cleanup` removes the worktree and local branch and archives the run; a run without a PR ends at `ferrule run cleanup` under its CI exemption (a request run, or a feature run whose issue is not open). Merge happens outside the workflow. A run the user gives up ends at `ferrule run abandon {slug}` instead (`ferrule guide show cleanup`, `## Abandon`): it lists first, `--confirm` only on the user's word.
- **Every state change moves a task-board card.** State living only in conversation dies with the session.
- **Every stop is logged** — `ferrule prompt render` logs `stop kind=<question|approval|stage|blocked>` on the parent card as it renders the stop (`approval`: gate, architecture, epic and re-plan stops). `ferrule run metrics` counts them at the end of the run. A workflow change that adds stops or agents names its expected effect on the metrics in its PR.
