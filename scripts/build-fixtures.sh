#!/usr/bin/env bash
# Rebuilds fixtures/*.wasm from the example contracts under examples/.
#
# The test suite runs against the committed wasm so that `cargo test` needs no
# wasm target, no stellar-cli and no network. Building needs stellar-cli
# v25.2+ (soroban-sdk refuses plain `cargo build` for contracts). Run this after changing an example contract and
# commit the result together with the change.
set -euo pipefail
cd "$(dirname "$0")/.."

if ! command -v stellar >/dev/null 2>&1; then
  cat >&2 <<'MSG'
error: stellar-cli is not installed (the `stellar` command was not found).

soroban-sdk only builds contracts through `stellar contract build`, so this
script needs stellar-cli v25.2 or newer. Install it with one of:

  brew install stellar-cli                      # macOS / Linux with Homebrew
  cargo install --locked stellar-cli            # any platform with Rust
  https://developers.stellar.org/docs/tools/cli/install-cli

You do not need it to run the tests: they use the committed fixtures/*.wasm.
MSG
  exit 1
fi

for dir in examples/*/; do
  name=$(basename "$dir")
  # Examples that measure a deployed contract (examples/blend-testnet) have
  # no contract source; their wasm is a fetched fixture, not built here.
  [ -f "$dir/Cargo.toml" ] || continue
  echo "building examples/$name"
  (cd "$dir" && stellar contract build --quiet >/dev/null)
  crate=$(sed -n 's/^name *= *"\(.*\)"/\1/p' "$dir/Cargo.toml" | head -1 | tr '-' '_')
  cp "$dir/target/wasm32v1-none/release/$crate.wasm" "fixtures/$name.wasm"
  echo "  -> fixtures/$name.wasm ($(wc -c < "fixtures/$name.wasm" | tr -d ' ') bytes)"
done
