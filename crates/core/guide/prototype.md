# prototype — Building a small throwaway prototype

## Prototype

The user picked a prototype as the answer to a question of `fe-author` or `fe-architect`. Keep that agent waiting, and hold back its other answers.

1. Run `ferrule board log {slug} note -- prototype for <agent>: <the question, one line>`.
2. Run `ferrule run scratch {slug}`.
3. Spawn `fe-prober` with: scope `prototype`, the question with its other options, `{run_dir}` and the scratch path.
4. `status=question` → `ferrule guide show question`: the user starts the prototype with the command it names, tries it and answers.
5. Run `ferrule run scratch {slug} --remove`.
6. Run `ferrule board log {slug} note -- prototype answered`.
7. Relay the answer with the other answers to the agent that asked. It records the answer in `decisions.md`.

`status=blocked` → the prototype outgrew its limits:
1. Do steps 5 and 6.
2. Then relay the answers you held back to the asking agent, with the reason: it asks the question again without the prototype option.
