# Contributing to soroban-gauge

The repo is split into six modules so that **several people can work at once
without tripping over each other**. Most of the rules below exist to protect
that.

Everyone taking part is expected to follow the
[Code of Conduct](CODE_OF_CONDUCT.md).

## Module ownership map

| Module | Paths | Label | Depends on |
|---|---|---|---|
| 1 — Core & CLI | `crates/core`, `src/main.rs` | `module:core` | — |
| 2 — Spec & arguments | `crates/spec` | `module:spec` | core |
| 3 — Runner | `crates/runner` | `module:runner` | core, spec |
| 4 — Report | `crates/report` | `module:report` | core |
| 5 — Diff & budgets | `crates/diff` | `module:diff` | core, report (rendering helpers only) |
| 6 — DX, CI & docs | `docs/`, `examples/`, `fixtures/`, `scripts/`, `.github/` | `module:dx` | — |

"Owner" means the module's reviewer and the keeper of its interface. Anyone
can open a PR against any module.

Rules of the road:

- **Stay inside one module** wherever you can. A PR that touches three
  modules needs three reviewers and blocks three people.
- **`crates/core` is shared.** Changes there affect everyone; keep them small
  and say why in the PR.
- Each crate keeps its **own README** (what it owns, its public surface, how
  to test it) and its **own tests**.
- `src/main.rs` stays thin: parse flags, call one crate, map the error to an
  exit code. Logic belongs in a crate.

## The interfaces

Two contracts hold the system together. Changing them costs everyone.

| Contract | Defined in | Consumed by |
|---|---|---|
| `GaugeConfig` (gauge.toml) | `crates/core/src/config.rs` | every crate, every user's config file |
| `Report` (the JSON report) | `crates/core/src/report.rs` | report, diff, every saved baseline |

**The JSON report is a public format.** People commit baselines and diff
against them months later. Adding a field is fine. Renaming or removing one,
or changing what a number means, is a breaking change: bump
`REPORT_FORMAT_VERSION`, update `docs/report-format.md`, and title the PR
`breaking(report): …`.

**gauge.toml rejects unknown keys** (`deny_unknown_fields`) so a typo fails
loudly instead of silently measuring the wrong thing. A new key needs a
default so existing files keep working, and an entry in `docs/gauge-toml.md`.

## Architecture decisions

Decisions that shape the module graph or the two contracts above are recorded
as short ADRs in [`docs/adr/`](docs/adr/README.md). If a change revisits a
settled decision, add a new ADR that supersedes the old one instead of
rewriting history.

## Getting set up

```sh
cargo build --workspace
cargo test --workspace
cargo fmt --all && cargo clippy --workspace --all-targets -- -D warnings
```

**No network, no wasm target and no stellar-cli are needed to run the tests.**
Every suite runs against `fixtures/counter.wasm`, which is built from
`examples/counter` and committed.

If you change `examples/counter`, rebuild the fixture with
`./scripts/build-fixtures.sh` (needs [stellar-cli](https://developers.stellar.org/docs/tools/cli)
v25.2+) and commit both. The dev container (`.devcontainer/`, also used by
Codespaces) installs stellar-cli and the `wasm32v1-none` target for you. Several tests assert on the example's functions, so
re-run everything afterwards.

## Tests

- **New behaviour needs a test.** Bug fixes need one that fails before the
  fix.
- **Tests must not need the network.** Use the fixture. If you need a contract
  the counter cannot express, add a new example under `examples/` and a new
  fixture, rather than downloading one.
- **Do not assert exact instruction counts.** They change whenever
  soroban-sdk's cost model does. Assert relationships instead ("a bigger list
  costs more", "the second call differs from the first"), as
  `crates/runner/src/tests.rs` does.
- `tests/cli.rs` runs the real binary end to end: put exit-code and output
  tests there.

## Style

- `cargo fmt` and `cargo clippy -D warnings` are enforced in CI.
- Comments explain **why**, not what.
- Errors are `GaugeError` variants carrying enough context to act on (which
  file, which scenario, which argument). Never `unwrap()` on user input.
- **Never invent Soroban/Stellar APIs.** Check
  [docs.rs/soroban-sdk](https://docs.rs/soroban-sdk) or the source in your
  cargo registry. If you are unsure, mark it `// TODO(verify)` and say so in
  the PR.
- No new dependencies without a sentence in the PR on why. Dependency-light is
  a goal: the table renderer is hand-written on purpose.

## Adding a new metric

A metric crosses four modules. Do the steps in this order and each one
compiles on its own:

1. **core** (`crates/core/src/report.rs`): add the field to `Resources`, add
   its name to `Resources::METRICS` (that array's length is part of its
   type), and add an arm to `Resources::get`. Adding a field is not a
   breaking report change; see "The interfaces" above.
   `every_metric_name_resolves` fails if the name and `get` disagree.
2. **runner** (`crates/runner/src/lib.rs`): fill the field in `measure()`
   from `env.cost_estimate()`. If the value is not in `InvocationResources`,
   say in the PR where it comes from and how you verified it.
3. **report** (`crates/report/src/lib.rs`): only if it deserves a column in
   the default table, add it to `COLUMNS` and to `rows()` in the same
   position. JSON output includes it automatically.
4. **diff**: nothing to do. `compared_metrics()` reads `Resources::METRICS`,
   and `[budget.metrics]` validation accepts every name in it.
5. **docs**: a row in `docs/metrics.md` (what it means and whether it affects
   the fee) and the example in `docs/report-format.md`.
6. **CHANGELOG.md**: an `Added` entry.

Tests: assert relationships, not exact values (see "Tests" above). For
example, "a call that writes more has a larger value".

## Pull requests

1. Branch from `main`.
2. Prefix the title with the module: `core:`, `spec:`, `runner:`, `report:`,
   `diff:`, `dx:`. Use `breaking(report):` or `breaking(config):` for the
   shared contracts. Titles follow [Conventional Commits](https://www.conventionalcommits.org)
   so the changelog can be generated (`feat(diff): …`, `fix(spec): …`).
3. Put `Closes #N` in the description for each issue it resolves.
4. `cargo test --workspace`, fmt and clippy must pass. CI also measures the
   example contract and posts the cost diff to the job summary.
5. Update the crate's README when you change its public surface, and
   `docs/` when behaviour changes.
6. **Touch only the files the issue needs.** See [SECURITY.md](SECURITY.md):
   PRs that add editor config, build scripts, binary files or unrelated
   changes are closed.

## Picking up work

ISSUES.md is generated: edit `scripts/issues.py` (round one) or
`scripts/issues_round2.py` (round two), then run
`(cd scripts && python3 -B issues.py md) > ISSUES.md`. CI fails if the two
disagree.

[ISSUES.md](ISSUES.md) lists scoped issues per module, tagged **trivial** /
**medium** / **high** by implementation effort. Every one is also a GitHub
issue with the same number.

**Comment on the issue and wait to be assigned before you start.** Several
issues overlap, and ISSUES.md says so where they do. Two people solving
overlapping issues independently will conflict, and only the assigned person's
PR is reviewed.

For a new issue, use the bug report or feature request form: it asks for the
module and labels the issue automatically. Describe the user-visible symptom:
"`diff` passes when a scenario is renamed" beats "diff matching is wrong".

## Releasing

Maintainers: tag `vX.Y.Z` on `main` after updating `CHANGELOG.md`
(`git cliff --unreleased` previews the entry). See
[docs/releasing.md](docs/releasing.md).

## License

Contributions are accepted under [Apache-2.0](LICENSE).
