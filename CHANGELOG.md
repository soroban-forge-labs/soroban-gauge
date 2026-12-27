# Changelog

All notable changes to soroban-gauge will be documented here.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.0.0/)
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).
Entries are generated from Conventional Commit titles with
[git-cliff](https://git-cliff.org) (`cliff.toml`).

## [Unreleased]

## [0.1.0] - 2026-12-27

First release.

### Added

- GitHub Action (`action.yml`): measures the PR and its base commit, writes
  both tables and the diff to the job summary, optionally keeps one PR
  comment up to date, and fails on a regression. Installs from the release
  archive when one exists. See docs/github-action.md.
- `release.yml`: prebuilt binaries for Linux (x86_64, aarch64), macOS (Intel,
  Apple silicon) and Windows on every `v*` tag, with SHA-256 checksums;
  `cargo binstall` metadata in Cargo.toml.
- Documentation site: docs/ builds as an mdBook (`book.toml`, `docs.yml`),
  published to GitHub Pages from main once Pages is enabled.
- docs/cli-reference.md, generated from `--help` by
  scripts/gen-cli-reference.sh, with a CI job that fails when it is stale.
- docs/install.md.
- Nightly workflow that builds and tests against the newest stable
  soroban-sdk when it is newer than the pin.
- `soroban-gauge run`: measure every scenario in `gauge.toml` (instructions,
  memory, reads, writes, bytes, events, rent, fee) in an in-process host.
- `soroban-gauge diff`: compare two JSON reports against a percentage budget,
  globally or per metric, and exit 1 on a regression.
- `soroban-gauge list` and `soroban-gauge init`: read the contract interface
  from the wasm and generate a starting `gauge.toml`.
- Arguments by parameter name, converted with the contract spec: integers up
  to 128 bits, bool, Symbol, String, Bytes, BytesN, Address (`@name`,
  `@self`, strkeys), Option, Vec, Map, tuples, structs, unions and enums.
- Per-scenario absolute limits, setup steps, `--filter`, `--no-network-limits`.
- Global `-q/--quiet`: `run` prints nothing on success and `diff` prints only its summary line; `-o` files are still written (#12).
- Table, Markdown and JSON output.
- `--version` also prints the soroban-sdk version and report format (#7).
- `run` without `-c` finds `gauge.toml` in parent directories, up to the repository root (#8).
- Unknown gauge.toml keys suggest the closest valid key, e.g. ``did you mean `wasm`?`` (#9).
- Several contracts in one gauge.toml with named `[[contract]]` entries and `contract = "name"` on scenarios; the single `[contract]` form still works (#10).
- `soroban-gauge check` validates gauge.toml against the contract spec without running it, and lists every problem (#11).
- `soroban-gauge completions <shell>` prints a completion script for bash, zsh, fish, PowerShell or Elvish (#13).
- `${VAR}` and `${VAR:-default}` in gauge.toml's wasm path and argument values, expanded after parsing (#14).
- A missing contract wasm suggests `stellar contract build` (and `--wasm` for `run`) (#15).
- JSON Schema for gauge.toml at `docs/gauge.schema.json`, for completion and validation in Taplo / Even Better TOML (#16).
- `soroban-gauge list --json` returns the contract interface for tooling, and `--no-docs` hides function documentation in human-readable output (#23, #24).
- Symbol argument errors now name the 32-character `a-zA-Z0-9_` rule and the first offending character (#30).
- DX guides for token benchmarking, troubleshooting and soroban-forge
  projects; GitLab CI and CircleCI budget examples; spelling checks in CI.
- `diff --only-regressions` lists only the over-budget metrics; the summary and notes are unchanged (#53).
- `diff --fail-on-removed` exits 1 when a baseline scenario is missing from the new report (#57).
- `diff -f json` has a `summary` object with `regressions`, `improvements`, `within_budget`, `added` and `removed` counts (#61).
- Real ledger state: `snapshot = "..."` in `[contract]` starts every scenario from a `stellar snapshot create` file, `id = "C..."` calls a contract that is already deployed in it with its real storage, and `upgrade = true` measures a new build against that storage. Reports record the snapshot's ledger per scenario, and `diff` warns when base and head used different ledgers.
- `examples/blend-testnet/`: the Blend V2 lending pool live on testnet, measured on its real reserves and positions from a committed, trimmed snapshot; CI runs it offline.
- `scripts/trim-snapshot.py` shrinks a snapshot to configuration plus the accounts you name (the Blend one: 68 MB to 85 KB).

### Changed

- Measures with soroban-sdk 30.1.0 (was 29.0.1), the latest stable release, and stellar-xdr 30. The example counter's numbers are unchanged. Compare reports made with the same SDK version: `soroban-gauge --version` and each report's `sdk_version` say which.
- The dogfooding gauge workflow now runs through the action itself.
- Every third-party action in the workflows is pinned to a commit SHA.

### Fixed

- `diff` now fails when a scenario that passed in the baseline fails in the
  new report; before, it was silently left out of the comparison (#139).
- A changed metric that rounds to 0.00% is shown as `+<0.01%` (#153).
- Budgets must be finite: `nan` or `inf` in gauge.toml or `--max-increase`
  used to disable every budget check (#74, #75).
- Empty `fn` names in scenarios and setup steps are rejected at load (#76).
- Enum arguments given as integers must be one of the enum's cases (#90).
- `init` writes the wasm path relative to the config's directory, so
  `init target/x.wasm -o conf/gauge.toml` works (#91).
- `init` names placeholder accounts after the parameter (`@from`, `@to`)
  instead of using `@alice` everywhere (#92).
- `list` and `init` skip reserved functions such as `__check_auth` (#93).
- Errors writing `-o` files say "writing", not "reading" (#73).
