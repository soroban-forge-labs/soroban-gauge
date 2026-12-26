//! Runs each scenario in a fresh in-process Soroban host and reads the
//! metered resources of the measured call.
//!
//! Every scenario gets its own `Env`, so scenarios never see each other's
//! state and their order does not matter. Inside a scenario the setup steps
//! run first, unmeasured, and the scenario's own call runs last; the host
//! resets metering before every top-level call, so only that last call is
//! reported.
//!
//! With a `snapshot` in gauge.toml, every scenario starts from that real
//! ledger state instead of an empty ledger (see [`Ledger`]).
//!
//! What the numbers do and do not include is documented in
//! `docs/accuracy.md`. In short: auth is mocked (no signature verification
//! cost) and transaction-size fees are not modelled.

mod accounts;
mod ledger;

pub use ledger::{Deployed, Ledger};

use std::panic::{self, AssertUnwindSafe};

use sha2::{Digest, Sha256};
use soroban_gauge_core::report::WasmInfo;
use soroban_gauge_core::{
    Event, Fee, GaugeConfig, Limits, Report, Resources, Scenario, ScenarioResult, Status,
    REPORT_FORMAT_VERSION,
};
use soroban_gauge_spec::ContractSpec;
use soroban_sdk::testutils::EnvTestConfig;
use soroban_sdk::xdr::ScVal;
use soroban_sdk::{Address, Env, Symbol, TryFromVal, Val, Vec as SorobanVec};

use accounts::Accounts;

/// soroban-sdk version the measurements run on. Instruction counts depend on
/// the host's cost model, so reports record it and `diff` warns when two
/// reports disagree. A test checks it against the workspace Cargo.toml.
pub const SDK_VERSION: &str = "30.1.0";

/// Options that change how scenarios run, from CLI flags.
#[derive(Debug, Clone, Default)]
pub struct RunOptions {
    /// Only run scenarios whose name contains this text.
    pub filter: Option<String>,
    /// Do not enforce the mainnet per-transaction resource limits.
    pub no_network_limits: bool,
}

/// Runs every scenario in `config` against `wasm`, each from an empty ledger.
pub fn run(config: &GaugeConfig, wasm: &[u8], opts: &RunOptions) -> Report {
    run_on(config, wasm, None, opts)
}

/// Runs every scenario in `config` against `wasm`, each from `ledger` when
/// given. `config` must hold one contract (see `GaugeConfig::for_contract`).
pub fn run_on(
    config: &GaugeConfig,
    wasm: &[u8],
    ledger: Option<&Ledger>,
    opts: &RunOptions,
) -> Report {
    let spec = ContractSpec::from_wasm(wasm)
        .map_err(|e| e.to_string())
        .and_then(|spec| check_deployment(config, wasm, ledger).map(|()| spec));
    let scenarios = config
        .scenarios
        .iter()
        .filter(|s| {
            opts.filter
                .as_ref()
                .is_none_or(|f| s.name.contains(f.as_str()))
        })
        .map(|s| match &spec {
            Ok(spec) => run_scenario(config, spec, wasm, ledger, s, opts),
            Err(e) => failed(s, e.clone()),
        })
        .collect();

    Report {
        format_version: REPORT_FORMAT_VERSION,
        gauge_version: env!("CARGO_PKG_VERSION").to_string(),
        sdk_version: SDK_VERSION.to_string(),
        wasm: WasmInfo {
            sha256: hex::encode(Sha256::digest(wasm)),
            size_bytes: wasm.len() as u64,
        },
        scenarios,
    }
}

fn failed(s: &Scenario, error: String) -> ScenarioResult {
    let (error, error_details) = split_first_line(&error);
    ScenarioResult {
        name: s.name.clone(),
        function: s.function.clone(),
        status: Status::Failed,
        error: Some(error),
        error_details,
        ..Default::default()
    }
}

/// First non-empty line of `message`, and the rest (if any) for
/// `error_details`. Host panics can carry dozens of lines of diagnostics.
fn split_first_line(message: &str) -> (String, Option<String>) {
    let trimmed = message.trim();
    match trimmed.split_once('\n') {
        Some((first, rest)) if !rest.trim().is_empty() => {
            (first.trim_end().to_string(), Some(rest.trim().to_string()))
        }
        _ => (trimmed.to_string(), None),
    }
}

/// Checks, before any scenario runs, that the contract `id` points at is
/// in the snapshot and runs `wasm` (unless `upgrade` is set). A mismatch
/// fails every scenario with the same message instead of measuring the
/// wrong code.
fn check_deployment(
    config: &GaugeConfig,
    wasm: &[u8],
    ledger: Option<&Ledger>,
) -> Result<(), String> {
    let contract = config.contract();
    let (Some(id), Some(ledger)) = (&contract.id, ledger) else {
        return Ok(());
    };
    match ledger.deployed(id)? {
        None => Err(format!(
            "contract {id} is not in the snapshot (ledger {}); create it with `stellar snapshot create --address {id} --network <network>`",
            ledger.sequence()
        )),
        Some(Deployed::StellarAsset) => Err(format!(
            "contract {id} is a Stellar Asset Contract, which has no wasm to measure; measure a contract that calls it instead"
        )),
        Some(Deployed::ExternalRef) => Err(format!(
            "contract {id} runs code through an executable reference, which gauge cannot resolve yet; measure its wasm with `upgrade = true`"
        )),
        Some(Deployed::Wasm(_)) if contract.upgrade => Ok(()),
        Some(Deployed::Wasm(hash)) => {
            let local: [u8; 32] = Sha256::digest(wasm).into();
            if hash == local {
                Ok(())
            } else {
                Err(format!(
                    "contract {id} runs wasm {} but gauge.toml's wasm is {}; fetch the deployed code with `stellar contract fetch --id {id} --network <network> -o <file>.wasm`, or set `upgrade = true` to measure this build against the deployed contract's storage",
                    hex::encode(hash),
                    hex::encode(local)
                ))
            }
        }
    }
}

fn run_scenario(
    config: &GaugeConfig,
    spec: &ContractSpec,
    wasm: &[u8],
    ledger: Option<&Ledger>,
    s: &Scenario,
    opts: &RunOptions,
) -> ScenarioResult {
    // A contract panic surfaces as an Err from try_invoke_contract, but the
    // SDK itself panics on misuse (e.g. a malformed strkey). Catch those so
    // one bad scenario does not abort the whole run, and keep the default
    // hook from printing a backtrace for an error we report anyway.
    let previous_hook = panic::take_hook();
    panic::set_hook(Box::new(|_| {}));
    let started = std::time::Instant::now();
    let outcome = panic::catch_unwind(AssertUnwindSafe(|| {
        measure(config, spec, wasm, ledger, s, opts)
    }));
    let elapsed_ms = Some(started.elapsed().as_millis() as u64);
    panic::set_hook(previous_hook);

    let result = match outcome {
        Ok(Ok(m)) => {
            let limit_violations = check_limits(&s.limits, &m.resources, &m.fee);
            ScenarioResult {
                name: s.name.clone(),
                function: s.function.clone(),
                status: Status::Ok,
                error: None,
                resources: Some(m.resources),
                fee: Some(m.fee),
                limit_violations,
                events: m.events,
                ..Default::default()
            }
        }
        Ok(Err(e)) => failed(s, e),
        Err(panic) => failed(s, format!("host panicked: {}", panic_message(&panic))),
    };
    ScenarioResult {
        elapsed_ms,
        ledger: ledger.map(Ledger::sequence),
        ..result
    }
}

fn panic_message(p: &Box<dyn std::any::Any + Send>) -> String {
    p.downcast_ref::<String>()
        .cloned()
        .or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string()))
        .unwrap_or_else(|| "unknown panic".into())
}

fn to_vals(env: &Env, args: Vec<ScVal>) -> Result<SorobanVec<Val>, String> {
    let mut out = SorobanVec::new(env);
    for a in args {
        out.push_back(Val::try_from_val(env, &a).map_err(|e| format!("converting {a:?}: {e:?}"))?);
    }
    Ok(out)
}

fn invoke(
    env: &Env,
    contract: &Address,
    function: &str,
    args: SorobanVec<Val>,
) -> Result<(), String> {
    let sym = Symbol::try_from_val(env, &function)
        .map_err(|_| format!("`{function}` is not a valid function name"))?;
    match env.try_invoke_contract::<Val, soroban_sdk::Error>(contract, &sym, args) {
        Ok(_) => Ok(()),
        Err(Ok(e)) => Err(format!("`{function}` returned an error: {e:?}")),
        Err(Err(e)) => Err(format!("`{function}` failed: {e:?}")),
    }
}

/// What one successful measurement produced.
struct Measured {
    resources: Resources,
    fee: Fee,
    events: Vec<Event>,
}

/// Short text for an event topic. Values are summarised, not dumped: the
/// point is to recognise the event, and addresses differ per run anyway.
fn topic_text(v: &soroban_sdk::xdr::ScVal) -> String {
    use soroban_sdk::xdr::ScVal as V;
    match v {
        V::Symbol(s) => s.to_utf8_string_lossy(),
        V::String(s) => s.to_utf8_string_lossy(),
        V::Bool(b) => b.to_string(),
        V::U32(n) => n.to_string(),
        V::I32(n) => n.to_string(),
        V::U64(n) => n.to_string(),
        V::I64(n) => n.to_string(),
        V::Address(_) => "address".into(),
        V::Bytes(_) => "bytes".into(),
        V::Vec(_) => "vec".into(),
        V::Map(_) => "map".into(),
        V::Void => "void".into(),
        other => format!("{:?}", other.discriminant()).to_lowercase(),
    }
}

fn events_of(env: &Env) -> Vec<Event> {
    use soroban_sdk::testutils::Events as _;
    use soroban_sdk::xdr::ContractEventBody;
    env.events()
        .all()
        .events()
        .iter()
        .map(|e| match &e.body {
            ContractEventBody::V0(b) => Event {
                topics: b.topics.iter().map(topic_text).collect(),
            },
        })
        .collect()
}

fn measure(
    config: &GaugeConfig,
    spec: &ContractSpec,
    wasm: &[u8],
    ledger: Option<&Ledger>,
    s: &Scenario,
    opts: &RunOptions,
) -> Result<Measured, String> {
    let test_config = EnvTestConfig {
        capture_snapshot_at_drop: false,
    };
    let env = match ledger {
        None => Env::new_with_config(test_config),
        Some(ledger) => {
            let mut env = Env::from_ledger_snapshot(ledger.source());
            env.set_config(test_config);
            ledger.preload(&env)?;
            env
        }
    };
    env.mock_all_auths();
    if opts.no_network_limits {
        env.cost_estimate().disable_resource_limits();
    }

    let mut accounts = Accounts::new(&env);

    let contract = match &config.contract().id {
        Some(id) => deployed_contract(&env, id, wasm, config.contract().upgrade),
        None => deploy(&env, config, spec, wasm, &mut accounts)?,
    };
    accounts.set_contract(contract.clone());

    for (i, step) in s.setup.iter().enumerate() {
        let args = spec
            .args(&step.function, step.args.as_ref(), &mut accounts)
            .map_err(|e| format!("setup step {} (`{}`): {e}", i + 1, step.function))?;
        let vals = to_vals(&env, args)?;
        invoke(&env, &contract, &step.function, vals)
            .map_err(|e| format!("setup step {}: {e}", i + 1))?;
    }

    let args = spec.args(&s.function, s.args.as_ref(), &mut accounts)?;
    let vals = to_vals(&env, args)?;
    invoke(&env, &contract, &s.function, vals)?;

    let r = env.cost_estimate().resources();
    let f = env.cost_estimate().fee();
    let events = events_of(&env);
    Ok(Measured {
        events,
        resources: Resources {
            instructions: r.instructions,
            mem_bytes: r.mem_bytes,
            disk_read_entries: r.disk_read_entries,
            memory_read_entries: r.memory_read_entries,
            write_entries: r.write_entries,
            disk_read_bytes: r.disk_read_bytes,
            write_bytes: r.write_bytes,
            contract_events_size_bytes: r.contract_events_size_bytes,
            persistent_rent_ledger_bytes: r.persistent_rent_ledger_bytes,
            persistent_entry_rent_bumps: r.persistent_entry_rent_bumps,
            temporary_rent_ledger_bytes: r.temporary_rent_ledger_bytes,
            temporary_entry_rent_bumps: r.temporary_entry_rent_bumps,
        },
        fee: Fee {
            total: f.total,
            instructions: f.instructions,
            disk_read_entries: f.disk_read_entries,
            write_entries: f.write_entries,
            disk_read_bytes: f.disk_read_bytes,
            write_bytes: f.write_bytes,
            contract_events: f.contract_events,
            persistent_entry_rent: f.persistent_entry_rent,
            temporary_entry_rent: f.temporary_entry_rent,
        },
    })
}

/// Registers `wasm` as a new contract, running its constructor.
fn deploy(
    env: &Env,
    config: &GaugeConfig,
    spec: &ContractSpec,
    wasm: &[u8],
    accounts: &mut Accounts,
) -> Result<Address, String> {
    let ctor_args = match spec.constructor() {
        Some(_) => spec
            .args(
                soroban_gauge_spec::CONSTRUCTOR,
                config.contract().constructor.as_ref(),
                accounts,
            )
            .map_err(|e| format!("constructor: {e}"))?,
        None if config.contract().constructor.is_some() => {
            return Err(
                "gauge.toml sets constructor args but the contract has no constructor".into(),
            )
        }
        None => vec![],
    };
    let ctor_vals = to_vals(env, ctor_args)?;
    Ok(env.register(wasm, ctor_vals))
}

/// The contract already deployed at `id` in the snapshot. With `upgrade`,
/// its code is replaced by `wasm` first; its storage stays as it is.
///
/// The wasm is always uploaded: `stellar snapshot create` copies a
/// contract's instance and storage but not always its code entry. Without
/// `upgrade` the hash was already checked against the instance, so this
/// recreates exactly the code entry the network has.
fn deployed_contract(env: &Env, id: &str, wasm: &[u8], upgrade: bool) -> Address {
    let contract = Address::from_str(env, id);
    let hash = env
        .deployer()
        .upload_contract_wasm(soroban_sdk::Bytes::from_slice(env, wasm));
    if upgrade {
        env.as_contract(&contract, || {
            env.deployer()
                .update_current_contract(soroban_sdk::ContractExecutable::Wasm(hash));
        });
    }
    // A freshly uploaded code entry starts with the minimum TTL, so the first
    // call that extends the instance would also pay rent to extend the code,
    // which on the network has long been live. Start it at the maximum
    // instead; this runs before the measured call and is not counted.
    let max = env.storage().max_ttl();
    env.deployer()
        .extend_ttl_for_code(contract.clone(), max, max);
    contract
}

/// Human-readable description of every limit in `limits` that was exceeded.
pub fn check_limits(limits: &Limits, r: &Resources, f: &Fee) -> Vec<String> {
    let mut out = vec![];
    let mut check = |name: &str, limit: Option<i64>, actual: i64| {
        if let Some(limit) = limit {
            if actual > limit {
                out.push(format!("{name}: {actual} > limit {limit}"));
            }
        }
    };
    check("instructions", limits.instructions, r.instructions);
    check("mem_bytes", limits.mem_bytes, r.mem_bytes);
    check(
        "write_bytes",
        limits.write_bytes.map(i64::from),
        r.write_bytes.into(),
    );
    check("fee_total", limits.fee_total, f.total);
    out
}

#[cfg(test)]
mod tests;
