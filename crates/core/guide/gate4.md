# gate4 — The pull request, follow-ups and CI

## Gate 4 — pull request

<!-- done: review=clean -->
- Start when the gauntlet and gate 3 are clean and `ferrule guide show feedback` is at `threads=0`.
- `fe-author`, given the worktree path `{worktree}` and the run directory `{run_dir}`, syncs `spec-diff.md` from the branch's `docs/specs/`. Then it writes:
  - `{run_dir}/pr.md` in **full form**
  - one `follow-up-<k>.md` per thing the run noticed outside its goal. The sources are the implementer cards' `follow-up` lines and `review.md`'s `follow-up — ` lines.
- `fe-author` answers `follow-ups=<n>`.
- `ferrule pr body {slug} full` prints the body it makes.
  - Exit 3 (`body=refused reason=stage-ref stage-ref=… hint=…` or `reason=no-merge-risk`) → resume `fe-author` to fix `pr.md`.
- The full body is the draft with these changes:
  - `## Stages` and `## Review here` are gone.
  - It has its own status line.
  - The `pr.md` prose replaces `## Why`.
  - `## Scenarios covered` replaces `## Scenarios`.
  - Its spec changes come from the synced `spec-diff.md` Revisions lines. So the tick boxes and board state drop out.
  - The remaining sections keep their order.

<!-- done: pr=ready -->
- **One stop**:
  1. On the author's `ready`, run `ferrule gate next {slug} gate4 …`.
  2. Run `ferrule prompt render {slug} gate4`. It shows `pr.md`, every `follow-up-<k>.md` and the branch verdict. After a pre-authorized re-plan it also shows the plan summary.
  - A failed full gauntlet on the head still reaches the stop. It shows `Gauntlet: failed step=<step>`.
  - `re-plan: <why>` → `ferrule guide show replan`.
  - Option 1 narrows the follow-ups. None given → all are filed.
  - `stop` holds for a manual run. Never pre-empt it.

<!-- done: pr=ready -->
- **Approved** → `ferrule gate approve {slug} gate4`, then:

```sh
ferrule pr publish {slug} [--follow-ups <k>,<k> | --follow-ups none]
```

  `ferrule pr publish --help` lists its refusals. Each ends in `hint=<fix>`.

  - `reason=collide ids=…` (another run has landed the same fixed IDs meanwhile) → resume the implementer to renumber them on the branch: spec, test citations and `spec-delta` log. Then `ferrule pr push {slug}` and publish again.
  - `reason=stage-ref` (the body names a stage, exit 3) → resume `fe-author`.
  - `reason=no-merge-risk` (the body lacks its merge risk, exit 3) → resume `fe-author`.
  - `reason=too-large` (the body is over the host's limit after every cut, exit 1) → resume the agent that wrote the text the `hint=` names, then publish again.
  - A failed publish (`reason=host` or its kin, exit 1) → rerun it as is. A PR already ready is not edited again. `pr=ready` is logged once. A filed follow-up (`posted=follow-up issue=<n> k=<k>`) is not filed twice.

  On success, `ferrule pr publish` does this:
  1. It replaces the draft's title and body with the full ones. It opens the PR when the run has none.
  2. It marks the PR ready.
  3. It logs `pr=ready`.
  4. It files every kept follow-up:
     - On GitHub the issue gets a `relates to` link to the run's issue. For a slice run it goes in the milestone its draft names.
     - Without milestones it has `Found in #<issue>` as its last line.
     - An open issue with the same title is adopted.
  5. It logs `follow-ups=[<n>, …]`.
  6. It prints `publish=done pr=<n> follow-ups=<#a,#b|none>`.

  A dropped follow-up is never filed.

<!-- done: ci=0 -->
- **CI**: `ferrule ci wait {slug}` waits for the PR's checks, with the output in `{run_dir}/ci.log`. It logs `ci=`. It prints `ci=<code> [failed=<jobs>]`, the failed run's error lines, then the next step:
  - `ci=0` → `ferrule guide show cleanup`, which records the metrics.
  - `ci=refused reason=no-checks` → the PR has no checks yet and nothing is logged.
    1. Wait a minute and run `ferrule ci wait {slug}` again.
    2. If it still answers `no-checks` after retries, tell the user.
    3. On the user's word only → `ferrule board log {slug} ci-waived -- <why>`, then `ferrule guide show cleanup`.
  - `ci=refused reason=running` → the checks are still running after `ci_wait` and nothing is logged. No stage card moves.
    1. Run `ferrule ci wait {slug}` again.
    2. If it answers `running` again, tell the user. They can wait longer or raise `ci_wait` in `ferrule.toml`.
    3. On the user's word only → `ferrule board log {slug} ci-waived -- <why>`, then `ferrule guide show cleanup`.
  - Any other result → move the implicated stage card → `inprogress` and resume or spawn the implementer to fix. Then `ferrule pr push {slug}` and `ferrule ci wait {slug}` again. No stop unless a fix needs a user decision.
  - A failure the user rules unrelated to the run (e.g. also red on `{main}`) → on the user's word only, `ferrule board log {slug} ci-waived -- <why>`, then `ferrule guide show cleanup`.
