# Troubleshooting

This page maps user-visible `soroban-gauge` errors to causes and fixes. The
[exit-code reference](exit-codes.md) explains what CI should do with each
process status. Start with `soroban-gauge check -c gauge.toml` to validate
configuration arguments against the contract spec without running calls.

## Config and file errors

### `no gauge.toml here or in any parent directory up to the repository root`

Run in a directory containing `gauge.toml`, or pass the path with `-c` /
`--config`. Automatic lookup stops at the repository root.

### `reading <path>: <error>`

The file could not be read. Check the path and permissions. For a missing wasm,
build it with `stellar contract build` or pass the correct path using
`--wasm`.

### `writing <path>: <error>`

The output directory may not exist or may not be writable. Create it or choose
a writable `-o` path.

### `invalid config <path>: <message>`

The TOML could not be parsed or failed validation. Fix the reported key/value
and rerun `check`. Parser errors can also identify an invalid type, missing
field, or malformed syntax; see the [config reference](gauge-toml.md).

### `unknown field <key>` / `did you mean <key>?`

A key is misspelled or unsupported in that table. Use the suggested spelling
and see the [gauge.toml reference](gauge-toml.md).

### `no [contract] entry` / `no [[scenario]] entries`

Add a contract with its wasm path and at least one named scenario.

### `a scenario has an empty name`

Give each scenario a non-empty name.

### `scenario <name> has an empty fn`

Give each measured scenario a non-empty function name.

### `scenario <name>: setup step <n> has an empty fn`

Give each setup call a non-empty function name.

### `duplicate scenario name <name>`

Scenario names are diff keys and must be unique across the file.

### `contract <n> has an empty name` / `duplicate contract name <name>` / `contract <n> needs a name`

With multiple `[[contract]]` entries, give each a non-empty, unique name.

### `scenario <name> needs contract = "..."`

A config with multiple contracts must select one in every scenario.

### `scenario <name> calls contract <name>, which is not defined`

Match the scenario's `contract` value to a name in a `[[contract]]` entry.

### `unknown budget metric <metric>`

Use a metric listed in [metrics.md](metrics.md), or `fee_total`.

### `budget... must be a finite number` / `budget... must not be negative`

Set the budget percentage to a finite, non-negative number. This also applies
to `diff --max-increase`.

### `unclosed ${`

Close the variable reference, for example `${NAME}`.

### `${<reference>} is not a valid variable reference`

Use a name made of letters, digits, or underscores that does not start with a
digit.

### `environment variable <name> is not set`

Set the variable or use a default such as `${NAME:-default}` in the config.

### `--wasm only works with one`

`--wasm` overrides one contract only. Put the wasm path in each contract entry
when measuring multiple contracts.

### `already exists (use --force to overwrite)`

`init` will not replace an existing config by default. Back it up, or rerun
with `--force` if replacement is intended.

## Wasm, spec, and arguments

### `contract spec: reading contract spec from wasm: <error>`

The file is not a readable Soroban contract wasm, or it has no valid embedded
spec. Build the intended contract and confirm the path with
`soroban-gauge list <wasm>`.

### `contract has no function <fn> (it has: ...)`

The function name does not match the wasm's exported spec. Copy the exact name
from `soroban-gauge list <wasm>`.

### `<fn> takes <n> argument(s) but none were given`

Supply every required parameter in `args`. Optional parameters may be omitted.

### `missing argument <name>`

Add the required parameter to the named `args` table.

### `<fn> takes <n> argument(s), got <m>`

The positional `args` array must have exactly the number of parameters shown by
`soroban-gauge list`.

### `args must be a table (by name) or an array (in order)`

Use a TOML table keyed by parameter name, or an array in parameter order.

### `<fn> has no parameter <name>`

Correct the table key to a parameter name shown by `soroban-gauge list`.

### `expected an integer` / `<value> is not a valid integer for this type` / `<value> is out of range`

Use an integer within the spec type's range. Write `u128` / `i128` values as
strings when they do not fit in a TOML integer.

### `expected a bool` / `expected a string` / `expected an array` / `expected a table`

Match the TOML value shape to the parameter type. See the
[argument type table](gauge-toml.md#arguments).

### `bad hex <value>` / `expected <n> bytes, got <m>`

Use valid hexadecimal bytes, optionally prefixed with `0x`; `BytesN<n>` must
contain exactly `n` bytes.

### `<value> is not a valid Symbol` / `string too long` / `bytes too long`

Use a valid Soroban Symbol and stay within the host's maximum string/byte
length.

### `arguments of type <type> are not supported yet`

That spec type cannot currently be supplied from TOML (for example `U256`,
`I256`, `MuxedAddress`, `Val`, `Error`, or `Result`). Remove that scenario or
use a supported interface.

### `<value> is not an address` / `` `@` must be followed by a name ``

Use a non-empty `@name`, `@self` after contract registration, or a valid
`G...` / `C...` strkey.

### `invalid strkey <value>: bad version byte` / `invalid strkey <value>: bad checksum`

Check the complete account/contract strkey. For test scenarios, generated
`@name` addresses avoid copying strkeys.

### `duplicate map key`

Remove duplicate keys after their values have been converted to Soroban values.

### `map too large` / `vec too large`

Keep the collection within Soroban XDR limits.

### `expected a <n>-tuple, got <m> item(s)` / `<type> has <n> field(s)`

Supply the exact number of tuple elements or tuple-struct fields.

### `<type> is a tuple struct: expected an array`

Use an array for a tuple struct.

### `<type> is a struct: expected a table`

Use a table for a named-field struct.

### `<type>: missing field <name>`

Add the required struct field.

### `<type> has no field <name>`

Remove the unknown field or correct its name.

### `<type> has no case <case>` / `<value> is not a case of <type>`

Use an enum or union case from the contract spec. Numeric enum values must
match a declared case.

### `<type> is a union: expected "Case" or ["Case", ...]`

Use a unit-case string or an array beginning with the case name.

### `<type>::<case> takes no values` / `<type>::<case> takes <n> value(s)`

Supply exactly the payload values required by that union case.

### `type <name> is not defined in the contract spec`

Rebuild the wasm after changing contract types, and use only types exported by
the contract spec.

### `<fn> is not a valid function name`

Rebuild the contract with a valid exported function name, then regenerate or
update the scenario.

### `converting <value>: <error>`

The spec value could not be converted to a host value. Recheck its type and
spelling; the nested error identifies the value.

### `@self` is not available in constructor arguments

The contract address does not exist until registration finishes. If
initialization needs the contract's own address, read it inside the contract
with `env.current_contract_address()` or pass it in a later `setup` call.

## Scenario failures and budgets

### `constructor args are set but the contract has no constructor`

Remove `constructor` from `[contract]`; the wasm has no constructor.

### `<fn> returned an error: ...`

The contract returned an error for these inputs. Check its preconditions and
add setup calls to create the required state.

### `<fn> failed: ...`

The host rejected the call. Inspect the scenario's arguments and, for JSON
reports, `error_details` for the remaining host diagnostics.

### `host panicked: ...`

The contract panicked or the host rejected the call. Check its inputs and
inspect `error_details` when using a JSON report.

### `scenario <name>: <message>`

This prefixes an argument or call problem with the scenario that failed. Use
the more specific message that follows it to fix the config or contract.

### `setup step <n> ...`

The numbered setup call failed before the measured call. Validate that step's
function, arguments, and ordering.

### Network resource limit exceeded

The call exceeded Soroban's per-transaction limit. Reduce the work, or use
`run --no-network-limits` only to inspect a measurement outside those limits;
that flag does not make the call network-deployable.

### `over limit: <scenario>: <metric>: <actual> > limit <limit>`

The call ran, but exceeded an absolute `[scenario.limits]` ceiling. Optimize it
or deliberately adjust that ceiling. `run` exits 1.

### `<n> of <total> scenario(s) failed`

At least one measured call failed. Read the `failed:` lines in the report, fix
the scenario or contract, then rerun. The process exits 3.

### `<n> budget violation(s)`

`diff` found one or more metrics over budget. Inspect the changed metrics,
optimize the regression, or change the budget only when the increase is
intentional. `diff` exits 1.

### `<n> metric(s) over budget`

The diff summary reports how many metrics exceeded the configured increase.
Review the listed scenarios and metrics.

## Reports and output

### `invalid report <path>: <message>`

The JSON report is malformed or has an unsupported `format_version`.
Regenerate both reports with the same soroban-gauge report format.

### `format_version <n> is not supported (this build reads <n>)`

The report was written by an incompatible version. Recreate it using the
current binary, or install the version that produced it.

### `unknown format <format> (table, markdown, json)`

Use `-f table`, `-f markdown`, or `-f json`.

### `reports were measured on different soroban-sdk versions (<base> vs <head>)`

Instruction counts may use different cost models. Rebuild both reports with
the same Gauge/SDK version before deciding whether the contract itself
regressed.
