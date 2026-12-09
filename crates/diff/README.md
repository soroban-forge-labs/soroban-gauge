# soroban-gauge-diff (Module 5: Diff & budgets)

Compares a baseline report with a new one and decides whether each change
fits the budget. Pure data: it never runs a contract.

## Public surface

- `compare(base, head, budget) -> Diff`
- `Diff { changes, added, removed, now_failing, now_passing, not_compared, warnings }`
- `.regressions()`, `.failures(fail_on_removed)` (what decides the exit code)
- `.counts() -> Counts { regressions, improvements, within_budget, added, removed }`,
  written as `summary` in JSON output
- `render(diff, Format)`, `render_with(diff, Format, RenderOptions { only_regressions })`
- `summary(diff)`, the one-line verdict
- `compared_metrics()`

Rules: scenarios match by name; a metric is over budget when it grows by more
than `budget.allowed_pct(metric)` percent (growth of exactly the budget
passes), or grows from zero; decreases are reported as improvements;
different `sdk_version`s produce a warning.

## Test

```sh
cargo test -p soroban-gauge-diff
```
