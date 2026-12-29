# diagnosis — Diagnosing a bug before the brief

## Diagnosis

A run whose goal or named issue describes a bug gets a diagnosis before `fe-author` is spawned. The user said to skip it → `ferrule board set {slug} diagnosis=skipped`, and go on with `ferrule guide show gate1`. A `/fe-request` run never diagnoses.

1. `ferrule run scratch {slug}` prints `scratch=done path=<path>`.
2. Spawn `fe-prober` with: scope `diagnosis`, the user's goal verbatim, the text of the named issue, `{run_dir}` and the scratch path.
3. Record the outcome:
   - `status=ready reproduced=yes` → `ferrule board set {slug} diagnosis=reproduced`.
   - `reproduced=no` → `ferrule board set {slug} diagnosis=not-reproduced`.
   - `card-set=refused reason=step` → `ferrule guide show principles`.
4. `ferrule run scratch {slug} --remove`
5. Spawn `fe-author` as `ferrule guide show gate1` says.

`status=question` → the bug could not be reproduced: `ferrule guide show question`, with `--where diagnosis`. The answer decides:
- more information → resume the same agent with it
- continue without a reproduction → resume the same agent with that answer. It writes `diagnosis.md` and answers `reproduced=no`
- end the run → `ferrule guide show cleanup`, `## Abandon`

The diagnosis has no stop of its own. The next question or approval stop shows its cause.
