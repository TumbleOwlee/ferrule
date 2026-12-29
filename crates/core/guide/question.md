# question — Relaying an agent's decision batch

## Relayed question

An agent's `status=question` names `{run_dir}/question.md`.

1. `grep -E '^## [0-9]+\.|^Why you:' {run_dir}/question.md` shows each question's heading and reason. This is the one look into the file before the render.
2. A question without a real `Why you:` → send it back before the render.
   - The agent records it as `(chosen)` and rewrites `question.md` without it.
   - It answers `ready` instead when no question is left.
3. Only then run `ferrule prompt render {slug} question --where <gate or s<n>> --agent <agent>`. It prints the file whole as the prompt, never in the viewer.
   - Always pass `--agent`, because the check of the answers reads it.
   - The order matters: the render logs `count=`. `ferrule gate next`, or `ferrule gate ready` for the architect, expects that many `(user)` lines.
4. Send the answers back to the agent that asked (`ferrule guide show principles --section 'Principles — implementation'`) in one message, numbered.

### Answers

- An implementer's answered decision:
  - Design-grade → the implementer appends it to `decisions.md` as `(user) [design]`.
  - Behavioral → it lands as a spec change with its `spec-delta`.
  - The next card move's draft render shows either.
- A decision marked `Assumes: <n> = <option>`, and the user answered `<n>` otherwise → it is void.
  - The agent asks it again in its next `question.md`.
  - It does the same with a decision that depended on an answer and waited.

### Prototypes and drafts

- An answer that picks a prototype → `ferrule guide show prototype` before any answer is relayed.
- An answer that accepts competing designs → `ferrule guide show architecture`: its drafts are spawned before the architect is resumed.
- An answer that does both: spawn the drafts first, although no answer is relayed yet. Read the topic `prototype` only once every spawned draft has answered `status=draft`, because its prober overwrites the `question.md` the drafts read.
