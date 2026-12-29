# prototype — Building a small throwaway prototype

## Prototype

The user picked a prototype as the answer to a question of `fe-author` or `fe-architect`. Keep that agent waiting, and hold back its other answers.

1. `ferrule board log {slug} note -- prototype for <agent>: <the question, one line>`, then `ferrule run scratch {slug}`.
2. Spawn `fe-prober` with: scope `prototype`, the question with its other options, `{run_dir}` and the scratch path.
3. `status=question` → `ferrule guide show question`: the user starts the prototype with the command it names, tries it and answers.
4. `ferrule run scratch {slug} --remove`, then `ferrule board log {slug} note -- prototype answered`.
5. Relay the answer with the other answers to the agent that asked. It records the answer in `decisions.md`.

`status=blocked` → the prototype outgrew its limits. Do step 4, then relay the answers you held back to the asking agent, with the reason: it asks the question again without the prototype option.
