# Tutorial: measure a token contract

This walkthrough starts with a fresh token contract and ends with a
reproducible cost baseline and a CI failure for an intentional regression.
You need Rust, [soroban-forge](https://github.com/soroban-forge-labs/soroban-forge),
the Stellar CLI, and soroban-gauge installed.

## Scaffold and build

Create the token template and accept its default name, symbol, and decimals
when prompted:

```sh
soroban-forge new my-token --template token
cd my-token
stellar contract build
```

The generated release wasm is
`target/wasm32v1-none/release/my_token.wasm`. The token constructor takes
`admin`, `decimals`, `name`, and `symbol`; its `mint` function is admin-gated.

## Generate and edit gauge.toml

Generate one scenario per function, then inspect the contract interface:

```sh
soroban-gauge list target/wasm32v1-none/release/my_token.wasm
soroban-gauge init target/wasm32v1-none/release/my_token.wasm
```

`init` creates placeholders, not realistic test data. This template's
`transfer` function accepts `MuxedAddress`, which is not yet a supported
argument type. Remove the generated `transfer` scenario (or any other
unsupported scenario) before checking the config. `transfer_from` accepts
regular `Address` arguments and can be measured.

Replace the constructor and scenarios in `gauge.toml` with:

```toml
[contract]
wasm = "target/wasm32v1-none/release/my_token.wasm"
constructor = { admin = "@admin", decimals = 7, name = "My Token", symbol = "MYT" }

[budget]
max_increase_pct = 0.0

[[scenario]]
name = "mint to alice"
fn = "mint"
args = { to = "@alice", amount = "1000" }

[[scenario]]
name = "balance after mint"
fn = "balance"
args = { id = "@alice" }
setup = [{ fn = "mint", args = { to = "@alice", amount = "1000" } }]

[[scenario]]
name = "transfer_from with allowance"
fn = "transfer_from"
args = { spender = "@spender", from = "@alice", to = "@bob", amount = "100" }
setup = [
  { fn = "mint", args = { to = "@alice", amount = "1000" } },
  { fn = "approve", args = { from = "@alice", spender = "@spender", amount = "100", expiration_ledger = 100 } },
]
```

Every scenario gets a new host, so the `mint` in the balance and
`transfer_from` setup is required even though the first scenario also mints.
The host mocks authorization, so the admin and spender calls do not require
real signatures. `max_increase_pct = 0.0` makes even a small increase visible
in this tutorial; choose a measured tolerance for a real project.

Validate the file before running contracts:

```sh
soroban-gauge check -c gauge.toml
```

## Save a baseline

Run the scenarios and write a JSON report. Commit `gauge.toml` and
`baseline.json` so future changes can be compared with the same scenarios:

```sh
soroban-gauge run -c gauge.toml -o baseline.json -f markdown
```

## Make the budget fail on purpose

In the token contract's `balance` function, temporarily add an unnecessary
storage lookup before `read_balance`:

```rust
let _ = env
    .storage()
    .instance()
    .get::<_, u32>(&soroban_sdk::symbol_short!("probe"));
```

Rebuild and compare the new report with the baseline:

```sh
stellar contract build
soroban-gauge run -c gauge.toml -o head.json -f markdown
soroban-gauge diff baseline.json head.json -c gauge.toml -f markdown
```

The extra host call increases the measured instructions, so `diff` reports
the over-budget metric and exits with code 1. Remove the temporary lookup to
restore the original cost. See [CI examples](ci.md) to run this comparison on
every pull request, or [the soroban-forge guide](with-soroban-forge.md) to add
the job next to forge-generated CI.
