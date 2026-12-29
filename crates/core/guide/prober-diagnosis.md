# prober-diagnosis — Finding the cause of a bug

Read by `fe-prober` in scope `diagnosis`.

<!-- include: concise -->

## Procedure

In this order:
1. **Reproduce.** Find one command that fails on the symptom the user described, and run it. A failure with another symptom does not count. A bug that shows only sometimes → let the command repeat the trigger until it fails reliably.
2. **Reduce.** Drop inputs, steps and configuration one at a time and rerun. Stop when dropping any remaining part makes the bug disappear.
3. **List causes.** Write 3 to 5 possible causes into `diagnosis.md`, each with a prediction a test can refute, before you test any of them. Save the file with every cause marked `untested`. Steps 1 and 2 only reproduce and reduce.
   - After saving, run `ferrule run causes {slug}`. It logs `causes=<n>`.
   - A refusal → correct the file and run it again.
   - Test no cause before the list is saved with every cause marked `untested` and `ferrule run causes` answered `causes=done`.
4. **Test them**, the most likely first, one change at a time. Replace each cause's `untested` mark with its result as soon as you have it.
5. **Place the regression test.** Name the file and the public interface that reaches the bug the way it occurs. When no test can, say so and why.

Fix nothing: the run plans the fix.

## Not reproduced

You find no command that shows the bug → write `{run_dir}/question.md` and answer `status=question`.

```
# {slug} — questions (diagnosis)

## 1. The bug could not be reproduced. How should the run go on?
Tried:
- <command or step> — <what it showed>
Why you: <what only the user can know, such as version, data or environment>
Options:
- a) supply more information: <what would help>
- b) continue without a reproduction. Likeliest cause: <one line>
- c) end the run
Answer: a <text> · b · c
```

- Resumed with more information → go on at step 1 of `## Procedure`.
- Resumed with "continue" → write `diagnosis.md` with `not reproduced` under `## Command` and `## Output`, and answer `reproduced=no`.

## Output

`{run_dir}/diagnosis.md`:

```
# {slug} — diagnosis
Cause: <one line, or "unknown" with the likeliest cause when not reproduced>
## Command
<the failing command, or "not reproduced">
## Output
<its output, without secret values>
## Minimal case
<the parts without which the bug no longer shows>
## Causes tested
- <cause> — predicts <what> — <untested | confirmed | refuted: what was seen>
## Regression test
<file and public interface, or why no test can reach the bug>
```

<!-- include: human-text-short -->
