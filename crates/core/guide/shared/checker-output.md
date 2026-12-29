## Output

You are read-only, and a hook enforces it. The one file you write is `{run_dir}/check-<scope>.md`, where `<scope>` is `comprehension` or `zoom-out`. Rewrite that file whole (`cat > … <<'EOF'`, never append). Nothing else changes.

```text
# <slug> — <scope> check
Checked: spec-diff.md rev <n>, architecture.md rev <m>
## Paraphrase            ← comprehension; zoom-out writes `## Reasoning`
Findings:
- <one finding per line>
```

- `Checked:` copies each document's `(rev N)` as you read it.
- The brief names no `spec-diff.md` → write `rev -` for it.
- No findings → write the `Findings:` line with nothing under it.

Your brief names `{run_dir}/check-loop.md`. Never report a finding listed under `Needs user:` there, in whatever words.

Your final message is one line: `status=done file={run_dir}/check-<scope>.md count=<findings>`.
