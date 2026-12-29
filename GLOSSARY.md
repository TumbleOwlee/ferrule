# Glossary

The terms of this project. Use them as defined here, and not the words under Avoid.

| Term | Meaning | Avoid |
|---|---|---|
| Run | One change on its way through the workflow, named by a slug | session |
| Gate | A point where the user approves: brief, architecture, plan, PR | checkpoint |
| Stop | A pause for the user: an approval, a question or a blocked stage | gate |
| Stage | One step of the plan, `s1`, `s2` and so on, with its own commit | phase |
| Card | The board's record of a run or a stage | ticket |
| Run card | The card that stands for a whole run, beside its stage cards | parent card |
| Event | One line of a card's log, such as `commit=<sha>` | — |
| Artifact | A file an agent writes for the run, such as `plan.md` | — |
| Gauntlet | The project's format, lint and test steps | CI |
| Tier | How a stage is reviewed: `own`, `batched` or `skipped` | — |
| Epic, slice | A feature too big for one run, and one of its parts | — |
| Topic | One page of the workflow's instructions | — |
| Refusal | An answer that says no and names the fix | error |
| Board | ferrule's database of runs. It holds one card per run and one per stage | — |
| Brief | `spec-diff.md`, which holds the scenarios and the proposed spec entries | spec |
| Worktree | A second checkout that git keeps for the same repository. A run works in its own | main checkout |
| Scratch checkout | A throwaway checkout of the main branch for a diagnosis or a prototype. It has no branch | — |
| Follow-up | Something a run noticed outside its goal. The user picks which ones ferrule files as issues | finding |
| Guide override | A project's file in `.ferrule/guide/` that replaces or extends a topic | — |
| Severity | The weight of a review finding: blocker, major or minor | priority |
| Important step | A step whose skipping changes the result although no command notices. It leaves a line that ferrule checks | — |
| Review point | A stage after which a review runs: a stage of tier `own`, or the last stage of a batch | — |
| Batch | Up to 3 stages of tier `batched` in a row that share one review | — |
