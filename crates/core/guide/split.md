# split — Splitting a change off into its own issue

## Split

A split is a change needed only for something outside the goal. The user chooses it at a question or a `Needs user` item.

| Raised by | Narrowed | `fe-author` gets | Resume at the end |
|---|---|---|---|
| architect or planner with `status=split`, also in a re-plan | already, by that agent | the reason verbatim | that agent |
| reviewer, as a `Needs user` item | last, by the implementer | the verdict item and the `review.md` path | the implementer with `split <ID>: narrow it`, then gauntlet and the usual review |

1. As soon as the user chooses the split, log `ferrule board log {slug} split=noted -- <what is split off>`, in at most 12 words. A repeated note keeps the same words.
2. `ferrule board field {slug} issue` shows whether the tracking issue is filed:
   - It prints nothing → the split waits. Do step 6 now. Do steps 3 to 5 right after `ferrule gate approve {slug} gate2`, once per waiting split.
   - It prints the issue → go on with step 3.
3. Resume `fe-author` with what the table names. It writes `split-issue.md`. The file holds one split, so file it before the next one is written.
4. File it with `ferrule issue post {slug} --split`. It logs `posted=split`. The command does this:
   - On GitHub it sets the issue it came from as the new issue's `parent` (no `Split from` line).
   - For a slice run on GitHub it files it in the same milestone, noting it in the milestone's changelog.
   - Without milestones it appends `Split from #<issue>` as the body's last line (a slice run: see `ferrule guide show epic`).
   - It records the number on the run card's `split:`.
5. Post one notice line `Split · {slug} · <IDs> · #<m> filed`.
6. Resume the agent the table names.

A noted split that needs no issue from ferrule is settled with `ferrule board log {slug} split=settled -- <why>`, only on the user's word:

- The user drops the split.
- The user folds it in after it was noted.
- The user files it by hand, because `ferrule issue post` answers `reason=unsupported`. Then do step 6, unless done while it waited.
- It was noted twice in different words. Settle the extra note.
- The run is or becomes an epic while the split waits. An epic has no gate 2, so ask the user at once: drop it, take it into a slice, or file it by hand.

The new issue is its own later run.

**Fold in** is the user's explicit override of a split. The raising agent rewrites the `Goal:` line to the widened scope. A split raised by a reviewer is then a meaningful change, kept. Chosen at the question itself, it needs no note.
