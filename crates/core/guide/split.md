# split — Splitting a change off into its own issue

## Split

A split is a change needed only for something outside the goal. The user chooses it at a question or a `Needs user` item.

Who narrows the entry depends on `s0`:
- Before `s0` → the raising agent (architect, planner) has already narrowed the entry when it answers `status=split reason=…`.
- After `s0` → the reviewer only raised it. The implementer narrows it last (step 4).

1. Resume `fe-author` with the reason verbatim (after `s0`: the verdict item and the `review.md` path). It writes `split-issue.md`.
2. File it with `ferrule issue post {slug} --split`, at once if the tracking issue is filed, else right after `ferrule gate approve {slug} gate2`. The command does this:
   - On GitHub it sets the issue it came from as the new issue's `parent` (no `Split from` line).
   - For a slice run on GitHub it files it in the same milestone, noting it in the milestone's changelog.
   - Without milestones it appends `Split from #<issue>` as the body's last line (a slice run: see `ferrule guide show epic`).
   - It records the number on the parent card's `split:`.
3. Post one notice line `Split · {slug} · <IDs> · #<m> filed`.
4. Resume:
   - before `s0`: the architect or planner that raised it
   - after `s0`: the implementer with `split <ID>: narrow it`, then gauntlet and the usual review

The new issue is its own later run.

**Fold in** is the user's explicit override of a split. The raising agent rewrites the `Goal:` line to the widened scope (after `s0`: it is a meaningful change, kept).
