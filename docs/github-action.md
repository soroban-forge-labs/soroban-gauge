# GitHub Action

The repository is also a GitHub Action. On a pull request it measures your
contract on the PR and on its base commit with the PR's `gauge.toml`, writes
both tables and the diff to the job summary, can keep one up-to-date comment
on the PR, and fails the job when a metric goes over budget.

## Quick start

```yaml
# .github/workflows/gauge.yml
name: gauge
on: pull_request

permissions:
  contents: read

jobs:
  gauge:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
        with:
          fetch-depth: 0              # the base commit must be available
      - uses: dtolnay/rust-toolchain@stable
        with:
          targets: wasm32v1-none
      - uses: soroban-forge-labs/soroban-gauge@v0.1.0
        with:
          config: gauge.toml
          build: cargo build --target wasm32v1-none --release
```

`build` runs twice: once in your checkout and once in a worktree of the base
commit. If your contract builds with `stellar contract build`, install
stellar-cli in an earlier step and use that as `build`.

## Comment on the pull request

```yaml
permissions:
  contents: read
  pull-requests: write

# ...
      - uses: soroban-forge-labs/soroban-gauge@v0.1.0
        with:
          build: stellar contract build
          comment: true
```

The action posts one comment and edits it on every push, so a long PR does
not collect a pile of them. Pull requests from forks get a read-only token,
so the comment step is skipped there; the job summary still has everything.

## Inputs

| Input | Default | Meaning |
|---|---|---|
| `config` | `gauge.toml` | Path to gauge.toml. |
| `wasm` | the `wasm` in gauge.toml | Wasm to measure, relative to the repository root. |
| `build` | (none) | Command that builds the wasm. Leave empty when the wasm is committed. |
| `max-increase` | from `[budget]` | Override the default allowed increase, in percent. |
| `baseline` | (none) | A committed JSON report to diff against, instead of measuring the base commit. |
| `comment` | `false` | Keep one PR comment with the diff. Needs `pull-requests: write`. |
| `fail-on-regression` | `true` | Fail the job when a metric is over budget. |
| `version` | the action's ref | soroban-gauge release (`0.1.0`) or git ref to install. |
| `github-token` | `github.token` | Used for the comment and to download releases. |

## Outputs

| Output | Meaning |
|---|---|
| `report` | Path of this commit's JSON report. |
| `diff` | Path of the markdown diff (empty when there was no base). |
| `regressed` | `true` when at least one metric went over budget. |

Upload `report` as an artifact if you want to keep the numbers, or set
`fail-on-regression: false` and act on `regressed` yourself.

## Committed baseline instead of building the base

Building the base commit doubles the build time. If that is too slow, commit
a report and diff against it:

```sh
soroban-gauge run -o gauge-baseline.json && git add gauge-baseline.json
```

```yaml
      - uses: soroban-forge-labs/soroban-gauge@v0.1.0
        with:
          build: stellar contract build
          baseline: gauge-baseline.json
```

Regenerate the baseline in the PR that changes costs on purpose, so the
reviewer sees the new numbers in the diff.

## How it installs soroban-gauge

When `version` (or the ref you use the action at) is a release, the action
downloads that release's prebuilt archive and checks its SHA-256. Otherwise
it builds from source with `cargo install`, which takes a few minutes. If a
`soroban-gauge` is already on `PATH`, it uses that one; this repository's own
[gauge workflow](https://github.com/soroban-forge-labs/soroban-gauge/blob/main/.github/workflows/gauge.yml)
relies on that to test the action with the PR's own build.

## When the base can't be measured

The diff is skipped, with a warning in the log, when the base commit has no
wasm at that path, the build command fails there, or the run fails for a
reason other than a scenario error. A scenario the base contract cannot run
(a function the PR adds) is reported as new, not as a failure.

Other CI systems: see [Running soroban-gauge in CI](ci.md).
