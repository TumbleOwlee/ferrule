# principles — Rules every run follows

## Principles

These bind every run, `/fe-request` included.

- The workflow replaces any generic workflow skill (`/workflow`). `docs/specs/` is already the PRD and design record.
- Branch off `{main}`, never commit to `{main}`. The branch is `<type>/{slug}`, with type ∈ {`feat`, `fix`, `docs`}.
  - **Enforced:** `ferrule hook git pre-commit` refuses a commit on `{main}`, and `ferrule hook git pre-push` a push targeting it.
- **Orchestrator never changes spec or code and never reads spec, code, or any agent-written file.**
  - The one exception: the `Why you:` lines of `question.md`, before the question is shown (`ferrule guide show question`).
  - It spawns agents.
  - It relays one question at a time between agent and user.
  - It runs ferrule for every mechanical step: `ferrule run init|cleanup`, `ferrule gate approve`, `ferrule stage replan`, `ferrule ci wait`, `ferrule issue post`, `ferrule pr push|publish`, `ferrule board move`, `ferrule ci gauntlet`.
  - Every other output is an agent's file (`ferrule guide show handoff`).
- **Gate 1 is a best-effort grilling, drafted by `fe-author`.**
  - It builds on the existing spec and the request's user stories, with nothing about current code.
  - It settles scope, scenarios and the edge cases the user cares about.
  - Every other point is deferred to the agent that settles it, never anticipated.
- **Issue and PR are the orchestrator's alone.**
  - Ferrule assembles them from the run's files (`ferrule issue post`, `ferrule pr push`, `ferrule pr publish`). They are never retyped.
  - The issue holds goal, requirements and scenarios. The PR holds everything about how. Neither names a stage or an agent.
  - No agent but `fe-author` learns an issue or PR number exists. Spawn briefs never carry one.
- **An agent's self-reported verification is not verification.** Re-run the tools.
- **A skipped step goes back to its agent.** `reason=step` names the step, and the hint names who does it. Resume that agent, or do the step yourself when it is yours. Then repeat the refused command. The user gets no stop for it.
- **A split of an area whose spec costs real context is `fe-author`'s to propose** at gate 1 and the user's to approve, never silent.
- **Instructions arrive per step.** `ferrule gate next` names the topic for what comes next as `guide: ferrule guide show <topic> --slug {slug}`. Read it then, not before.

## Principles — implementation

These bind from gate 2 onward.

- **A non-behavior change, a change that needs no observable behavior to change, skips gate 1** and starts at `ferrule guide show architecture`.
  - There is no `spec-diff.md`. The parent card records `gate1: skipped`.
  - Architecture or planning finds a behavior change (`status=behavior-change`) → stop, run gate 1 with the reason, then resume the same agent with the `spec-diff.md` path.
- Gate 2 onward delegates to agents. **All agents Sonnet or better.**
- **The draft PR is the user's review surface** (`ferrule guide show stages --section 'Stage rules'`).
  - It is promoted at gate 4 (`ferrule guide show gate4`).
  - Feedback re-enters the run only through `ferrule guide show feedback`.
- **One git worktree per run**, `{worktree}`.
  - It sits inside the project directory, where agents can reach it, and is ignored with the rest of `.ferrule/`.
  - Only `ferrule gate approve {slug} gate2` creates it, as the first thing to touch disk.
  - `ferrule run cleanup` removes it at the end of the run.
- **One implementer at a time**, stages in plan order.
- **A follow-up in the same scope resumes the agent that did the first pass** (`SendMessage`): reviewer, planner, architect, author. It is never a respawn.
  - Use a fresh one only when that agent is gone (a resumed session), and where a topic says so: every gate 3 `branch` review, a re-plan's planner, each new implementer.
- **The run ends when the PR is ready and CI is green.**
  - Then `ferrule run cleanup` removes the worktree and local branch and archives the run.
  - Also, a run without a PR ends at `ferrule run cleanup` under its CI exemption: a request run, or a feature run whose issue is not open.
  - Merge happens outside the workflow.
  - A run the user gives up ends at `ferrule run abandon {slug}` instead (`ferrule guide show cleanup`, `## Abandon`). It lists first. Use `--confirm` only on the user's word.
- **Every state change moves a task-board card.** State living only in conversation dies with the session.
- **Every stop is logged.**
  - `ferrule prompt render` logs `stop kind=<question|approval|stage|blocked>` on the parent card as it renders the stop. `approval` covers gate, architecture, epic and re-plan stops.
  - `ferrule run metrics` counts them at the end of the run.
  - A workflow change that adds stops or agents names its expected effect on the metrics in its PR.
