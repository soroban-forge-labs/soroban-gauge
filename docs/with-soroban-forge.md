# Using soroban-gauge with soroban-forge

[soroban-forge](https://github.com/soroban-forge-labs/soroban-forge) scaffolds
contracts and their build/test CI. soroban-gauge is a separate tool: add its
measurement job alongside the workflow created by `soroban-forge ci-init`.
Neither project needs a dependency on the other.

## Create the config

In a freshly generated forge project, build the contract and generate a
starting configuration from its wasm:

```sh
soroban-forge new my-token --template token
cd my-token
stellar contract build
soroban-gauge init target/wasm32v1-none/release/my_token.wasm
soroban-gauge check -c gauge.toml
```

Replace the generated constructor and argument placeholders with values that
match the contract. Add `setup` calls for state a scenario needs; each
scenario runs in a fresh host, so minting in one scenario does not fund
another. The [token tutorial](tutorial.md) shows a complete example.

## Add a GitHub Actions job

Keep the existing workflow from `soroban-forge ci-init --provider github`.
Add a separate `.github/workflows/gauge.yml` so the cost check runs next to
the forge build-and-test job. Replace `my_token.wasm` if your Cargo package
produces a different filename.

```yaml
name: gauge

on:
  pull_request:

permissions:
  contents: read

jobs:
  measure:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1
        with:
          fetch-depth: 0
      - uses: dtolnay/rust-toolchain@4cda84d5c5c54efe2404f9d843567869ab1699d4
        with:
          toolchain: "1.91"
          targets: wasm32v1-none
      - name: Install soroban-gauge
        run: cargo +1.91 install --locked --git https://github.com/soroban-forge-labs/soroban-gauge soroban-gauge
      - name: Build head and base contracts
        env:
          BASE_SHA: ${{ github.event.pull_request.base.sha }}
        run: |
          git worktree add "$RUNNER_TEMP/gauge-base" "$BASE_SHA"
          (cd "$RUNNER_TEMP/gauge-base" && cargo +1.91 build --target wasm32v1-none --release)
          cargo +1.91 build --target wasm32v1-none --release
      - name: Measure head
        run: soroban-gauge run -c gauge.toml --wasm target/wasm32v1-none/release/my_token.wasm -o head.json -f json
      - name: Measure base
        run: |
          set +e
          soroban-gauge run -c gauge.toml --wasm "$RUNNER_TEMP/gauge-base/target/wasm32v1-none/release/my_token.wasm" -o base.json -f json
          status=$?
          set -e
          if [ "$status" -ne 0 ] && [ "$status" -ne 3 ]; then
            exit "$status"
          fi
      - name: Compare reports
        run: soroban-gauge diff base.json head.json -c gauge.toml -f markdown >> "$GITHUB_STEP_SUMMARY"
```

The base-measurement step accepts only exit code 3, which means a scenario did
not run successfully; all other errors still fail the job. Do not apply this
guard to the head measurement: a broken current scenario should fail the job.

The job builds and measures both versions of the contract while reading
`gauge.toml` from the pull request. It does not change the workflow generated
by soroban-forge or add a runtime dependency between the tools.
