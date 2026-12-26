# Measuring against real ledger state

By default every scenario starts from an empty ledger: gauge deploys your
wasm, runs the constructor, runs the setup steps and measures the call. That
is reproducible, but it is not what the contract meets on the network. There,
storage has grown, entries have aged and need their TTL extended, and the
contract calls other contracts that are already deployed.

A ledger snapshot closes that gap. `stellar snapshot create` copies the ledger
entries of the contracts you name (instance, code and storage) from a history
archive into a JSON file. With `snapshot` in `[contract]`, every scenario
starts from that state instead.

## Three ways to use a snapshot

| gauge.toml | What is measured |
|---|---|
| `snapshot` | Your wasm, deployed fresh into the real ledger, so it can call real contracts (a token, an oracle, a pool) that are in the snapshot. |
| `snapshot` + `id` | The contract already deployed at `id`, with its real storage. `wasm` must be the deployed code; gauge checks the hash. |
| `snapshot` + `id` + `upgrade = true` | Your new build, swapped in for the deployed code at `id`, running on its real storage: what will this upgrade cost on the data that is there today? |

## Example: a Blend lending pool on testnet

[`examples/blend-testnet/`](../examples/blend-testnet/) measures the read
paths of the Blend V2 lending pool that is live on testnet, on the state it
had at testnet ledger 6,458,111. CI runs it on every pull request, offline,
from the committed snapshot.

```console
$ soroban-gauge run -c examples/blend-testnet/gauge.toml
scenario                                    instructions  mem bytes  entries read  writes  write bytes  events bytes  fee (stroops)
get_config                                       634,401  1,280,175             2       0            0             0            445
get_reserve_list                                 627,663  1,279,279             3       0            0             0            440
get_reserve: XLM                                 930,189  1,285,743             4       0            0             0            652
get_reserve: USDC                                903,419  1,285,743             4       0            0             0            633
get_positions: account with open positions       669,110  1,281,241             3       0            0             0            469
get_positions: new account                       688,713  1,288,660             3       0            0             0            483
```

How it was made:

```sh
# 1. snapshot the pool, its reserve tokens, backstop and oracle
stellar snapshot create --network testnet \
  --address CCEBVDYM32YNYCVNRXQKDFFPISJJCV557CDZEIRBEE4NCV4KHPQ44HGF \
  --address CDLZFC3SYJYDZT7K67VZ75HPJVIEUVNIXF47ZG2FB2RMQQVU2HHGCYSC \
  --address CAQCFVLOBK5GIULPNZRGATJJMIZL5BSP7X5YJVMGCPTUEPFM4AVSRCJU \
  --address CB22KRA3YZVCNCQI64JQ5WE7UY2VAV7WFLK6A2JN3HEX56T2EDAFO7QF \
  --address CBDVWXT433PRVTUNM56C3JREF3HIZHRBA64NB2C3B2UNCKIS65ZYCLZA \
  --address CAZOKR2Y5E2OSWSIBRVZMJ47RUTQPIGVWSAQ2UISGAVC46XKPGDG5PKI \
  --out snapshot.full.json

# 2. keep the configuration and one account's entries (see below)
scripts/trim-snapshot.py snapshot.full.json -o examples/blend-testnet/snapshot.json \
  --keep GDPAIYJ2FISB5H7JNWDNRERAIMGZSP4HVQKYMKO42KRB23GANJXNG2ZI

# 3. fetch the code that is deployed at the pool
stellar contract fetch --network testnet \
  --id CCEBVDYM32YNYCVNRXQKDFFPISJJCV557CDZEIRBEE4NCV4KHPQ44HGF \
  -o fixtures/blend-pool-v2.wasm
```

```toml
[contract]
wasm = "../../fixtures/blend-pool-v2.wasm"
snapshot = "snapshot.json"
id = "CCEBVDYM32YNYCVNRXQKDFFPISJJCV557CDZEIRBEE4NCV4KHPQ44HGF"

[[scenario]]
name = "get_reserve: XLM"
fn = "get_reserve"
args = { asset = "CDLZFC3SYJYDZT7K67VZ75HPJVIEUVNIXF47ZG2FB2RMQQVU2HHGCYSC" }
```

Addresses in `args` are plain strkeys, so a scenario can name real accounts
and contracts from the snapshot. `@alice`-style generated accounts still work
and start with no balances or trustlines.

## Keep the snapshot small

`stellar snapshot create` copies every storage entry of the contracts you
name, and tokens and pools have one per holder. The full Blend snapshot above
is 48,787 entries and 68 MB, almost all of it XLM balances and user
positions. Scenarios only touch a few.

[`scripts/trim-snapshot.py`](../scripts/trim-snapshot.py) keeps every entry
that is not keyed by an account (configuration, reserves, instances), keys
that name a contract in the snapshot (like a pool's `["ResData", asset]`),
and the per-account entries of the addresses you pass with `--keep`. For the
example that is 130 entries and 85 KB.

## Keeping results comparable

A snapshot is a fixed point in time, so a run against the same file is as
deterministic as a run against an empty ledger. Commit the (trimmed)
snapshot next to gauge.toml and refresh it on purpose, in its own pull
request.

Each scenario in a report records the ledger it started from (`"ledger"` in
JSON). When `diff` compares two reports whose scenarios started from different
ledgers, it prints a warning: the change may come from on-chain state, not
from your code.

## Rent and TTLs

gauge loads every snapshot entry into the host before the measured call, with
the TTL the snapshot records, so rent is charged only for what the call
itself adds: new entries, and extensions past an entry's current TTL.
`stellar snapshot create` does not record TTLs from the archive; it marks
every entry as live forever, so with its files a call never pays to extend an
existing entry. Read the rent column as "rent for new storage" there.

When the deployed contract's code is not in the snapshot, gauge uploads the
wasm from gauge.toml (after checking its hash against the instance) and gives
it the maximum TTL, so the code entry costs nothing extra either.

## Limits

- Only the entries you name with `--address` (and what `stellar snapshot
  create` adds for them: wasm code, an asset issuer) are in the snapshot. A
  call that touches anything else sees it as missing, like on an empty ledger.
- A Stellar Asset Contract has no wasm, so it cannot be the `id` contract. It
  can be in the snapshot and be called by the contract you measure.
- Auth is still mocked, and the fee still uses soroban-sdk's built-in fee
  configuration, not the one from the snapshot's ledger. See
  [accuracy.md](accuracy.md).
