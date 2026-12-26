#!/usr/bin/env bash
# Installs soroban-gauge for action.yml. Tries the prebuilt release archive
# first (seconds), then falls back to building from source (minutes).
#
# Env: GAUGE_VERSION (input, may be empty), ACTION_REF (the ref the action was
# used at), GH_TOKEN, RUNNER_OS, RUNNER_ARCH, RUNNER_TEMP, GITHUB_PATH.
set -euo pipefail

repo="soroban-forge-labs/soroban-gauge"
want="${GAUGE_VERSION:-${ACTION_REF:-main}}"
bin_dir="$RUNNER_TEMP/soroban-gauge-bin"
mkdir -p "$bin_dir"
echo "$bin_dir" >> "$GITHUB_PATH"

if command -v soroban-gauge >/dev/null 2>&1; then
  echo "soroban-gauge already on PATH: $(soroban-gauge --version)"
  exit 0
fi

# A release version: "0.2.0" or "v0.2.0".
if [[ "$want" =~ ^v?[0-9]+\.[0-9]+\.[0-9]+([-+].*)?$ ]]; then
  version="${want#v}"
  case "$RUNNER_OS-$RUNNER_ARCH" in
    Linux-X64) target=x86_64-unknown-linux-gnu ;;
    Linux-ARM64) target=aarch64-unknown-linux-gnu ;;
    macOS-X64) target=x86_64-apple-darwin ;;
    macOS-ARM64) target=aarch64-apple-darwin ;;
    Windows-X64) target=x86_64-pc-windows-msvc ;;
    *) target="" ;;
  esac
  if [ -n "$target" ]; then
    ext=tar.gz
    [ "$RUNNER_OS" = Windows ] && ext=zip
    asset="soroban-gauge-$version-$target.$ext"
    tmp="$(mktemp -d)"
    if gh release download "v$version" -R "$repo" -p "$asset" -p "$asset.sha256" -D "$tmp" 2>/dev/null; then
      (cd "$tmp" && if command -v sha256sum >/dev/null; then sha256sum -c "$asset.sha256"; else shasum -a 256 -c "$asset.sha256"; fi)
      if [ "$ext" = zip ]; then unzip -q -o "$tmp/$asset" -d "$bin_dir"; else tar xzf "$tmp/$asset" -C "$bin_dir"; fi
      echo "Installed soroban-gauge $version ($target) from the release"
      exit 0
    fi
    echo "No release archive for $version on $target; building from source."
  fi
  ref_args=(--tag "v$version")
else
  ref_args=(--rev "$want")
  # Branch names are not revisions; let cargo resolve them as branches.
  if git ls-remote --exit-code --heads "https://github.com/$repo.git" "$want" >/dev/null 2>&1; then
    ref_args=(--branch "$want")
  fi
fi

cargo install --locked --root "$RUNNER_TEMP/soroban-gauge-root" \
  --git "https://github.com/$repo" "${ref_args[@]}" soroban-gauge
cp "$RUNNER_TEMP/soroban-gauge-root/bin/"soroban-gauge* "$bin_dir/"
echo "Built soroban-gauge from $repo@$want"
