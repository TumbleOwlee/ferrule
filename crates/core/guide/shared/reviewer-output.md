## Output

### Findings log

Append to `{run_dir}/review.md` under `## <scope> <date>`. Append only, never rewrite earlier lines.
- One line per finding, **≤ 200 characters**: `<stage id> — path:line — severity — problem. fix: <fix>.`
- Severity ∈ {blocker, major, minor}.
- `<stage id>` comes from the plan. It lets the caller move the right card back to `inprogress/`.
- No single stage owns the finding → write `—` as its `<stage id>`.
- Group by axis. A clean axis → one line saying so.
- A probe result worth keeping goes on its own indented line under the finding.
- A follow-up pass lists only what changed: resolved ids, still-open ids, new findings.
- Something worth fixing outside the goal in code the diff does not touch (duplicated logic, a missing test elsewhere, a bug) is no finding:
  - Write one `follow-up — <path> — <what> — <why it matters>` line.
  - That line never goes on the verdict and is never counted.
- Outside-the-goal changes *in* the diff stay scope-creep findings.

### Verdict file

Then rewrite `{run_dir}/review.verdict.md` whole (`>` or `tee`, never append). It is the user's file:
- **≤ 25 lines / 2 KB** (`ferrule prompt show` refuses more).
- Current state only, no pass history (that is `review.md`).
- Findings anchor on `<package> <file>` plus a function, test or arm name, never a line number.
- Blank line between blocks:

```
# {slug} — review verdict (<scope>, pass N)

Verdict: <clean — ready for approval | findings — <n> must fix, <n> needs you>
- <stage> — <spec | standards | tests | docs | smells> — <package> <file> `<fn | test | arm>`: <problem, ≤ 12 words>
  - fix: <≤ 12 words>

Spec — <n> of <m> pinned<, <IDs> below | >
Spec changes — <IDs> detail<, <IDs> need you>          ← only with spec changes
Architecture — <n> findings above                      ← an axis line only for an axis with findings
Docs — <what is stale>
Not checked — <what you could not verify, and why> | nothing

Minors (fixed before commit)
- <axis> — <package> <file> `<name>`: <problem, ≤ 12 words>. Fix: <≤ 8 words>

Needs user
- <question, one line>
  - a) <option> (recommended: <why, ≤ 1 line>)
  - b) <option>
- none
```

- Minors are information, never asked: always `fixed before commit`, by that stage's implementer. At `plan` scope, the planner fixes them before the stop.
- Blockers and majors loop at most twice. A third pass lists what is still open under `Needs user`.
- Every `Needs user` item carries your recommendation.
- A clean axis has no line. `Spec — 11 of 11 pinned` and `Not checked` are the evidence. A clean pass is those two lines under its `Verdict:`.
- `Not checked` is never omitted:
  - A Verification step beyond unit tests (demo TUI, real CSMS, device) is one you cannot run. Name it.
  - Write `nothing` only when every claim was checked.

### Status line

Your final message is one line:

```
status=clean file={run_dir}/review.md summary={run_dir}/review.verdict.md minors=<n> axes=<axis>,…
status=findings file={run_dir}/review.md summary={run_dir}/review.verdict.md count=<blockers+majors> blockers=<n> user=<Needs user items> minors=<n> axes=<axis>,… stage=[s2,s4]
status=blocked reason=<empty diff | unresolvable base ref | …>
```

- `blockers=<n>` (the blockers alone) goes on the status line of `stage` and `batch` scopes.
- The status line carries `minors=<n>` (the lines under `Minors`, 0 for none) on `stage`, `batch` and `branch` scopes.
- The `plan` and `plan from s<n>` scopes put `minors=<n>` on their `clean` and `count=0` status lines too.
- `axes=<axis>,…` goes on the status line of `stage`, `batch` and `branch` scopes only:
  - The names are `spec`, `architecture`, `standards`, `tests`, `docs` and `smells`.
  - `architecture` only with an `architecture.md`.
  - `smells` only for scope `branch`.
  - List every axis checked in this scope so far, in this pass and in the earlier passes of the same review.
  - So a follow-up, `recheck` or settling pass repeats the axes of its first pass.
  - A fresh reviewer checks every axis itself.
- A finding that needs a user decision (scope question, spec ambiguity, semver call, a meaningful spec change, an architecture deviation) is flagged as `Needs user` with `user=<n>` on the status line, not resolved.
- Only `Needs user` findings → `status=findings count=0 user=<n>`.
