# soroban-gauge

[![CI](https://github.com/soroban-forge-labs/soroban-gauge/actions/workflows/ci.yml/badge.svg)](https://github.com/soroban-forge-labs/soroban-gauge/actions/workflows/ci.yml)
[![License: Apache 2.0](https://img.shields.io/badge/License-Apache_2.0-green.svg)](./LICENSE)

**Know what every Soroban contract function costs, and catch it in review when that changes.**

soroban-gauge runs the calls you list in a `gauge.toml` against your contract's
wasm, in an in-process Soroban host, and reports what each one used: CPU
instructions, memory, ledger reads and writes, event bytes, rent and the
estimated fee. Save the report on `main`, run it again on a pull request, and
`soroban-gauge diff` fails the build when a function got more expensive than
your budget allows.

```console
$ soroban-gauge run -c examples/counter/gauge.toml
scenario                                 instructions  mem bytes  entries read  writes  write bytes  events bytes  fee (stroops)
increment: first call creates the entry       348,943  1,210,086             5       2          204           148      2,866,020
increment: existing entry                     355,024  1,209,891             5       2          204           148      2,203,482
increment_many: 10 users                    1,207,598  1,329,950            32      20        2,040         1,480     28,658,563
get                                           300,926  1,204,658             3       0            0             0            211
admin                                         295,145  1,203,811             2       0            0             0            207

$ soroban-gauge diff main.json pr.json -c examples/counter/gauge.toml   # PR re-reads one storage key per call
scenario                                       metric        base        head   change  budget         result
increment: first call creates the entry     fee_total   2,866,020   2,866,027  +<0.01%    2.0%  within budget
increment: first call creates the entry  instructions     348,943     359,852   +3.13%    2.0%    over budget
increment: first call creates the entry     mem_bytes   1,210,086   1,210,593   +0.04%    2.0%  within budget
increment: existing entry                   fee_total   2,203,482   2,203,490  +<0.01%    2.0%  within budget
increment: existing entry                instructions     355,024     365,933   +3.07%    2.0%    over budget
increment: existing entry                   mem_bytes   1,209,891   1,210,398   +0.04%    2.0%  within budget
increment_many: 10 users                    fee_total  28,658,563  28,658,626  +<0.01%    2.0%  within budget
increment_many: 10 users                 instructions   1,207,598   1,297,860   +7.47%    2.0%    over budget
increment_many: 10 users                    mem_bytes   1,329,950   1,331,825   +0.14%    2.0%  within budget
get                                      instructions     300,926     300,985   +0.02%    2.0%  within budget
get                                         mem_bytes   1,204,658   1,204,773   +0.01%    2.0%  within budget
admin                                    instructions     295,145     295,596   +0.15%    2.0%  within budget
admin                                       mem_bytes   1,203,811   1,203,926   +0.01%    2.0%  within budget

3 metric(s) over budget.
```

Part of [soroban-forge-labs](https://github.com/soroban-forge-labs):
**soroban-forge** helps you start a contract, **soroban-lens** helps you watch
it once deployed, and **soroban-gauge** keeps it cheap while you change it.
The three are independent and share no code.

## Why

Soroban charges for every resource a call uses, and a transaction that goes
over the network's per-transaction limits fails outright. Cost regressions are
easy to introduce and hard to spot in a diff: an extra storage read in a
helper, a `Vec` that is cloned instead of borrowed, an event that grew a
field. `stellar contract invoke --sim-only` can tell you the cost of one call
against one network, but there is nothing that tracks every function over
time and says "this PR made `transfer` 12% more expensive".

## Install

Prebuilt binaries for Linux, macOS and Windows are attached to each
[release](https://github.com/soroban-forge-labs/soroban-gauge/releases):

```sh
cargo binstall soroban-gauge --git https://github.com/soroban-forge-labs/soroban-gauge
```

Or from source (Rust 1.91+):

```sh
cargo install --git https://github.com/soroban-forge-labs/soroban-gauge --locked
```

Shell completions, manual downloads and checksums: [docs/install.md](docs/install.md).

## Quickstart

```sh
# 1. build your contract as usual
stellar contract build

# 2. generate a starting config: one scenario per exported function
soroban-gauge init target/wasm32v1-none/release/my_contract.wasm

# 3. replace the placeholder arguments in gauge.toml, then measure
soroban-gauge run

# 4. keep a baseline, and compare against it after a change
soroban-gauge run -o base.json
# ...edit the contract, rebuild...
soroban-gauge run -o head.json
soroban-gauge diff base.json head.json -c gauge.toml
```

`soroban-gauge list <wasm>` prints every function with its parameter types,
which is what you need to write arguments. `soroban-gauge check` then checks
every argument in gauge.toml against those types without running anything,
and lists all the problems at once.

## gauge.toml in one screen

```toml
[contract]
wasm = "target/wasm32v1-none/release/counter.wasm"
constructor = { admin = "@admin" }       # args by parameter name

[budget]
max_increase_pct = 2.0                   # default for every metric
[budget.metrics]
write_bytes = 0.0                        # any growth here fails diff

[[scenario]]
name = "increment: existing entry"       # unique; diff matches on it
fn = "increment"
args = { user = "@alice", by = 1 }       # "@alice" = a generated account
setup = [                                # run first, not measured
  { fn = "increment", args = { user = "@alice", by = 1 } },
]
[scenario.limits]                        # absolute ceilings, checked by run
instructions = 2_000_000
```

Full reference: [docs/gauge-toml.md](docs/gauge-toml.md). Every command and
flag: [docs/cli-reference.md](docs/cli-reference.md). Step-by-step token
walkthrough: [docs/tutorial.md](docs/tutorial.md). What each metric means:
[docs/metrics.md](docs/metrics.md). Troubleshooting:
[docs/troubleshooting.md](docs/troubleshooting.md).

## Against real ledger state

Point a contract at a snapshot from `stellar snapshot create` and every
scenario starts from that real state instead of an empty ledger. Add `id` to
call a contract that is already deployed, with its real storage, and
`upgrade = true` to measure your new build on that storage before you ship it.

```toml
[contract]
wasm = "pool.wasm"                       # stellar contract fetch --id C... -o pool.wasm
snapshot = "snapshot.json"               # stellar snapshot create --address C... --network testnet
id = "CCEBVDYM32YNYCVNRXQKDFFPISJJCV557CDZEIRBEE4NCV4KHPQ44HGF"
```

Walkthrough with a Blend lending pool on testnet: [docs/snapshots.md](docs/snapshots.md).

## On real ledger state

By default each scenario starts from an empty ledger. Point gauge at a
`stellar snapshot create` file and it measures your contract on the storage
it has on the network, calls the contracts it really talks to, or measures
a new build against a deployed contract's storage before you upgrade it:

```toml
[contract]
wasm = "../../fixtures/blend-pool-v2.wasm"
snapshot = "snapshot.json"                                   # real testnet state
id = "CCEBVDYM32YNYCVNRXQKDFFPISJJCV557CDZEIRBEE4NCV4KHPQ44HGF"  # the deployed pool
# upgrade = true                                             # measure this build on its storage
```

[`examples/blend-testnet/`](examples/blend-testnet/) does this for the Blend
V2 lending pool on testnet. More in [docs/snapshots.md](docs/snapshots.md).

## In CI

This repository is a GitHub Action. On every pull request it measures your
contract on the PR and on its base, puts both tables and the diff in the job
summary (and, if you like, in one PR comment it keeps up to date), and fails
when a function goes over budget:

```yaml
- uses: actions/checkout@v4
  with:
    fetch-depth: 0
- uses: soroban-forge-labs/soroban-gauge@v0.1.0
  with:
    build: stellar contract build
    comment: true          # needs pull-requests: write
```

All inputs and outputs: [docs/github-action.md](docs/github-action.md).
GitLab CI, CircleCI and committed baselines: [docs/ci.md](docs/ci.md). For
projects scaffolded with soroban-forge, see
[docs/with-soroban-forge.md](docs/with-soroban-forge.md). This repo dogfoods
the action in [`.github/workflows/gauge.yml`](.github/workflows/gauge.yml).

## How accurate is it?

Instruction and memory counts come from the same host cost model the network
uses, and they are deterministic: the same wasm and the same soroban-sdk
version give the same numbers on every machine, which is what makes them
usable as a CI baseline. They are **not** a quote for submitting a
transaction. Auth is mocked, so signature verification is not counted, and
the fee uses the mainnet fee snapshot built into soroban-sdk. Read
[docs/accuracy.md](docs/accuracy.md) before using the fee column for anything
other than comparison.

How it differs from simulating against the network or calling
`env.cost_estimate()` in your own tests: [docs/comparison.md](docs/comparison.md).
Common questions: [docs/faq.md](docs/faq.md).

## Architecture

```
gauge.toml ──▶ core ──▶ spec ──▶ runner ──▶ Report (JSON) ──▶ report ──▶ table / markdown
  + wasm      config    args     in-process      │
                        from     host, metered   └──────────▶ diff ──▶ verdict + exit code
                        the wasm
```

| Module | Crate | What it owns |
|---|---|---|
| 1 — Core & CLI | `crates/core`, `src/main.rs` | gauge.toml, the report format, errors, exit codes |
| 2 — Spec & arguments | `crates/spec` | reading the contract interface, TOML → `ScVal`, `init` |
| 3 — Runner | `crates/runner` | the in-process host, accounts, setup steps, metering |
| 4 — Report | `crates/report` | table, Markdown and JSON output |
| 5 — Diff & budgets | `crates/diff` | comparing reports, budgets, the verdict |
| 6 — DX, CI & docs | `docs/`, `examples/`, `fixtures/`, `.github/` | docs, examples, workflows |

More in [docs/architecture.md](docs/architecture.md) and the decision records
in [docs/adr/](docs/adr/README.md).

## Contributing

The repo is split so that several people can work at once without merge
conflicts. Start with [CONTRIBUTING.md](CONTRIBUTING.md), then pick an issue
from [ISSUES.md](ISSUES.md). Every issue there is also filed on GitHub with the
same number. Comment on the issue and wait to be assigned before you start.

```sh
cargo test --workspace     # offline: runs against fixtures/counter.wasm
```

## License

[Apache-2.0](LICENSE)
