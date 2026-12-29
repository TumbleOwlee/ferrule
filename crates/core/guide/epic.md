# epic — Epic runs and slice runs

## Epic

A feature is too big for one run when the author answered `size=epic`, or the architect's size guard tripped. The epic run settles the shared core and cuts the feature into slices. It writes no code and has no plan, worktree or PR. Each slice is later a normal run on its own issue.

1. **Brief**:
   - Gate 1 runs as usual. Its stop approves `epic`.
   - The architect's size guard turned a behavior run into one → `ferrule board set {slug} kind=epic`, then step 3. The epic stop approves the brief too when `gate1` is not yet a date.
2. **Skeleton and slices**:
   - Spawn `fe-architect` with the brief and `mode=epic`.
   - It writes `slices.md`. It also writes `architecture.md` and its summary for the **skeleton** only: the core abstractions every slice builds on, with their `## Interfaces`.
   - Questions are relayed as usual. It answers `status=ready … slices={run_dir}/slices.md`.
   - On `ready`, run `ferrule gate ready {slug} epic` (flags after a pass-back), then the design checks below, before step 3.
   - On their `next=stop`, do step 3, then step 4's render.
3. **Epic issue draft**: `fe-author` drafts `issue.md` (`ferrule guide show issue`: existing issues searched, `reuse` or `new`).
4. **Epic stop**:
   - Run `ferrule prompt render {slug} epic [--issue <n>]` (`<n>`: the author answered `reuse`). Its `Confirm:` names every brief ID no slice or two slices claim.
   - Approved → `ferrule gate approve {slug} epic`. It records `arch`, and `gate1` while pending.
   - Change requested → `ferrule gate change {slug} epic -- <the user's answer>`, then relay its `do:` line verbatim to the same agent.
5. **On approval, in order**, with no further stop. On GitHub a GitHub epic is a milestone and slices are the issues in it.
   A `split=noted` line on the run card without its issue → settle it first, as `ferrule guide show split` says for an epic.
   1. File the milestone: `ferrule issue post {slug} [--reuse <n>]` prints `milestone=<m>` and records `milestone`.
      - The milestone description holds the brief and skeleton and ends in `## Changelog`.
      - No epic issue is filed.
      - With `--reuse <n>` the open issue is closed with a comment linking the milestone. Its title and body stay.
   2. Per slice, in `slices.md` order: `ferrule issue post {slug} --slice <n>`.
      - The issue is filed in the milestone with its `area:` labels and no marker line.
      - An open issue in the milestone already titled exactly as the slice's is adopted, never filed twice.
      - The number is recorded at the slice's position in the parent card's `slices:` (`[71, -, 73]`, `-` not filed yet).
      - A later slice's `Depends on` makes it `blocked by` the issues it names.
   3. Without milestones (a tracker that has none): run `ferrule issue post {slug}` once more.
      - It rewrites the epic issue, so its `## Slices` list links every child.
      - This is the one exception to the never-rewritten rule of `ferrule guide show issue`.
      - On GitHub this step does not apply.
   4. `ferrule run cleanup {slug}`: no worktree, no CI. It records the metrics. Cards and artifacts are archived.
   5. Print one notice line:
      - With milestones: `Epic · {slug} · milestone #<m> · slices #a, #b, … filed · start with /fe-feature on #a`
      - Without milestones: `Epic · {slug} · #<e> · slices #a, #b, … filed · start with /fe-feature on #a`
      - A Jira issue stands as its bare key: `Epic · {slug} · KEY-1 · slices KEY-2, KEY-3, … filed · start with /fe-feature on KEY-2`

<!-- include: design-checks -->

The human closes the milestone once its last slice merges. The epic stays open until then.

### Slice run

`/fe-feature` on a child issue ("take issue #n", on Jira "take issue KEY-1") is a normal run, except for the points below.

- **Gate 1 board:** `ferrule run init {slug} --issue <n>` already recorded `kind: slice`, `milestone` and `slice` on the card.
  - It wrote the milestone's description to `epic.md`. There is no `slice-line.md`.
  - Name `epic.md`'s path in every spawn brief of the run except the implementer's.
  - Without milestones the card holds `epic: <number or key>` instead. `slice-line.md` holds the `**Part of epic**` line and `epic.md` the epic as it stands.
- **Blocked slice:** `init=refused reason=blocked` → see `ferrule guide show gate1`.
- **Kept skeleton change:** write `milestone-change.md` and run `ferrule issue post {slug} --comment`.
  - The milestone's description is updated in place with a changelog entry.
  - Without milestones it posts `issue-comment.md` on the epic.
- **Split:** `ferrule issue post {slug} --split` files the split-off issue in the same milestone, with `parent` set to the issue it came from.
  - Without milestones it prepends `**Part of epic** #<e> · split from #<slice>`. A Jira epic stands as its bare key: `**Part of epic** KEY-1 · …`.
  - Without milestones it also names the new issue in a one-line comment on the epic.
- Slices whose `Depends on` don't chain may run at the same time. Gate 4's ID collision check covers them.
