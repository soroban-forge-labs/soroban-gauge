# Install

soroban-gauge is a single binary. Pick one:

## Prebuilt binary

Each [release](https://github.com/soroban-forge-labs/soroban-gauge/releases)
has archives for Linux (x86_64, aarch64), macOS (Intel, Apple silicon) and
Windows (x86_64), each with a `.sha256` file and a combined `SHA256SUMS`.

```sh
# with cargo-binstall: picks the right archive for your platform
cargo binstall soroban-gauge --git https://github.com/soroban-forge-labs/soroban-gauge
```

Or download the archive by hand, check it, and put `soroban-gauge` on your
`PATH`:

```sh
version=0.1.0
target=aarch64-apple-darwin   # or x86_64-unknown-linux-gnu, ...
curl -fsSLO "https://github.com/soroban-forge-labs/soroban-gauge/releases/download/v$version/soroban-gauge-$version-$target.tar.gz"
curl -fsSLO "https://github.com/soroban-forge-labs/soroban-gauge/releases/download/v$version/soroban-gauge-$version-$target.tar.gz.sha256"
shasum -a 256 -c "soroban-gauge-$version-$target.tar.gz.sha256"
tar xzf "soroban-gauge-$version-$target.tar.gz" && mv soroban-gauge ~/.local/bin/
```

## From source

Rust 1.91 or newer:

```sh
cargo install --git https://github.com/soroban-forge-labs/soroban-gauge --locked
```

## In GitHub Actions

You don't need to install anything; the
[GitHub Action](github-action.md) does it.

## Shell completions

```sh
soroban-gauge completions zsh > ~/.zfunc/_soroban-gauge                        # zsh (dir on $fpath)
soroban-gauge completions bash > ~/.local/share/bash-completion/completions/soroban-gauge
soroban-gauge completions fish > ~/.config/fish/completions/soroban-gauge.fish
```

`powershell` and `elvish` work too.

## Check it works

```console
$ soroban-gauge --version
soroban-gauge 0.1.0 (soroban-sdk 30.1.0, report format 1)
```

The soroban-sdk version matters: instruction counts come from that version's
cost model, so compare reports made with the same one.
