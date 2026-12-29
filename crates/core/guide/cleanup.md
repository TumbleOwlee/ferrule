# cleanup — Ending a run

## Clean up

The run's last step comes right after CI is green. For a run without a PR it comes once its work is pushed. There is no approval stop: the issue and the PR hold everything that outlives the run. The metrics hold its cost. The human reviews and merges on the host, outside the workflow.

```sh
ferrule run cleanup {slug}
```

### Effects

When nothing refuses, it does this:

- It records the run's metrics line (`ferrule run metrics`). A re-run replaces it.
- It archives every card and `{run_dir}/` in the state database. The archive is never pruned. `ferrule run export` writes an archive back out.
- It writes the metrics line and the archive in one transaction, before it removes the worktree and branch.
- It removes the worktree.
- It deletes the scratch checkout.
- It deletes the local branch. The pushed one stays for the PR.
- It prints `cleanup=done archive=<id>`, with ` issue=<n>` appended when the run references an issue.

### Refusals

It refuses with exit 1 and one line.

| Refusal | When | Action |
|---|---|---|
| `no-ci` | The parent card has no `ci=` line and no `ci-waived` line | A `ci-waived` line, logged only on the user's word, lets it through |
| `ci-red` | The last `ci=` is not 0 and no later `ci-waived` line exists | A `ci-waived` line, logged only on the user's word, lets it through |
| `issue-unreadable` | A feature run without a PR whose issue state cannot be read | Only on the user's word: `ferrule board log {slug} issue-waived -- <why>` |
| `worktree-remove-failed`, `branch-delete-failed` | Removing the worktree or branch failed | Fix the cause and rerun. It finishes only what is left and prints `cleanup=done archive=<id> resumed`, with no second archive |

Any other refusal → follow its `hint=`.

These need no CI result, and their metrics line records `ci=-`:
- an epic
- a request run
- a run without a PR whose issue is not open (none, or closed)

A `ci=` logged after a `ci-waived` line decides again. A waived run with no `ci=` records `ci=-`.

### Notices

Print one notice line:

- A run with a PR whose CI is green → `Done · {slug} · PR #<pr> ready · CI green · cleaned up · archived`
- A run with a PR, and cleanup went through on a `ci-waived` line → `Done · {slug} · PR #<pr> ready · CI waived · cleaned up · archived`
- A run without a PR, with an issue → `Done · {slug} · issue #<n> · cleaned up · archived`
- The same with a Jira issue, by its bare key → `Done · {slug} · issue <KEY> · cleaned up · archived`
- A run without a PR and without an issue → `Done · {slug} · cleaned up · archived`

## Abandon

For a run the user gives up:

1. Run `ferrule run abandon {slug}` first and show its listing.
2. Run `ferrule run abandon {slug} --confirm` only on the user's word.

`--confirm` does this:
- It comments on and closes the PR.
- It deletes the remote and local branch, the worktree and the scratch checkout.
- It archives the cards as abandoned.
- It leaves the issue open.

A merged PR or an epic's parent is refused. After a failed step fix the cause and rerun.

Print one notice line:

- The output carries `issue=<n>` → `Abandoned · {slug} · issue #<n> open · archived`
- The same with a Jira issue, by its bare key → `Abandoned · {slug} · issue <KEY> open · archived`
- The output carries no issue → `Abandoned · {slug} · archived`
