# Architecture

![soroban-gauge architecture: gauge.toml and the wasm flow through core, spec and runner into a JSON report, rendered by report and compared by diff](assets/architecture.svg)

<details><summary>Text version</summary>

```
gauge.toml ──▶ core ──▶ spec ──▶ runner ──▶ Report (JSON) ──▶ report ──▶ table / markdown
  + wasm      config    args     in-process      │
                        from     host, metered   └──────────▶ diff ──▶ verdict + exit code
                        the wasm
```

</details>

## The flow of one `soroban-gauge run`

1. **core** parses `gauge.toml` into a `GaugeConfig` and validates it: at
   least one scenario, unique names, known budget metrics, no unknown keys.
2. **spec** reads the contract interface from the wasm's `contractspecv0`
   custom section. Nothing is executed to do this.
3. **runner**, for each scenario:
   1. creates a fresh `Env` (soroban-sdk's test host) with auth mocked and
      the mainnet per-transaction limits enforced;
   2. converts the constructor arguments with **spec**, resolving address
      literals (`@alice`, `@self`, strkeys) through its `Accounts` table,
      and registers the wasm;
   3. runs each `setup` step;
   4. runs the scenario's call, then reads `env.cost_estimate().resources()`
      and `.fee()`. The host resets metering before every top-level call, so
      these describe only the measured call;
   5. checks the scenario's `limits`.
4. The result is a `Report`: one `ScenarioResult` per scenario plus the wasm's
   sha256 and size and the soroban-sdk version.
5. **report** renders it. `-o file.json` also writes it as JSON.

## The flow of `soroban-gauge diff`

**diff** loads two JSON reports, matches scenarios by name and compares every
metric in `fee_total` + `Resources::METRICS`. A metric is over budget when it
grows by more than `budget.allowed_pct(metric)` percent, or grows from zero.
A scenario that passed in the baseline and fails in the new report is also a
regression. The binary exits 1 on any regression.

## Why the dependency graph is this shape

- **core depends on nothing in the workspace.** The two contracts (config and
  report) live there, so every other crate can be built and tested alone.
- **spec does not depend on soroban-sdk.** It only needs `stellar-xdr` types
  (the same version the SDK uses, so values pass straight through). This keeps
  argument conversion testable without a host and keeps the heavy SDK in one
  crate.
- **report and diff never run a contract.** They take finished reports, so
  their tests are plain data and run in milliseconds.
- **runner is the only crate that touches the host.** Changing how a
  measurement is taken happens in one place.

## Why measure in-process instead of simulating against RPC

See [ADR 001](adr/001-in-process-metering.md). In short: CI must be
deterministic and offline, and must not need a funded account or a deployed
contract. RPC simulation gives the exact fee for one network at one moment,
which is a different job (and `stellar contract invoke --sim-only` already
does it).
