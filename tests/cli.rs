//! End-to-end tests: run the built binary against the committed fixture.

use std::path::{Path, PathBuf};
use std::process::Command;

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_soroban-gauge"))
}

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn fixture() -> PathBuf {
    root().join("fixtures/counter.wasm")
}

fn write_config(dir: &Path, scenarios: &str) -> PathBuf {
    let path = dir.join("gauge.toml");
    std::fs::write(
        &path,
        format!(
            "[contract]\nwasm = '{}'\nconstructor = {{ admin = \"@admin\" }}\n{scenarios}",
            fixture().display()
        ),
    )
    .unwrap();
    path
}

const INCREMENT: &str =
    "[[scenario]]\nname = \"increment\"\nfn = \"increment\"\nargs = { user = \"@alice\", by = 1 }\n";

#[test]
fn run_prints_a_table_and_writes_json() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = write_config(dir.path(), INCREMENT);
    let out = dir.path().join("report.json");
    let o = bin()
        .args(["run", "-c"])
        .arg(&cfg)
        .arg("-o")
        .arg(&out)
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let stdout = String::from_utf8(o.stdout).unwrap();
    assert!(stdout.contains("instructions"), "{stdout}");
    let report: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(out).unwrap()).unwrap();
    assert_eq!(report["scenarios"][0]["status"], "ok");
}

#[test]
fn example_config_runs_clean() {
    let o = bin()
        .args(["run", "-c"])
        .arg(root().join("examples/counter/gauge.toml"))
        .arg("--wasm")
        .arg(fixture())
        .output()
        .unwrap();
    assert!(
        o.status.success(),
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
}

#[test]
fn failing_scenario_exits_3() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = write_config(
        dir.path(),
        "[[scenario]]\nname = \"zero\"\nfn = \"increment\"\nargs = { user = \"@a\", by = 0 }\n",
    );
    let o = bin().args(["run", "-c"]).arg(&cfg).output().unwrap();
    assert_eq!(o.status.code(), Some(3));
}

#[test]
fn limit_violation_exits_1() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = write_config(
        dir.path(),
        &format!("{INCREMENT}[scenario.limits]\ninstructions = 10\n"),
    );
    let o = bin().args(["run", "-c"]).arg(&cfg).output().unwrap();
    assert_eq!(o.status.code(), Some(1));
}

#[test]
fn bad_config_exits_2() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = dir.path().join("gauge.toml");
    std::fs::write(&cfg, "not toml at all [").unwrap();
    let o = bin().args(["run", "-c"]).arg(&cfg).output().unwrap();
    assert_eq!(o.status.code(), Some(2));
}

#[test]
fn diff_fails_on_regression_and_passes_on_identical() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = write_config(dir.path(), INCREMENT);
    let base = dir.path().join("base.json");
    assert!(bin()
        .args(["run", "-c"])
        .arg(&cfg)
        .arg("-o")
        .arg(&base)
        .output()
        .unwrap()
        .status
        .success());

    let same = bin().arg("diff").arg(&base).arg(&base).output().unwrap();
    assert!(same.status.success());
    assert!(String::from_utf8_lossy(&same.stdout).contains("No changes."));

    // Make the head 50% more expensive.
    let mut v: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&base).unwrap()).unwrap();
    let insns = v["scenarios"][0]["resources"]["instructions"]
        .as_i64()
        .unwrap();
    v["scenarios"][0]["resources"]["instructions"] = (insns * 3 / 2).into();
    let head = dir.path().join("head.json");
    std::fs::write(&head, v.to_string()).unwrap();

    let o = bin()
        .arg("diff")
        .arg(&base)
        .arg(&head)
        .args(["-f", "markdown"])
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&o.stdout).contains("over budget"));

    let lenient = bin()
        .arg("diff")
        .arg(&base)
        .arg(&head)
        .args(["--max-increase", "60"])
        .output()
        .unwrap();
    assert!(lenient.status.success());
}

/// Runs INCREMENT into `base.json`, then writes `head.json` from it after
/// `edit`. Returns both paths.
fn base_and_head(dir: &Path, edit: impl FnOnce(&mut serde_json::Value)) -> (PathBuf, PathBuf) {
    let cfg = write_config(dir, INCREMENT);
    let base = dir.join("base.json");
    assert!(bin()
        .args(["run", "-c"])
        .arg(&cfg)
        .arg("-o")
        .arg(&base)
        .output()
        .unwrap()
        .status
        .success());
    let mut v: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&base).unwrap()).unwrap();
    edit(&mut v);
    let head = dir.join("head.json");
    std::fs::write(&head, v.to_string()).unwrap();
    (base, head)
}

#[test]
fn only_regressions_hides_rows_within_budget() {
    let dir = tempfile::tempdir().unwrap();
    let (base, head) = base_and_head(dir.path(), |v| {
        let r = &mut v["scenarios"][0]["resources"];
        r["instructions"] = (r["instructions"].as_i64().unwrap() * 2).into();
        r["mem_bytes"] = (r["mem_bytes"].as_i64().unwrap() + 1).into();
    });
    let diff = |extra: &[&str]| {
        let o = bin()
            .arg("diff")
            .arg(&base)
            .arg(&head)
            .args(extra)
            .output()
            .unwrap();
        assert_eq!(o.status.code(), Some(1));
        String::from_utf8(o.stdout).unwrap()
    };
    let all = diff(&[]);
    assert!(all.contains("mem_bytes"), "{all}");
    let only = diff(&["--only-regressions"]);
    assert!(only.contains("instructions"), "{only}");
    assert!(!only.contains("mem_bytes"), "{only}");
    assert!(only.ends_with("1 metric(s) over budget.\n"), "{only}");
}

#[test]
fn removed_scenario_fails_only_with_fail_on_removed() {
    let dir = tempfile::tempdir().unwrap();
    let (base, head) = base_and_head(dir.path(), |v| {
        v["scenarios"][0]["name"] = "renamed".into();
    });
    let lenient = bin().arg("diff").arg(&base).arg(&head).output().unwrap();
    assert!(lenient.status.success());

    let strict = bin()
        .arg("diff")
        .arg(&base)
        .arg(&head)
        .arg("--fail-on-removed")
        .output()
        .unwrap();
    assert_eq!(strict.status.code(), Some(1));
    let out = String::from_utf8_lossy(&strict.stdout);
    assert!(out.contains("scenario removed: increment"), "{out}");
}

#[test]
fn list_shows_signatures() {
    let o = bin().arg("list").arg(fixture()).output().unwrap();
    let out = String::from_utf8(o.stdout).unwrap();
    assert!(out.contains("constructor(admin: Address)"), "{out}");
    assert!(
        out.contains("increment(user: Address, by: u32) -> Result<u32, Error>"),
        "{out}"
    );
    assert!(out.contains("Adds `by` to `user`'s counter"), "{out}");
}

#[test]
fn list_json_and_no_docs() {
    let o = bin()
        .args(["list", "--json"])
        .arg(fixture())
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let out: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    assert!(out["functions"]
        .as_array()
        .unwrap()
        .iter()
        .any(|f| f["name"] == "increment"));

    let o = bin()
        .args(["list", "--no-docs"])
        .arg(fixture())
        .output()
        .unwrap();
    let out = String::from_utf8(o.stdout).unwrap();
    assert!(!out.contains("Adds `by`"), "{out}");
}

#[test]
fn init_writes_a_config_that_runs() {
    let dir = tempfile::tempdir().unwrap();
    let wasm = dir.path().join("counter.wasm");
    std::fs::copy(fixture(), &wasm).unwrap();
    let cfg = dir.path().join("gauge.toml");
    assert!(bin()
        .arg("init")
        .arg(&wasm)
        .arg("-o")
        .arg(&cfg)
        .output()
        .unwrap()
        .status
        .success());
    let text = std::fs::read_to_string(&cfg).unwrap();
    assert!(text.contains("wasm = \"counter.wasm\""), "{text}");
    let o = bin().args(["run", "-c"]).arg(&cfg).output().unwrap();
    assert!(
        o.status.success(),
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );

    // Refuses to overwrite without --force.
    let again = bin()
        .arg("init")
        .arg(&wasm)
        .arg("-o")
        .arg(&cfg)
        .output()
        .unwrap();
    assert_eq!(again.status.code(), Some(2));
}

#[test]
fn init_resolves_wasm_from_another_directory() {
    // `init target/x.wasm -o conf/gauge.toml` must write a path that works
    // relative to conf/, not to the directory init was run from.
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("target")).unwrap();
    std::fs::create_dir_all(dir.path().join("conf")).unwrap();
    std::fs::copy(fixture(), dir.path().join("target/counter.wasm")).unwrap();
    let o = bin()
        .current_dir(dir.path())
        .args(["init", "target/counter.wasm", "-o", "conf/gauge.toml"])
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let text = std::fs::read_to_string(dir.path().join("conf/gauge.toml")).unwrap();
    assert!(text.contains("wasm = \"../target/counter.wasm\""), "{text}");
    let o = bin()
        .current_dir(dir.path())
        .args(["run", "-c", "conf/gauge.toml"])
        .output()
        .unwrap();
    assert!(
        o.status.success(),
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
}

#[test]
fn write_errors_say_writing() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = write_config(dir.path(), INCREMENT);
    let o = bin()
        .args(["run", "-c"])
        .arg(&cfg)
        .arg("-o")
        .arg(dir.path().join("missing-dir/report.json"))
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(2));
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(err.contains("writing"), "{err}");
}

#[test]
fn max_increase_must_be_finite() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = write_config(dir.path(), INCREMENT);
    let base = dir.path().join("base.json");
    assert!(bin()
        .args(["run", "-c"])
        .arg(&cfg)
        .arg("-o")
        .arg(&base)
        .output()
        .unwrap()
        .status
        .success());
    let o = bin()
        .arg("diff")
        .arg(&base)
        .arg(&base)
        .args(["--max-increase", "NaN"])
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&o.stderr).contains("finite"));
}

#[test]
fn version_names_the_sdk_and_report_format() {
    let o = bin().arg("--version").output().unwrap();
    assert!(o.status.success());
    let out = String::from_utf8(o.stdout).unwrap();
    let want = format!(
        "soroban-gauge {} (soroban-sdk 29.0.1, report format 1)",
        env!("CARGO_PKG_VERSION")
    );
    assert!(out.contains(&want), "{out}");
}

#[test]
fn run_finds_gauge_toml_in_a_parent_directory() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join(".git")).unwrap();
    std::fs::create_dir_all(dir.path().join("src/nested")).unwrap();
    write_config(dir.path(), INCREMENT);
    let o = bin()
        .current_dir(dir.path().join("src/nested"))
        .arg("run")
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
}

#[test]
fn run_without_any_gauge_toml_exits_2() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join(".git")).unwrap();
    let o = bin().current_dir(dir.path()).arg("run").output().unwrap();
    assert_eq!(o.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&o.stderr).contains("no gauge.toml"));
}

#[test]
fn run_measures_several_contracts_from_one_file() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::copy(fixture(), dir.path().join("a.wasm")).unwrap();
    std::fs::copy(fixture(), dir.path().join("b.wasm")).unwrap();
    let cfg = dir.path().join("gauge.toml");
    let ctor = "constructor = { admin = \"@admin\" }";
    std::fs::write(
        &cfg,
        format!(
            "[[contract]]\nname = \"a\"\nwasm = \"a.wasm\"\n{ctor}\n\
             [[contract]]\nname = \"b\"\nwasm = \"b.wasm\"\n{ctor}\n\
             [[scenario]]\nname = \"b-get\"\ncontract = \"b\"\nfn = \"get\"\nargs = {{ user = \"@x\" }}\n\
             [[scenario]]\nname = \"a-inc\"\ncontract = \"a\"\nfn = \"increment\"\nargs = {{ user = \"@x\", by = 1 }}\n"
        ),
    )
    .unwrap();
    let out = dir.path().join("report.json");
    let o = bin()
        .args(["run", "-c"])
        .arg(&cfg)
        .arg("-o")
        .arg(&out)
        .output()
        .unwrap();
    assert!(
        o.status.success(),
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    let report: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(out).unwrap()).unwrap();
    let s = report["scenarios"].as_array().unwrap();
    assert_eq!(s.len(), 2);
    // gauge.toml order, each tagged with its contract.
    assert_eq!(s[0]["name"], "b-get");
    assert_eq!(s[0]["contract"], "b");
    assert_eq!(s[1]["contract"], "a");

    // --wasm is ambiguous with several contracts.
    let o = bin()
        .args(["run", "-c"])
        .arg(&cfg)
        .arg("--wasm")
        .arg(fixture())
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(2));
}

#[test]
fn check_passes_on_the_example() {
    let o = bin()
        .args(["check", "-c"])
        .arg(root().join("examples/counter/gauge.toml"))
        .arg("--wasm")
        .arg(fixture())
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(String::from_utf8_lossy(&o.stdout).contains("ok"));
}

#[test]
fn check_lists_every_problem_and_exits_2() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = write_config(
        dir.path(),
        &format!(
            "{INCREMENT}\
             [[scenario]]\nname = \"bad-type\"\nfn = \"increment\"\nargs = {{ user = \"@a\", by = \"lots\" }}\n\
             [[scenario]]\nname = \"bad-name\"\nfn = \"increment\"\nargs = {{ usr = \"@a\", by = 1 }}\n"
        ),
    );
    let o = bin().args(["check", "-c"]).arg(&cfg).output().unwrap();
    assert_eq!(o.status.code(), Some(2));
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(err.contains("2 problem(s)"), "{err}");
    assert!(err.contains("scenario `bad-type`"), "{err}");
    assert!(err.contains("scenario `bad-name`"), "{err}");
    assert!(!err.contains("scenario `increment`"), "{err}");
}

#[test]
fn check_names_the_contract_when_there_are_several() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::copy(fixture(), dir.path().join("a.wasm")).unwrap();
    std::fs::copy(fixture(), dir.path().join("b.wasm")).unwrap();
    let cfg = dir.path().join("gauge.toml");
    let ctor = "constructor = { admin = \"@admin\" }";
    std::fs::write(
        &cfg,
        format!(
            "[[contract]]\nname = \"a\"\nwasm = \"a.wasm\"\n{ctor}\n\
             [[contract]]\nname = \"b\"\nwasm = \"b.wasm\"\n{ctor}\n\
             [[scenario]]\nname = \"a-ok\"\ncontract = \"a\"\nfn = \"get\"\nargs = {{ user = \"@x\" }}\n\
             [[scenario]]\nname = \"b-bad\"\ncontract = \"b\"\nfn = \"nope\"\n"
        ),
    )
    .unwrap();
    let o = bin().args(["check", "-c"]).arg(&cfg).output().unwrap();
    assert_eq!(o.status.code(), Some(2));
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(err.contains("1 problem(s)"), "{err}");
    assert!(err.contains("contract `b`: scenario `b-bad`"), "{err}");
}

#[test]
fn quiet_run_prints_nothing_and_quiet_diff_only_the_summary() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = write_config(dir.path(), INCREMENT);
    let base = dir.path().join("base.json");
    let o = bin()
        .args(["run", "-q", "-c"])
        .arg(&cfg)
        .arg("-o")
        .arg(&base)
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(
        o.stdout.is_empty(),
        "{}",
        String::from_utf8_lossy(&o.stdout)
    );
    assert!(
        o.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    // -o is still written.
    assert!(base.exists());

    let mut v: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&base).unwrap()).unwrap();
    let insns = v["scenarios"][0]["resources"]["instructions"]
        .as_i64()
        .unwrap();
    v["scenarios"][0]["resources"]["instructions"] = (insns * 2).into();
    let head = dir.path().join("head.json");
    std::fs::write(&head, v.to_string()).unwrap();

    // The flag is global, so it also works before the subcommand.
    let o = bin()
        .args(["--quiet", "diff"])
        .arg(&base)
        .arg(&head)
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(1));
    assert_eq!(
        String::from_utf8_lossy(&o.stdout).trim(),
        "1 metric(s) over budget."
    );
}

#[test]
fn quiet_run_still_reports_errors() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = write_config(
        dir.path(),
        "[[scenario]]\nname = \"zero\"\nfn = \"increment\"\nargs = { user = \"@a\", by = 0 }\n",
    );
    let o = bin().args(["run", "-q", "-c"]).arg(&cfg).output().unwrap();
    assert_eq!(o.status.code(), Some(3));
    assert!(o.stdout.is_empty());
    assert!(String::from_utf8_lossy(&o.stderr).contains("1 of 1 scenario(s) failed"));
}

#[test]
fn completions_for_every_shell() {
    for shell in ["bash", "zsh", "fish", "powershell", "elvish"] {
        let o = bin().args(["completions", shell]).output().unwrap();
        assert!(o.status.success(), "{shell}");
        let script = String::from_utf8(o.stdout).unwrap();
        assert!(script.contains("soroban-gauge"), "{shell}: {script}");
        assert!(script.contains("diff"), "{shell}: subcommands missing");
    }
    let o = bin().args(["completions", "tcsh"]).output().unwrap();
    assert_eq!(o.status.code(), Some(2));
}

#[test]
fn missing_wasm_suggests_building_it() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = dir.path().join("gauge.toml");
    std::fs::write(
        &cfg,
        format!("[contract]\nwasm = \"target/missing.wasm\"\n{INCREMENT}"),
    )
    .unwrap();
    let o = bin().args(["run", "-c"]).arg(&cfg).output().unwrap();
    assert_eq!(o.status.code(), Some(2));
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(err.contains("missing.wasm"), "{err}");
    assert!(
        err.contains("build it first with `stellar contract build`, or pass --wasm"),
        "{err}"
    );

    let o = bin()
        .arg("list")
        .arg(dir.path().join("nope.wasm"))
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(2));
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(err.contains("stellar contract build"), "{err}");
    assert!(!err.contains("--wasm"), "{err}");
}

#[test]
fn other_wasm_read_errors_get_no_build_hint() {
    // A directory exists but cannot be read as a file.
    let dir = tempfile::tempdir().unwrap();
    let o = bin().arg("list").arg(dir.path()).output().unwrap();
    assert_eq!(o.status.code(), Some(2));
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(!err.contains("stellar contract build"), "{err}");
}
