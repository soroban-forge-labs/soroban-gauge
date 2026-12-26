# Releasing

1. Make sure `main` is green.
2. Bump `version` in `[workspace.package]` in `Cargo.toml` and run
   `cargo build` so `Cargo.lock` follows.
3. Preview the changelog with `git cliff --unreleased`, then move the
   `[Unreleased]` entries in `CHANGELOG.md` under `## [X.Y.Z] - YYYY-MM-DD`.
4. Regenerate the CLI reference if any flag changed:
   `scripts/gen-cli-reference.sh > docs/cli-reference.md`.
5. Commit as `release: vX.Y.Z`, tag `vX.Y.Z`, push the tag.

Pushing the tag runs [`release.yml`](../.github/workflows/release.yml). It
refuses to build when the tag and `Cargo.toml` disagree, builds archives for
five targets (Linux x86_64/aarch64, macOS Intel/Apple silicon, Windows
x86_64), and publishes the GitHub release with the archives, a `.sha256` per
archive, a combined `SHA256SUMS`, and the version's CHANGELOG section as the
notes.

Those archives are what `cargo binstall` and the GitHub Action download, so
check after the release that `uses: soroban-forge-labs/soroban-gauge@vX.Y.Z`
installs in seconds (the log says "from the release").

To try the build matrix without releasing, run the workflow by hand
(**Actions → release → Run workflow**); the archives are kept as run
artifacts.

A crates.io publish is not automated yet.
