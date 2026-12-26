# Report format (JSON)

`soroban-gauge run -o report.json` (or `--format json`) writes the report.
`diff` reads it back. Treat it as a public format: people commit baselines.

```json
{
  "format_version": 1,
  "gauge_version": "0.1.0",
  "sdk_version": "30.1.0",
  "wasm": {
    "sha256": "b725438b49f66c287f8f9674fc12241dd3cb85d66dffb5ab41110c08fc9d686d",
    "size_bytes": 2411
  },
  "scenarios": [
    {
      "name": "increment: existing entry",
      "fn": "increment",
      "status": "ok",
      "resources": {
        "instructions": 355024,
        "mem_bytes": 1209891,
        "disk_read_entries": 0,
        "memory_read_entries": 5,
        "write_entries": 2,
        "disk_read_bytes": 0,
        "write_bytes": 204,
        "contract_events_size_bytes": 148,
        "persistent_rent_ledger_bytes": 0,
        "persistent_entry_rent_bumps": 0,
        "temporary_rent_ledger_bytes": 454463928,
        "temporary_entry_rent_bumps": 1
      },
      "fee": {
        "total": 2203482,
        "instructions": 249,
        "disk_read_entries": 3126,
        "write_entries": 5000,
        "disk_read_bytes": 0,
        "write_bytes": 175,
        "contract_events": 723,
        "persistent_entry_rent": 0,
        "temporary_entry_rent": 2194209
      }
    },
    {
      "name": "zero",
      "fn": "increment",
      "status": "failed",
      "error": "`increment` returned an error: Error(Contract, #1)"
    }
  ]
}
```

- `status` is `ok` or `failed`. Failed scenarios have `error` and no
  `resources`/`fee`; `diff` lists them as "not compared".
- `error` is the first line of the failure. Multi-line errors (host panics
  with diagnostic events) put the rest in `error_details`, which only the
  JSON report carries.
- `elapsed_ms` is how long the scenario took, setup included. It changes
  from run to run, so `diff` ignores it; use it to find slow scenarios.
- `events` lists the contract events the measured call emitted (not those
  from setup steps), each as its topics in short form, e.g.
  `{"topics": ["incremented", "address"]}`. Use it to see why
  `contract_events_size_bytes` changed.
- `contract` appears on each scenario when gauge.toml has several
  `[[contract]]` entries; it is the contract's `name`. The top-level `wasm`
  then describes the first contract.
- `limit_violations` appears when a `[scenario.limits]` ceiling was exceeded.
- `format_version` changes only on breaking changes. `diff` refuses reports
  whose version it does not know.

## Compatibility rules

- Adding a field: allowed in any release.
- Renaming or removing a field, or changing a unit: bump `format_version`,
  note it in CHANGELOG.md, and title the PR `breaking(report): ...`.
