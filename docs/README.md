# soroban-gauge

**Know what every Soroban contract function costs, and catch it in review
when that changes.**

soroban-gauge runs the calls you list in a `gauge.toml` against your
contract's wasm, in an in-process Soroban host, and reports what each one
used: CPU instructions, memory, ledger reads and writes, event bytes, rent and
the estimated fee. Save the report on `main`, run it again on a pull request,
and `soroban-gauge diff` fails the build when a function got more expensive
than your budget allows.

```console
$ soroban-gauge init target/wasm32v1-none/release/my_contract.wasm   # one scenario per function
$ soroban-gauge run -o base.json                                       # measure
$ soroban-gauge run -o head.json                                       # ...after a change
$ soroban-gauge diff base.json head.json -c gauge.toml                 # exit 1 when over budget
```

Where to go next:

- New here? [Install](install.md), then the [tutorial](tutorial.md).
- Want a cost diff on every pull request? Use the
  [GitHub Action](github-action.md).
- Writing scenarios? The [gauge.toml reference](gauge-toml.md) and the
  [CLI reference](cli-reference.md).
- Wondering how far to trust the numbers? [Accuracy](accuracy.md).

soroban-gauge is part of
[soroban-forge-labs](https://github.com/soroban-forge-labs): soroban-forge
helps you start a contract, soroban-lens helps you watch it once deployed, and
soroban-gauge keeps it cheap while you change it.
