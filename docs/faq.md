# FAQ

### Why is the fee in the millions of stroops when instructions are tiny?

Rent. A call that creates or extends a persistent entry pays rent for every
ledger the entry is kept alive, and `require_auth` for a non-source account
writes a temporary nonce entry that pays rent too. In the example counter the
instruction fee is under 250 stroops while rent is over two million. See
[metrics.md](metrics.md) for the breakdown, and remember the fee uses a fixed
mainnet snapshot ([accuracy.md](accuracy.md)).

### My numbers changed but my contract didn't. Why?

Most often soroban-sdk changed: its cost model decides instruction counts.
Reports record `sdk_version` and `diff` warns when two reports disagree.
Otherwise check gauge.toml: different arguments or setup steps measure a
different call.

### Is this the fee I will pay on mainnet?

No. Auth is mocked (no signature verification), the transaction-size fee and
inclusion fee are not modelled, and fee rates are a snapshot. Use the numbers
to compare versions of your contract. For a quote, simulate against the
network with `stellar contract invoke --sim-only`. Details:
[accuracy.md](accuracy.md).

### Do I need a network, an account or a deployed contract?

No. Everything runs in-process against your wasm file. That is also why the
results are deterministic and safe to use as a CI baseline.

### Why does each scenario start from scratch?

So scenarios never affect each other: you can reorder, filter or delete one
without changing another's numbers. Put the state a call needs in its `setup`
steps. Background: [ADR 004](adr/004-fresh-env-per-scenario.md).

### How do I pass an address?

`"@alice"` is an account generated for the scenario (the same name is the
same address within a scenario), `"@self"` is the contract under test, and a
`G...`/`C...` strkey is used as is. More argument forms:
[gauge-toml.md](gauge-toml.md#arguments).

### A scenario fails with a contract error. Can I measure the failing path?

Not yet: a failing call makes `run` exit 3. Measuring expected failures is
[issue #38](https://github.com/soroban-forge-labs/soroban-gauge/issues/38).

### What budget should I start with?

The default is 5% for every metric. Many teams set a tighter one for
instructions (1-2%) and `write_bytes = 0.0`, so any new storage written per
call is a deliberate, reviewed change. Then loosen individual metrics that
turn out to be noisy for your contract.

### Why did diff call a +0.00% change "within budget"?

Very small changes round to zero at two decimals. Any non-zero change is
listed, and only changes above the budget fail.

### Where do I report a bug or a security problem?

Bugs: the issue forms on GitHub. Security problems: privately, see
[SECURITY.md](../SECURITY.md).
