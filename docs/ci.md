# Running soroban-gauge in CI

The goal: every pull request shows how it changed the cost of each scenario,
and fails when a change goes over budget.

## The pattern

1. Build the contract on the PR's commit and on the base branch.
2. `soroban-gauge run -o head.json` and `-o base.json` with the same
   gauge.toml (from the PR, so new scenarios show up as "new").
3. `soroban-gauge diff base.json head.json -c gauge.toml -f markdown`,
   appended to `$GITHUB_STEP_SUMMARY`.
4. The diff's exit code (1 on regression) fails the job.

Measuring the base in the same job, instead of committing a baseline file,
means the baseline is never stale and never needs a follow-up commit.

## Example

This repository's [`.github/workflows/gauge.yml`](../.github/workflows/gauge.yml)
does exactly this for `examples/counter`. To use it for your contract, change
`CONTRACT_DIR` and keep the rest.

## Committed baselines

If building the base branch in CI is too slow, commit a baseline instead:

```sh
soroban-gauge run -o gauge-baseline.json
git add gauge-baseline.json
```

and diff against it in CI. Regenerate it in any PR that intentionally changes
costs, so the reviewer sees the new numbers in the diff.

## GitLab CI

This merge-request job builds the contract on the target branch and on the
current commit, measures both with the **current** `gauge.toml`, then fails
when the diff exceeds its budget. Change `CONTRACT_WASM` to the release wasm
filename from your contract's Cargo package. The base run may exit 3 when a
scenario uses a function that does not exist on the target branch; it still
writes a report, so the diff can identify a newly added scenario. Other base
run errors remain failures.

```yaml
gauge:
  stage: test
  image: rust:1.91
  variables:
    GIT_DEPTH: "0"
    CONTRACT_WASM: target/wasm32v1-none/release/my_token.wasm
  rules:
    - if: '$CI_PIPELINE_SOURCE == "merge_request_event"'
  script:
    - rustup target add --toolchain 1.91 wasm32v1-none
    - cargo +1.91 install --locked --git https://github.com/soroban-forge-labs/soroban-gauge soroban-gauge
    - |
      set -eu
      git fetch origin "$CI_MERGE_REQUEST_TARGET_BRANCH_NAME"
      base_sha="$(git rev-parse FETCH_HEAD)"
      git worktree add ../gauge-base "$base_sha"
      (cd ../gauge-base && cargo +1.91 build --target wasm32v1-none --release)
      cargo +1.91 build --target wasm32v1-none --release
      soroban-gauge run -c gauge.toml --wasm "$CONTRACT_WASM" -o head.json -f json
      set +e
      soroban-gauge run -c gauge.toml --wasm "../gauge-base/$CONTRACT_WASM" -o base.json -f json
      base_status=$?
      set -e
      if [ "$base_status" -ne 0 ] && [ "$base_status" -ne 3 ]; then
        exit "$base_status"
      fi
      soroban-gauge diff base.json head.json -c gauge.toml -f markdown
```

`GIT_DEPTH: "0"` makes the target branch commit available for the worktree.
Install Stellar CLI in the job instead if your contract's build requires
`stellar contract build` rather than `cargo build --target wasm32v1-none`.

## CircleCI

Set `BASE_BRANCH` to your default branch and `CONTRACT_WASM` to the release
wasm filename. The Gauge job uses Rust 1.91 or newer; the generated
soroban-forge CircleCI preset may use an older Rust image for the contract
build, so keep this as a separate job.

```yaml
version: 2.1

jobs:
  gauge:
    docker:
      - image: cimg/rust:1.91.0
    environment:
      BASE_BRANCH: main
      CONTRACT_WASM: target/wasm32v1-none/release/my_token.wasm
    steps:
      - checkout
      - run: rustup target add --toolchain 1.91 wasm32v1-none
      - run: cargo +1.91 install --locked --git https://github.com/soroban-forge-labs/soroban-gauge soroban-gauge
      - run:
          name: Measure and compare
          command: |
            set -eu
            git fetch origin "$BASE_BRANCH"
            base_sha="$(git rev-parse FETCH_HEAD)"
            git worktree add /tmp/gauge-base "$base_sha"
            (
              cd /tmp/gauge-base
              cargo +1.91 build --target wasm32v1-none --release
            )
            cargo +1.91 build --target wasm32v1-none --release
            soroban-gauge run -c gauge.toml --wasm "$CONTRACT_WASM" -o head.json -f json
            set +e
            soroban-gauge run -c gauge.toml --wasm "/tmp/gauge-base/$CONTRACT_WASM" -o base.json -f json
            base_status=$?
            set -e
            if [ "$base_status" -ne 0 ] && [ "$base_status" -ne 3 ]; then
              exit "$base_status"
            fi
            soroban-gauge diff base.json head.json -c gauge.toml -f markdown

workflows:
  gauge:
    jobs:
      - gauge:
          filters:
            branches:
              ignore: main
```

This branch filter runs the comparison on non-default branches. If your
CircleCI project uses a different trigger or default branch, adjust the
workflow filter and `BASE_BRANCH`. The target report intentionally uses the
PR config, so new scenarios can be reported as new rather than omitted.
