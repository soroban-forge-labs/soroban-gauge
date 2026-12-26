# Accuracy: what the numbers are and are not

soroban-gauge is for **comparison**: is this function more expensive than it
was on `main`? It is not a fee quote for submitting a transaction.

## Exact and deterministic

- `instructions` and `mem_bytes` come from the host's own cost model, the
  same one validators use. Given the same wasm and the same soroban-sdk
  version, they are identical on every machine and every run. That is what
  makes a committed baseline meaningful.
- Ledger reads, writes, bytes, events and rent are counted by the host from
  what the call actually did.

## Not modelled

- **Auth is mocked.** `require_auth` always succeeds and no signature is
  verified, so the instructions for verifying signatures (significant for
  ed25519 and secp256r1 accounts) are missing. The nonce entry that
  `require_auth` writes for a non-source account is still created, and its
  rent is counted. Every scenario is affected equally, so comparisons still
  hold.
- **Transaction size** (the envelope, the footprint, auth entries) is not
  modelled, and neither is the inclusion fee.
- **Fee rates are a snapshot.** soroban-sdk hard-codes the mainnet fee
  configuration from a fixed date and deliberately overestimates the rent
  rate. Real fees drift as validators vote on settings.
- **Archived state.** Entries in this host are live, so `disk_read_*` is
  usually 0. A call that would need to restore archived entries on the network
  costs more there.
- **Empty ledger by default.** Without a `snapshot`, storage starts empty and
  every entry is brand new, so TTL extensions and storage growth that real
  contracts pay for are missing. Measuring against a ledger snapshot
  ([snapshots.md](snapshots.md)) includes them.

## When soroban-sdk changes

A new soroban-sdk can change the cost model, so the same contract can measure
differently after an upgrade. Reports record `sdk_version`, and `diff` warns
when two reports disagree. After bumping the SDK, regenerate the baseline in
the same PR.

## For an exact number

Simulate against the network: `stellar contract invoke --sim-only ...` (or the
RPC method `simulateTransaction`). That answers "what will this transaction
cost now", which is a different question.
