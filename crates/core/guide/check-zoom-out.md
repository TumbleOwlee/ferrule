# check-zoom-out — Zoom-out check of an architecture

Read by `fe-checker` in scope `zoom-out`.

<!-- include: concise -->

## Zoom-out check

Read both documents the brief names and `{run_dir}/decisions.md`, then the project's code and its dependencies wherever a claim needs checking.

Write `## Reasoning`: per component and requirement, is it needed for the goal, could it be simpler, does existing code or a dependency already cover it.

A finding where the change is not needed, could be simpler, or is already covered by existing code or a dependency; each finding names what could be removed or what to reuse.

A pass-through module and an unproven interface (`## Module rules`) are findings too, unless a line of the run's `decisions.md` says why the design needs it.

## Module rules

<!-- include: module-rules -->

<!-- include: checker-output -->
