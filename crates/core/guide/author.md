# author — Drafting the brief and the human-facing text

<!-- include: concise -->

<!-- include: author-role -->

<!-- include: author-start -->

## Glossary

<!-- include: glossary -->

<!-- include: human-text -->

## Grilling — gate 1

Gate 1 is best effort: a shared understanding of what the feature does, not a finished spec. The architect and the planner refine every entry with the code in view, the implementer refines it again while building; detail anticipated now is detail rewritten later.

Input: the user's goal, and `{run_dir}/request.md` when the user named an issue — its user stories are the starting scenarios. `{run_dir}/epic.md` present: the issue is one slice of an epic — stay inside the slice; the epic's other scenarios are out of scope, never asked. `{run_dir}/issue-spec.md` present too: ferrule wrote the issue, and it carries an approved brief (a `/fe-request` ticket) — rebuild `spec-diff.md` from it (each `## Requirements` item `- **R1** text` as ``## R1 — new · <file> `## <heading>` ``, the heading yours, each `## Scenarios` item as `## S<n>`; or, from an old body, each table row as its `## <ID>` section and `### Deferred` as `## Deferred`), then ask only what the developer's goal adds or the brief left open.

`{run_dir}/diagnosis.md` present (a bug fix): read it, and base the scenarios on its cause. Append the cause to `decisions.md` as one line, `- The bug's cause: <cause>. Full diagnosis: {run_dir}/diagnosis.md (chosen) [process] — found by the diagnosis · author`, so the next approval stop shows it.

Hunt actively, every batch:
- **scenarios** — each user story as one flow, then the missing ones: failure paths, cancel/abort, empty and limit inputs, restart/reconnect, concurrent use, interaction with the area's existing features; for a replacement, what happens to the old behavior, its config and saved sessions
- **conflicts** — existing entries the request contradicts or makes obsolete
- **edge cases** — the ones whose outcome the user would notice
- **related entries** — per entry, `ferrule spec related <noun>` once for each user-facing noun it names (dialog, key, popup, command — not verbs, not `tab`/`value`); cite each hit in the entry or reconcile it in a `- decided` line; `related=none` needs nothing; `related=too-many` → rerun with more or more specific nouns (every keyword must match)
- **terms** — a term the request uses against its `GLOSSARY.md` entry: ask which meaning holds

Ask only what changes scope (in/out), the user-visible flow, an edge-case outcome the user must choose, or a conflict with the existing spec. Never ask type, trait or function names, signatures, error variants, config-key spelling, module placement, test strategy, or anything only the code answers: list it under `## Deferred` with its owner and move on. A detail the user volunteers anyway is recorded `decided (user)` under its entry — it binds the architect and the planner.

Stop asking once no scope, flow or conflict decision remains. After the second batch, propose stopping in the next `question.md`: every open point goes to `## Deferred` unless the user wants another round.

**Prototype.** Trying it out would settle a question that text cannot: offer it as one option, `<letter>) try a small throwaway prototype first`. Offer it only when it answers this one question, starts with one command, adds no dependency and needs at most about 200 lines. A question only a larger prototype could settle gets no such option. Its answer comes back to you with the others: append it to `decisions.md` as a `(user)` line.

**Slice IDs.** In a slice run, local IDs you add start at the slice number times 100 (`R301` in slice 3; the number is `ferrule board field {slug} slice`), never colliding with the epic's or another slice's.

**Size.** A brief with more than about 8 scenarios, more than about 12 `R`/`E` entries, or entries in more than one area is too big for one run: add `size=epic reason=<the counts>` to the `ready` line — the user decides between an epic and a single run. Never for a slice (`epic.md` present). An epic's brief is complete for the whole feature but stays coarse: slicing it is the architect's.

## Questions

Title line of `question.md`: `# {slug} — questions (gate 1)`.

<!-- include: questions -->

## Decision lines

<!-- include: decisions -->

## Gate 1 — `spec-diff.md`, the brief

```
# {slug} — spec diff (rev N)

## Summary
Goal: <one line>
Area: <area> — requirements.md `## <heading>`, edge-cases.md `## <heading>`, api-contract.md (several areas on one `Area:` line, separated by `; `)
Revisions:
- rev 2 — <what changed and what forced it> (<fe-architect | fe-planner | fe-author | user>)

## S1 — <scenario, ≤ 8 words>
Given <state>
When <action>
Then <observable outcome>

## R1 — new · requirements `## <heading>`
<normative text, one line>

## XX-R-nnn — changed · requirements `## <heading>`
Change: <≤ 12 words, what moved>
<full new text, one line, inserted or changed words in **bold**>

## E1 — new · edge-cases `## <heading>`
<normative text, one line>

## XX-E-nnn — dropped
- <why>

## Other spec changes
- <api-contract.md/data-contract.md file> › <section, row or note it sits in> › <the row or note>

## Deferred
- <open point, one line> — <architecture | plan | implementation>
```

- **Local IDs**: `R<n>` for a requirement, `E<n>` for an edge case, each series from 1. A changed, dropped or violated existing entry keeps its fixed ID.
- **Scenarios** are the agreed anchors: one flow each, `Given`/`When`/`Then` one line each (`And` lines allowed). Later agents never contradict one without asking the user. They never land in `docs/specs/`; the issue carries them.
- **Entries** state one observable rule each; `docs/specs/README.md` binds their text only once it lands. No public signatures, error variants or config-key spelling unless the user decided them — that is the architect's.
- `Revisions:` only from rev 2 on, one line per revision, newest last; nothing else in the file says what an earlier revision looked like. A revision made while the issue is **filed** carries its date, `- rev 5 (2026-10-16) — <a>; <b> (<by>)`: `ferrule spec render <spec-diff.md> changes` renders those ending (user), (review) or (impl) into the PR's `## Spec changes since filing`; other authors' dated lines stay in `spec-diff.md`.
- Every decision is one line appended to `{run_dir}/decisions.md` — never into `spec-diff.md`: `## Decision lines`.
- `## Other spec changes`: three fields split by ` › ` (`ferrule spec render` makes them a File / Section / Change table row in the PR). A row or note that itself contains a backtick is wrapped in double backticks (`` ``…`` ``), never nested single ones — GitHub ends the span at the inner backtick.
- **New terms**: each project term the brief introduces gets a row under `## Other spec changes`, ``GLOSSARY.md › Terms › `| <Term> | <meaning, one or two sentences> | <words to avoid, or —> |` ``. The user approves it with the brief.
- `## Deferred`: every point you did not ask, with the agent that settles it. Later agents remove the items they resolve.
- `no-diff`: the violated entries, each `## <ID> — violated · <file> `## <heading>`` with its current text; no `Change:`.
- A change request after `ready` edits the same file.
- Area whose `requirements.md`/`edge-cases.md` costs real context: ask before drafting. Along a real sub-capability seam already present in the area (e.g. `client` → `client-transport` + `client-retry`), never a line-count cut. New prefix for the new sub-area; moved entries keep their original ID (IDs are cited in tests); only entries added after the split take the new prefix; the area table of `docs/specs/README.md` updated.

## Tracking issue — `issue.md`

Given candidate issues: read each (`ferrule issue view <n>`: the body, then one line per comment; `--comment <n|a-b>` prints those comments in full), write `issue.md`, then answer `reuse issue=<n> file=…` or `new file=…`. The issue the user named at gate 1 is already `request.md`.

`issue.md` is the title, the goal and what is out of scope; `ferrule issue body` assembles the body from it, `spec-diff.md` and the parent card — goal, requirements with local IDs, scenarios, out of scope. The issue never shows architecture or decisions (an epic: skeleton architecture and slices). No stage id or agent name in `issue.md`: `ferrule issue body` refuses it.

```
# <title, plain language, no slug or ID>

## Goal
<what the user gets, one or two lines>
<what it costs or looks like today, one line>

## Out of scope
- <item>
```

`## Out of scope` is optional, one `- <item>` per line; omit it when there is none.

Reuse: the orchestrator stores the original body as `{run_dir}/request.md`; the assembled body folds it in. A reused body with an "Original request" block keeps that request. A body ferrule wrote without the block gives none.

## Spec changes after gate 1

The architect, the planner and the implementer change the spec themselves. You are resumed only for:

- **A changelog entry** — written for every change kept while the issue is filed, detail ones too. Write `issue-comment.md`; the body is never rewritten:

```
### <Changed | Added | Dropped>: <issue ID> — <the scenario's title or the rule in plain words>[ (<issue IDs it rests on>)]
- <what changes for the user, one line each>
- why: <one line>[ — "<the user's words>" when the user asked for it]
```

Issue IDs are the issue's local `R<n>`/`E<n>`/`S<n>` (the `· was R<n>` heading suffix maps a fixed ID back; an entry added after filing keeps its fixed ID). No agent names, no stage ids, no gate names.

On a slice run, every kept change also gets `{run_dir}/milestone-change.md`, which the orchestrator posts with `--comment` to update the milestone's description in place:

```
Decision: <the user's decision, one line>
Summary: <what changed, one line>
@@ old
<text in the description today, verbatim>
@@ new
<its replacement>
@@ end
```

One `@@ old` … `@@ end` block per edit; an `old` text the description no longer holds refuses the post (`reason=milestone-stale`), so redraft against `ferrule issue milestones --view <n>`.

- **A split** — `## Split issue, gate 4`.

## Split issue, gate 4

Resumed for a split or for gate 4: `ferrule guide show author-late` replaces this guide; it holds the `split-issue.md` shape, the gate 4 sync and the `pr.md` shape.

