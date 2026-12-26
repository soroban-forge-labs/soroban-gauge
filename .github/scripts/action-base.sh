#!/usr/bin/env bash
# Produces the base report for action.yml: either the committed baseline, or
# a measurement of the PR's base commit with the PR's gauge.toml (so new
# scenarios show up as new, not as missing).
#
# Env: CONFIG, WASM, BUILD, BASELINE, BASE_SHA, RUNNER_TEMP, GITHUB_OUTPUT.
set -euo pipefail

out="$RUNNER_TEMP/soroban-gauge"
mkdir -p "$out"

if [ -n "$BASELINE" ]; then
  if [ ! -f "$BASELINE" ]; then
    echo "::warning::baseline $BASELINE not found; skipping the diff"
    exit 0
  fi
  echo "report=$BASELINE" >> "$GITHUB_OUTPUT"
  exit 0
fi

if ! git cat-file -e "$BASE_SHA^{commit}" 2>/dev/null; then
  git fetch --no-tags --depth=1 origin "$BASE_SHA"
fi

base_dir="$RUNNER_TEMP/soroban-gauge-base"
rm -rf "$base_dir"
git worktree add --detach "$base_dir" "$BASE_SHA" >/dev/null
if [ -n "$BUILD" ]; then
  if ! (cd "$base_dir" && bash -c "$BUILD"); then
    echo "::warning::the build command failed on the base commit; skipping the diff"
    exit 0
  fi
fi

# The wasm path as the base commit sees it: the input, or gauge.toml's.
config_abs="$(cd "$(dirname "$CONFIG")" && pwd)/$(basename "$CONFIG")"
if [ -n "$WASM" ]; then
  base_wasm="$base_dir/$WASM"
else
  wasm_in_config="$(sed -n 's/^[[:space:]]*wasm[[:space:]]*=[[:space:]]*"\([^"]*\)".*/\1/p' "$CONFIG" | head -1)"
  rel_config_dir="$(dirname "$CONFIG")"
  base_wasm="$base_dir/$rel_config_dir/$wasm_in_config"
fi
if [ ! -f "$base_wasm" ]; then
  echo "::warning::no wasm at $base_wasm on the base commit; skipping the diff"
  exit 0
fi

# Exit 3 (a scenario the base cannot run) still writes a report.
set +e
soroban-gauge run -c "$config_abs" --wasm "$base_wasm" -o "$out/base.json" -f json > /dev/null
code=$?
set -e
if [ "$code" -ne 0 ] && [ "$code" -ne 3 ] && [ "$code" -ne 1 ]; then
  echo "::warning::measuring the base failed (exit $code); skipping the diff"
  exit 0
fi
echo "report=$out/base.json" >> "$GITHUB_OUTPUT"
