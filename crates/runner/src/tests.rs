use std::path::Path;

use super::*;

fn wasm() -> Vec<u8> {
    std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/counter.wasm"
    ))
    .unwrap()
}

fn config(scenarios: &str) -> GaugeConfig {
    let text = format!(
        "[contract]\nwasm = \"counter.wasm\"\nconstructor = {{ admin = \"@admin\" }}\n{scenarios}"
    );
    GaugeConfig::parse(&text, Path::new("gauge.toml")).unwrap()
}

fn run_one(scenarios: &str) -> ScenarioResult {
    let r = run(&config(scenarios), &wasm(), &RunOptions::default());
    r.scenarios.into_iter().next().unwrap()
}

#[test]
fn measures_a_call() {
    let s = run_one(
        "[[scenario]]\nname = \"inc\"\nfn = \"increment\"\nargs = { user = \"@alice\", by = 1 }\n",
    );
    assert_eq!(s.status, Status::Ok, "{:?}", s.error);
    let r = s.resources.unwrap();
    assert!(r.instructions > 0);
    assert!(r.write_entries >= 1, "{r:?}");
    assert!(r.contract_events_size_bytes > 0, "{r:?}");
    assert!(s.fee.unwrap().total > 0);
}

#[test]
fn measurements_are_deterministic() {
    let sc =
        "[[scenario]]\nname = \"inc\"\nfn = \"increment\"\nargs = { user = \"@alice\", by = 1 }\n";
    let mut a = run(&config(sc), &wasm(), &RunOptions::default());
    let mut b = run(&config(sc), &wasm(), &RunOptions::default());
    // Wall-clock time is the one field allowed to differ.
    for r in [&mut a, &mut b] {
        for s in &mut r.scenarios {
            s.elapsed_ms = None;
        }
    }
    assert_eq!(a, b);
}

#[test]
fn every_scenario_is_timed_but_not_compared() {
    let r = run(
        &config("[[scenario]]\nname = \"a\"\nfn = \"admin\"\n[[scenario]]\nname = \"bad\"\nfn = \"nope\"\n"),
        &wasm(),
        &RunOptions::default(),
    );
    assert!(r.scenarios.iter().all(|s| s.elapsed_ms.is_some()));
    // diff reads metrics through Report::metric, which does not know it.
    assert_eq!(r.metric("a", "elapsed_ms"), None);
}

#[test]
fn setup_steps_change_what_is_measured() {
    // A second increment updates an existing entry instead of creating it.
    let first = run_one(
        "[[scenario]]\nname = \"first\"\nfn = \"increment\"\nargs = { user = \"@alice\", by = 1 }\n",
    );
    let second = run_one(
        "[[scenario]]\nname = \"second\"\nfn = \"increment\"\nargs = { user = \"@alice\", by = 1 }\nsetup = [{ fn = \"increment\", args = { user = \"@alice\", by = 1 } }]\n",
    );
    assert_eq!(second.status, Status::Ok, "{:?}", second.error);
    assert_ne!(first.resources, second.resources);
}

#[test]
fn cost_grows_with_input_size() {
    let small = run_one(
        "[[scenario]]\nname = \"s\"\nfn = \"increment_many\"\nargs = { users = [\"@a\"] }\n",
    );
    let big = run_one(
        "[[scenario]]\nname = \"b\"\nfn = \"increment_many\"\nargs = { users = [\"@a\", \"@b\", \"@c\", \"@d\"] }\n",
    );
    assert!(big.resources.unwrap().instructions > small.resources.unwrap().instructions);
}

#[test]
fn contract_error_is_a_failed_scenario_not_a_crash() {
    let s = run_one(
        "[[scenario]]\nname = \"zero\"\nfn = \"increment\"\nargs = { user = \"@alice\", by = 0 }\n",
    );
    assert_eq!(s.status, Status::Failed);
    assert!(s.error.unwrap().contains("returned an error"));
}

#[test]
fn bad_arguments_fail_the_scenario_with_a_message() {
    let s = run_one(
        "[[scenario]]\nname = \"x\"\nfn = \"increment\"\nargs = { user = \"alice\", by = 1 }\n",
    );
    assert_eq!(s.status, Status::Failed);
    assert!(s.error.unwrap().contains("is not an address"));
}

#[test]
fn self_resolves_to_the_contract() {
    let s = run_one("[[scenario]]\nname = \"x\"\nfn = \"get\"\nargs = { user = \"@self\" }\n");
    assert_eq!(s.status, Status::Ok, "{:?}", s.error);
}

#[test]
fn limits_are_checked() {
    let s = run_one(
        "[[scenario]]\nname = \"inc\"\nfn = \"increment\"\nargs = { user = \"@a\", by = 1 }\n[scenario.limits]\ninstructions = 1\nfee_total = 1\n",
    );
    assert_eq!(s.limit_violations.len(), 2, "{:?}", s.limit_violations);
}

#[test]
fn filter_selects_scenarios() {
    let cfg = config(
        "[[scenario]]\nname = \"read\"\nfn = \"get\"\nargs = { user = \"@a\" }\n[[scenario]]\nname = \"write\"\nfn = \"increment\"\nargs = { user = \"@a\", by = 1 }\n",
    );
    let r = run(
        &cfg,
        &wasm(),
        &RunOptions {
            filter: Some("wri".into()),
            ..Default::default()
        },
    );
    assert_eq!(r.scenarios.len(), 1);
    assert_eq!(r.scenarios[0].name, "write");
}

#[test]
fn report_records_wasm_identity() {
    let r = run(
        &config("[[scenario]]\nname = \"a\"\nfn = \"admin\"\n"),
        &wasm(),
        &RunOptions::default(),
    );
    assert_eq!(r.wasm.size_bytes, wasm().len() as u64);
    assert_eq!(r.wasm.sha256.len(), 64);
}

#[test]
fn sdk_version_constant_matches_cargo_toml() {
    let manifest =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../Cargo.toml")).unwrap();
    assert!(
        manifest.contains(&format!("soroban-sdk = {{ version = \"={SDK_VERSION}\"")),
        "update SDK_VERSION when bumping soroban-sdk"
    );
}

#[test]
fn multi_line_errors_keep_the_first_line() {
    assert_eq!(split_first_line("one line"), ("one line".to_string(), None));
    assert_eq!(
        split_first_line("host panicked: boom\n  event 1\n  event 2\n"),
        (
            "host panicked: boom".to_string(),
            Some("event 1\n  event 2".to_string())
        )
    );
    assert_eq!(
        split_first_line("trailing\n\n"),
        ("trailing".to_string(), None)
    );
}

#[test]
fn records_events_of_the_measured_call_only() {
    // The setup step also emits `Incremented`; only the measured call's
    // event may be recorded.
    let s = run_one(
        "[[scenario]]\nname = \"inc\"\nfn = \"increment\"\nargs = { user = \"@alice\", by = 1 }\nsetup = [{ fn = \"increment\", args = { user = \"@alice\", by = 1 } }]\n",
    );
    assert_eq!(s.status, Status::Ok, "{:?}", s.error);
    assert_eq!(s.events.len(), 1, "{:?}", s.events);
    assert_eq!(s.events[0].topics, vec!["incremented", "address"]);

    let read = run_one("[[scenario]]\nname = \"get\"\nfn = \"get\"\nargs = { user = \"@a\" }\n");
    assert!(read.events.is_empty());
}

/// A ledger with the counter deployed at a known address and `alice`
/// already counted once, as `stellar snapshot create` would capture it.
fn deployed_counter() -> (Ledger, String, String) {
    use soroban_sdk::testutils::{Address as _, Ledger as _};
    use soroban_sdk::xdr::ScAddress;
    let env = Env::new_with_config(EnvTestConfig {
        capture_snapshot_at_drop: false,
    });
    env.mock_all_auths();
    env.ledger().set_sequence_number(4242);
    let admin = Address::generate(&env);
    let alice = Address::generate(&env);
    let contract = env.register(wasm().as_slice(), (admin,));
    let by: u32 = 1;
    env.invoke_contract::<u32>(
        &contract,
        &Symbol::new(&env, "increment"),
        soroban_sdk::vec![&env, alice.to_val(), by.into()],
    );
    let id = ScAddress::from(&contract).to_string();
    let alice = ScAddress::from(&alice).to_string();
    (Ledger::from_snapshot(env.to_ledger_snapshot()), id, alice)
}

/// A valid contract address that nothing is deployed at.
fn absent_contract() -> String {
    use soroban_sdk::xdr::{ContractId, Hash, ScAddress};
    ScAddress::Contract(ContractId(Hash([7; 32]))).to_string()
}

fn deployed_config(id: &str, extra: &str, scenarios: &str) -> GaugeConfig {
    let text = format!(
        "[contract]\nwasm = \"counter.wasm\"\nsnapshot = \"snapshot.json\"\nid = \"{id}\"\n{extra}\n{scenarios}"
    );
    GaugeConfig::parse(&text, Path::new("gauge.toml")).unwrap()
}

#[test]
fn snapshot_reports_what_is_deployed() {
    let (ledger, id, _) = deployed_counter();
    assert_eq!(ledger.sequence(), 4242);
    let hash: [u8; 32] = Sha256::digest(wasm()).into();
    assert_eq!(ledger.deployed(&id).unwrap(), Some(Deployed::Wasm(hash)));
    assert_eq!(ledger.deployed(&absent_contract()).unwrap(), None);
    assert!(ledger.deployed("GAAAA").is_err());
}

#[test]
fn calls_a_deployed_contract_with_its_real_storage() {
    let (ledger, id, alice) = deployed_counter();
    let inc = format!(
        "[[scenario]]\nname = \"inc\"\nfn = \"increment\"\nargs = {{ user = \"{alice}\", by = 1 }}\n"
    );
    let on_snapshot = run_on(
        &deployed_config(&id, "", &inc),
        &wasm(),
        Some(&ledger),
        &RunOptions::default(),
    );
    let s = &on_snapshot.scenarios[0];
    assert_eq!(s.status, Status::Ok, "{:?}", s.error);
    assert_eq!(s.ledger, Some(4242));

    // The snapshot already holds alice's counter entry, with its real TTL,
    // so the call only updates it. On a fresh deploy the same call creates
    // the entry and pays rent for it. (Snapshot entries are preloaded into
    // host storage, so they are not mistaken for new ones and charged rent.)
    let fresh = run_one(
        "[[scenario]]\nname = \"inc\"\nfn = \"increment\"\nargs = { user = \"@alice\", by = 1 }\n",
    );
    assert_eq!(fresh.ledger, None);
    let (snap, fresh) = (s.resources.as_ref().unwrap(), fresh.resources.unwrap());
    assert!(
        snap.persistent_entry_rent_bumps < fresh.persistent_entry_rent_bumps,
        "{snap:?} vs {fresh:?}"
    );
}

#[test]
fn a_different_deployed_wasm_is_refused_unless_upgrading() {
    let (ledger, id, alice) = deployed_counter();
    let get =
        format!("[[scenario]]\nname = \"get\"\nfn = \"get\"\nargs = {{ user = \"{alice}\" }}\n");
    let mut other = wasm();
    other.extend_from_slice(&[0, 5, 4, b'n', b'o', b't', b'e']); // empty custom section "note": same code, new hash
    let r = run_on(
        &deployed_config(&id, "", &get),
        &other,
        Some(&ledger),
        &RunOptions::default(),
    );
    let error = r.scenarios[0].error.as_deref().unwrap();
    assert!(error.contains("upgrade = true"), "{error}");

    let r = run_on(
        &deployed_config(&id, "upgrade = true", &get),
        &other,
        Some(&ledger),
        &RunOptions::default(),
    );
    assert_eq!(
        r.scenarios[0].status,
        Status::Ok,
        "{:?}",
        r.scenarios[0].error
    );
}

#[test]
fn an_address_missing_from_the_snapshot_is_reported() {
    let (ledger, _, _) = deployed_counter();
    let missing = &absent_contract();
    let r = run_on(
        &deployed_config(missing, "", "[[scenario]]\nname = \"a\"\nfn = \"admin\"\n"),
        &wasm(),
        Some(&ledger),
        &RunOptions::default(),
    );
    let error = r.scenarios[0].error.as_deref().unwrap();
    assert!(
        error.contains("not in the snapshot (ledger 4242)"),
        "{error}"
    );
}

#[test]
fn a_new_contract_can_be_deployed_into_a_snapshot() {
    let (ledger, _, _) = deployed_counter();
    let r = run_on(
        &config("[[scenario]]\nname = \"inc\"\nfn = \"increment\"\nargs = { user = \"@alice\", by = 1 }\n"),
        &wasm(),
        Some(&ledger),
        &RunOptions::default(),
    );
    assert_eq!(
        r.scenarios[0].status,
        Status::Ok,
        "{:?}",
        r.scenarios[0].error
    );
    assert_eq!(r.scenarios[0].ledger, Some(4242));
}
