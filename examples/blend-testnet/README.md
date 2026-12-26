# Blend V2 lending pool on testnet

Measures the read paths of the Blend V2 lending pool deployed on testnet at
`CCEBVDYM32YNYCVNRXQKDFFPISJJCV557CDZEIRBEE4NCV4KHPQ44HGF`, on the storage it
really had at testnet ledger 6,458,111: its configuration, the XLM, USDC and
BLND reserves with their interest and emission state, the backstop, the
oracle, and one account with open positions.

```sh
soroban-gauge run -c examples/blend-testnet/gauge.toml
```

- `snapshot.json`: made with `stellar snapshot create` and trimmed with
  `scripts/trim-snapshot.py` from 48,787 entries (68 MB) to 130 (85 KB).
- `../../fixtures/blend-pool-v2.wasm`: the code deployed at the pool
  (`stellar contract fetch`), SHA-256 `a41fc53d…1350e`, which matches the
  `lendingPoolV2` hash Blend publishes. gauge refuses to run if the
  instance in the snapshot points at different code.

The commands and what the columns mean: [docs/snapshots.md](../../docs/snapshots.md).
