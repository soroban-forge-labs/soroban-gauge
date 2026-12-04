# soroban-gauge, simulation, and cost_estimate in tests

Three ways to learn what a Soroban call costs. They answer different
questions, and most projects end up using more than one.

| | soroban-gauge | `stellar contract invoke --sim-only` (RPC `simulateTransaction`) | `env.cost_estimate()` in your own tests |
|---|---|---|---|
| Question it answers | Did this change make my functions more expensive? | What will this transaction cost on this network right now? | What did this call cost inside this test? |
| Needs a network | No | Yes (RPC endpoint) | No |
| Needs a deployed contract and funded account | No | Yes | No |
| Deterministic | Yes (same wasm + same soroban-sdk) | No: depends on live state and network settings | Yes |
| Auth | Mocked | Real (auth entries are simulated) | Whatever the test sets up |
| Fee | Snapshot of mainnet rates built into soroban-sdk | Current network rates | Same snapshot as soroban-gauge |
| Compares against a baseline | Yes (`diff`, budgets, CI) | No | Only if you write the assertions |
| Setup | `gauge.toml` | A command line per call | Rust test code |

## When to use which

- **soroban-gauge**: on every pull request, to see the cost change of every
  function you care about and fail the build when it goes over budget.
- **Simulation**: before sending a real transaction, or to check what a call
  costs against real on-chain state (an archived entry, a big pool).
- **`env.cost_estimate()` in tests**: when one specific test should assert a
  hard ceiling (`assert!(instructions < 5_000_000)`) next to the behaviour it
  checks.

soroban-gauge uses the same `cost_estimate()` API under the hood (see
[ADR 001](adr/001-in-process-metering.md)). What it adds is the scenario file,
argument conversion from the contract spec, the report format and the diff.
