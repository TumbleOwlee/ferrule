# approval — Rendering a stop and recording the answer

## Approval prompt

Every stop is one message. `ferrule prompt render {slug} <kind> [--<flag> …]` renders it, and you relay it verbatim. The orchestrator composes none of it.

The render does this:
1. It picks the files the stop shows from the cards. It shows `spec-diff.md` while the brief is unapproved or its rev moved since the last approval.
2. It opens them in the viewer.
3. It quotes their lines in fixed order.
4. It adds what approving will do.
5. It logs the stop.

`ferrule prompt render --help` lists the kinds and their arguments. Each stop's topic names its call.

### Shapes

A stop has one of two shapes, with one answer grammar each:

| Shape | Used for | Content | Answer line |
|---|---|---|---|
| **Approval** | gate, architecture, epic, stage and re-plan stops | Ends in `Approving will:`, `Options:` (numbered, when the stop has any) and the answer line | `Answer: approve [<n>[: <value>] …] · change <what> · stop` |
| **Question** | an agent's decision batch, a blocked stage, a stage's meaningful spec changes | Numbered decisions, lettered options | `Answer: <1: a · 2: b · …> · other <text>` |

In an approval answer:
- `approve 2` → takes option 2.
- `change` → goes to the agent that wrote the file.
- `stop` → halts and keeps the board (`ferrule guide show resume`).
- A `Needs user` item → answered in the same reply by its option letter (`approve · a`) and relayed with the approval. Several items take one letter each, in order.
- `re-plan: <why>` → accepted at any stage stop, at gate 4's stop and in reply to an auto-continue line (`ferrule guide show replan`).

Notices (`auto`, `gate2-notice`, `replan-notice`) are one line. No answer is awaited. They are never logged as a stop.

### Recording

Approved → first run `ferrule gate approve {slug} <gate> [--<flag> …]`, with gate ∈ `gate1`, `arch`, `epic`, `gate2`, `stage`, `replan`, `gate4`. It does this:
- It records the gate's date on the parent card. Approved again → the date is kept (`action=recorded`).
- It does what that gate's topic says approval does.
- It logs `spec-rev=` and `arch-rev=` for the files the stop showed, and `decisions-seen=` for `decisions.md`. So the next stop shows only the files that moved and confirms only the decisions written since.

It refuses and writes nothing:
- A gate approved before the one it follows (`reason=order missing=<gate>`).
- A parent card in a state the gate is not approved in (`reason=state`).

`ferrule gate approve --help` has the table of gates.
