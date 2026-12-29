# feedback — PR review threads back into the run

## PR feedback

The user reviews on the draft PR, as inline comments on the diff. Once `pr` is on the parent card, run this **before every approval stop** (per-stage, gate 4) and whenever the user says to check the PR:

```sh
ferrule pr feedback route {slug}
```

It does this:
1. It fetches the unresolved threads into `{run_dir}/pr-feedback.md`.
2. It prints `pr=<n> threads=<count> stages=<s1,s3|none>`.
3. With threads, it logs `feedback=<count>` on the parent card.
4. With threads, it moves the implicated stage cards → `inprogress`. A thread's `path:` names the file. The stage whose `files` list carries it owns it. Unknown → the last stage.

### Threads

- `threads=0` → proceed to the approval stop.
- `threads>0` → this is a review pass, handled like `review.md` findings with `count>0`:
  1. Resume the implementer with the `pr-feedback.md` path.
  2. It fixes, fills each thread's `reply:` block, and answers `status=inreview`.
  3. Then follow the usual review path on the touched stages.
  4. After `ferrule pr push {slug}`, run the command below.

```sh
ferrule pr feedback reply {pr} {run_dir}/pr-feedback.md s<n> <sha>
```

It posts every filled reply block. `<stage> <sha>` are the stage and the pushed head.
- It resolves `fixed` threads and leaves `declined` ones open for the user.
- It writes `posted: replied` or `posted: resolved` under each reply as it goes.
- After a failure (exit 1), rerun the same command. It is safe: nothing already posted is posted again.

### Comments

- A comment asks for behavior the spec doesn't cover → it is a spec change the implementer makes (`ferrule guide show spec-changes`). The review classifies it.
- `status=blocked` (a comment is a question, or ambiguous) → relay `reason=` to the user as a question. Never answer on the PR for them.
- A thread the user resolves themselves, or one whose `reply:` they answer on the PR, drops out of the next fetch.

Gate 4 does not run while `threads>0`.
