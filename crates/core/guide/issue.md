# issue — Tracking issue: drafted, filed, commented

## Tracking issue

1. It is drafted inside gate 2 once the plan review is clean.
2. It is approved at gate 2's stop or its notice.
3. It is filed on approval.

### Draft

1. The orchestrator searches existing issues for the same goal (`ferrule issue search <keywords>`).
2. It passes the candidate numbers, plus the one the user named at gate 1, to `fe-author`.
3. `fe-author` writes `{run_dir}/issue.md` (title + goal). In one turn it answers:
   - `status=reuse issue=<n> file=…`
   - `status=new file=…`
4. On reuse, the orchestrator stores the issue's original body once, unless gate 1 already did: `ferrule issue request <n> > {run_dir}/request.md`.
   - `request.md` holds the text of its "Original request" block. Without that block: the body as filed, or nothing when ferrule wrote it.
   - Ferrule recognises its own body by numbered scenario items (`- **S1** — …`) or a `## Spec (rev` heading.

Reuse, never duplicate.

### Filing

`ferrule gate approve {slug} gate2` files the issue. To file it on its own:

```sh
ferrule issue post {slug}               # new; an open issue with the same title is adopted
ferrule issue post {slug} --reuse <n>   # reuse: title and body replaced
```

Filing does this:
- It labels the issue `area:<area>` for each area the brief's `Area:` line names. It creates a label the repository lacks.
- It assembles the body from the run's files (`ferrule issue body {slug}` prints it).
- It records `issue`.
- It prints `issue=<n> action=<created|adopted|edited|recorded>`. `recorded` means the card already named the issue and nothing was posted.

**After filing, the body is never rewritten.** It carries no status: the draft PR, linked to the issue, shows the progress.
- One exception, on a tracker without milestones only: an epic's body is edited once, at `ferrule guide show epic` step 5.3, to link its slice issues.
- On GitHub an epic is a milestone and no issue is rewritten.

### Changes

Every requirement or scenario change kept after filing, detail or meaningful (`ferrule guide show spec-changes`), gets `issue-comment.md` from `fe-author`. The orchestrator posts it with no further approval:

```sh
ferrule issue post {slug} --comment     # a slice run: also updates the milestone from milestone-change.md
```

- Each target posted is logged (`posted=comment issue=<n> sum=<hash>`).
- After a failure, rerun the same command. It posts only to the targets still missing that text (`action=recorded` when none is).
- A slice run in a milestone also prints `milestone=<n> action=edited|recorded`. Its milestone is written first. So a stale or missing `milestone-change.md` refuses before anything is posted.

Exit 3 (`body=refused reason=stage-ref stage-ref=…`): the visible text names a stage or an agent. Resume `fe-author` to reword `issue.md`, never edit the body by hand.

The PR link is never added by hand. The PR's `Closes #<n>` line makes GitHub cross-link issue and PR. For a Jira issue the line is `Closes KEY-1`.
