# Exit codes

Scripts and CI can tell what went wrong from the exit code alone.

| Code | Meaning | Examples |
|---|---|---|
| 0 | Success | All scenarios measured, no limit exceeded; diff within budget |
| 1 | A budget or limit was exceeded | `diff` found a regression, or a removed scenario with `--fail-on-removed`; `run` hit a `[scenario.limits]` ceiling |
| 2 | Bad input | Unreadable or invalid gauge.toml, missing wasm, invalid report JSON, `init` refusing to overwrite |
| 3 | A scenario's contract call failed | The function returned a contract error, panicked, or exceeded network limits |

The mapping lives in `GaugeError::exit_code` (`crates/core/src/error.rs`). A
new error variant must be given a code there and a row here.
