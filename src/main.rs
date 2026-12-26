//! soroban-gauge: resource and fee budgets for Soroban contracts.
//!
//! Thin command layer. Each subcommand parses flags, calls one crate and
//! maps errors to exit codes (`docs/exit-codes.md`). Logic belongs in the
//! crates, not here.

use std::path::{Component, Path, PathBuf};
use std::process::ExitCode;

use clap::{CommandFactory, Parser, Subcommand};
use soroban_gauge_core::config::DEFAULT_CONFIG_FILE;
use soroban_gauge_core::{GaugeConfig, GaugeError, Report, Result};
use soroban_gauge_report::Format;
use soroban_gauge_runner::RunOptions;
use soroban_gauge_spec::ContractSpec;

#[derive(Parser)]
#[command(
    name = "soroban-gauge",
    version,
    long_version = long_version(),
    about = "Measure what every Soroban contract function costs, and fail CI when it grows",
    long_about = None
)]
struct Cli {
    /// Print only errors and the final summary line (`run`: nothing on
    /// success). Files written with `-o` are unaffected.
    #[arg(short, long, global = true)]
    quiet: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Measure every scenario in gauge.toml
    Run {
        /// Config file [default: gauge.toml in this or the nearest parent directory]
        #[arg(short, long)]
        config: Option<PathBuf>,
        /// Use this wasm instead of the one in gauge.toml
        #[arg(long)]
        wasm: Option<PathBuf>,
        /// Output format: table, markdown or json
        #[arg(short, long, default_value = "table")]
        format: Format,
        /// Also write the JSON report to this file (for `diff` later)
        #[arg(short, long)]
        out: Option<PathBuf>,
        /// Only run scenarios whose name contains this text
        #[arg(long)]
        filter: Option<String>,
        /// Do not enforce mainnet per-transaction resource limits
        #[arg(long)]
        no_network_limits: bool,
    },
    /// Compare two JSON reports and fail if a metric grew past the budget
    Diff {
        /// Baseline report (e.g. from the main branch)
        base: PathBuf,
        /// New report
        head: PathBuf,
        /// Read [budget] from this config file
        #[arg(short, long)]
        config: Option<PathBuf>,
        /// Override the default allowed increase, in percent
        #[arg(long)]
        max_increase: Option<f64>,
        /// Output format: table, markdown or json
        #[arg(short, long, default_value = "table")]
        format: Format,
        /// List only over-budget metrics; the summary and notes are unchanged
        #[arg(long)]
        only_regressions: bool,
        /// Also fail (exit 1) when a baseline scenario is missing from the new report
        #[arg(long)]
        fail_on_removed: bool,
    },
    /// Check gauge.toml against the contract spec without running anything
    Check {
        /// Config file
        #[arg(short, long, default_value = DEFAULT_CONFIG_FILE)]
        config: PathBuf,
        /// Use this wasm instead of the one in gauge.toml
        #[arg(long)]
        wasm: Option<PathBuf>,
    },
    /// List the functions a contract exports, with parameter types
    List {
        /// Contract wasm
        wasm: PathBuf,
        /// Print the contract interface as JSON
        #[arg(long)]
        json: bool,
        /// Hide function documentation in human-readable output
        #[arg(long)]
        no_docs: bool,
    },
    /// Write a starter gauge.toml with one scenario per function
    Init {
        /// Contract wasm
        wasm: PathBuf,
        /// Where to write the config
        #[arg(short, long, default_value = DEFAULT_CONFIG_FILE)]
        out: PathBuf,
        /// Overwrite an existing file
        #[arg(long)]
        force: bool,
    },
    /// Print a shell completion script (bash, zsh, fish, powershell, elvish)
    Completions {
        /// Shell to generate the script for
        shell: clap_complete::Shell,
    },
}

/// `--version` text: the gauge version plus the two versions that decide
/// what its numbers mean, the soroban-sdk cost model and the report format.
fn long_version() -> &'static str {
    static TEXT: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    TEXT.get_or_init(|| {
        format!(
            "{} (soroban-sdk {}, report format {})",
            env!("CARGO_PKG_VERSION"),
            soroban_gauge_runner::SDK_VERSION,
            soroban_gauge_core::REPORT_FORMAT_VERSION
        )
    })
}

/// Reads a contract wasm. When the file does not exist, adds a
/// second line saying how to build it, since that is the usual reason.
/// `flag_hint` names the option that points elsewhere, if the command has one.
fn read_wasm(path: &Path, flag_hint: bool) -> Result<Vec<u8>> {
    std::fs::read(path).map_err(|source| {
        let source = if source.kind() == std::io::ErrorKind::NotFound {
            let alt = if flag_hint { ", or pass --wasm" } else { "" };
            std::io::Error::new(
                source.kind(),
                format!("{source}\nbuild it first with `stellar contract build`{alt}"),
            )
        } else {
            source
        };
        GaugeError::Io {
            path: path.to_path_buf(),
            source,
        }
    })
}

fn write(path: &Path, text: &str) -> Result<()> {
    std::fs::write(path, text).map_err(|source| GaugeError::Write {
        path: path.to_path_buf(),
        source,
    })
}

fn run(cli: Cli) -> Result<()> {
    match cli.command {
        Command::Run {
            config,
            wasm,
            format,
            out,
            filter,
            no_network_limits,
        } => {
            let config = match config {
                Some(c) => c,
                None => {
                    let cwd = std::env::current_dir().map_err(|source| GaugeError::Io {
                        path: ".".into(),
                        source,
                    })?;
                    soroban_gauge_core::config::find_config(&cwd)?
                }
            };
            let cfg = GaugeConfig::load(&config)?;
            if wasm.is_some() && cfg.contracts.len() > 1 {
                return Err(GaugeError::Config {
                    path: "--wasm".into(),
                    message: format!(
                        "{} has {} contracts; --wasm only works with one",
                        config.display(),
                        cfg.contracts.len()
                    ),
                });
            }
            let opts = RunOptions {
                filter,
                no_network_limits,
            };
            let mut report: Option<Report> = None;
            for i in 0..cfg.contracts.len() {
                let part = cfg.for_contract(i);
                let wasm_path = match &wasm {
                    Some(w) => w.clone(),
                    None => part.wasm_path(&config),
                };
                let ledger = match part.contract().snapshot_path(&config) {
                    Some(path) => Some(soroban_gauge_runner::Ledger::read(&path).map_err(
                        |message| GaugeError::Config {
                            path: config.clone(),
                            message,
                        },
                    )?),
                    None => None,
                };
                let mut r = soroban_gauge_runner::run_on(
                    &part,
                    &read_wasm(&wasm_path, true)?,
                    ledger.as_ref(),
                    &opts,
                );
                if cfg.contracts.len() > 1 {
                    for s in &mut r.scenarios {
                        s.contract = part.contract().name.clone();
                    }
                }
                match &mut report {
                    None => report = Some(r),
                    Some(all) => all.scenarios.extend(r.scenarios),
                }
            }
            let mut report = report.expect("a config always has a contract");
            // Report scenarios in gauge.toml order, not grouped by contract.
            let order = |name: &str| cfg.scenarios.iter().position(|s| s.name == name);
            report.scenarios.sort_by_key(|s| order(&s.name));
            if !cli.quiet {
                print!("{}", soroban_gauge_report::render(&report, format));
            }
            if let Some(out) = out {
                write(&out, &soroban_gauge_report::render(&report, Format::Json))?;
            }
            if report.failed() > 0 {
                return Err(GaugeError::ScenarioFailed {
                    failed: report.failed(),
                    total: report.scenarios.len(),
                });
            }
            if report.limit_violations() > 0 {
                return Err(GaugeError::BudgetExceeded(report.limit_violations()));
            }
            Ok(())
        }
        Command::Diff {
            base,
            head,
            config,
            max_increase,
            format,
            only_regressions,
            fail_on_removed,
        } => {
            let mut budget = match config {
                Some(c) => GaugeConfig::load(&c)?.budget,
                None => Default::default(),
            };
            if let Some(pct) = max_increase {
                budget.max_increase_pct = pct;
                budget.validate().map_err(|message| GaugeError::Config {
                    path: "--max-increase".into(),
                    message,
                })?;
            }
            let diff =
                soroban_gauge_diff::compare(&Report::load(&base)?, &Report::load(&head)?, &budget);
            if cli.quiet {
                println!("{}", soroban_gauge_diff::summary(&diff));
            } else {
                let options = soroban_gauge_diff::RenderOptions { only_regressions };
                print!(
                    "{}",
                    soroban_gauge_diff::render_with(&diff, format, options)
                );
            }
            match diff.failures(fail_on_removed) {
                0 => Ok(()),
                n => Err(GaugeError::BudgetExceeded(n)),
            }
        }
        Command::Check { config, wasm } => {
            let cfg = GaugeConfig::load(&config)?;
            if wasm.is_some() && cfg.contracts.len() > 1 {
                return Err(GaugeError::Config {
                    path: "--wasm".into(),
                    message: format!(
                        "{} has {} contracts; --wasm only works with one",
                        config.display(),
                        cfg.contracts.len()
                    ),
                });
            }
            let mut problems = Vec::new();
            for i in 0..cfg.contracts.len() {
                let part = cfg.for_contract(i);
                let wasm_path = match &wasm {
                    Some(w) => w.clone(),
                    None => part.wasm_path(&config),
                };
                let spec = ContractSpec::from_wasm(&read_wasm(&wasm_path, true)?)?;
                let found = check(&part, &spec);
                match (&part.contract().name, cfg.contracts.len()) {
                    (Some(name), n) if n > 1 => problems
                        .extend(found.into_iter().map(|p| format!("contract `{name}`: {p}"))),
                    _ => problems.extend(found),
                }
            }
            if problems.is_empty() {
                println!(
                    "{}: ok ({} scenario(s))",
                    config.display(),
                    cfg.scenarios.len()
                );
                return Ok(());
            }
            Err(GaugeError::Config {
                path: config,
                message: format!(
                    "{} problem(s):\n{}",
                    problems.len(),
                    problems
                        .iter()
                        .map(|p| format!("  - {p}"))
                        .collect::<Vec<_>>()
                        .join("\n")
                ),
            })
        }
        Command::List {
            wasm,
            json,
            no_docs,
        } => {
            let spec = ContractSpec::from_wasm(&read_wasm(&wasm, false)?)?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "constructor": spec.constructor(),
                        "functions": spec.functions(),
                    }))
                    .expect("contract interface serializes")
                );
                return Ok(());
            }
            if let Some(c) = spec.constructor() {
                println!("constructor({})", params(&c));
                if !no_docs {
                    if let Some(line) = c
                        .doc
                        .lines()
                        .next()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        println!("  {line}");
                    }
                }
            }
            for f in spec.functions() {
                match &f.returns {
                    Some(r) => println!("{}({}) -> {r}", f.name, params(&f)),
                    None => println!("{}({})", f.name, params(&f)),
                }
                if !no_docs {
                    if let Some(line) = f
                        .doc
                        .lines()
                        .next()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        println!("  {line}");
                    }
                }
            }
            Ok(())
        }
        Command::Completions { shell } => {
            clap_complete::generate(
                shell,
                &mut Cli::command(),
                "soroban-gauge",
                &mut std::io::stdout(),
            );
            Ok(())
        }
        Command::Init { wasm, out, force } => {
            if out.exists() && !force {
                return Err(GaugeError::Config {
                    path: out,
                    message: "already exists (use --force to overwrite)".into(),
                });
            }
            let spec = ContractSpec::from_wasm(&read_wasm(&wasm, false)?)?;
            // gauge.toml resolves `wasm` relative to its own directory, so
            // store the path relative to where the config is written.
            let rel = relative_to(&wasm, out.parent().unwrap_or(Path::new("")))?;
            write(
                &out,
                &soroban_gauge_spec::skeleton_config(&spec, &rel.to_string_lossy()),
            )?;
            eprintln!(
                "wrote {} with {} scenario(s); edit the arguments, then run `soroban-gauge run -c {}`",
                out.display(),
                spec.functions().len(),
                out.display()
            );
            Ok(())
        }
    }
}

/// Every argument problem in `cfg` (a single-contract slice from
/// `GaugeConfig::for_contract`): the constructor, each setup step and each
/// scenario call, converted against `spec` with placeholder addresses.
/// Unlike `run`, it keeps going after the first problem.
fn check(cfg: &GaugeConfig, spec: &ContractSpec) -> Vec<String> {
    let mut problems = Vec::new();
    let mut any = soroban_gauge_spec::AnyAddress;
    // A contract already deployed at `id` in a snapshot is not constructed.
    let deployed = cfg.contract().id.is_some();
    match spec.constructor() {
        Some(_) if deployed => {}
        Some(_) => {
            if let Err(e) = spec.args(
                soroban_gauge_spec::CONSTRUCTOR,
                cfg.contract().constructor.as_ref(),
                &mut any,
            ) {
                problems.push(format!("constructor: {e}"));
            }
        }
        None if cfg.contract().constructor.is_some() => {
            problems.push("constructor args are set but the contract has no constructor".into())
        }
        None => {}
    }
    for s in &cfg.scenarios {
        for (i, step) in s.setup.iter().enumerate() {
            if let Err(e) = spec.args(&step.function, step.args.as_ref(), &mut any) {
                problems.push(format!(
                    "scenario `{}`: setup step {} (`{}`): {e}",
                    s.name,
                    i + 1,
                    step.function
                ));
            }
        }
        if let Err(e) = spec.args(&s.function, s.args.as_ref(), &mut any) {
            problems.push(format!("scenario `{}`: {e}", s.name));
        }
    }
    problems
}

/// Absolute, lexically normalised form of `p` (`.` and `..` resolved
/// without touching the filesystem, so the files need not exist).
fn normalised(p: &Path) -> Result<PathBuf> {
    let p = if p.as_os_str().is_empty() {
        Path::new(".")
    } else {
        p
    };
    let abs = std::path::absolute(p).map_err(|source| GaugeError::Io {
        path: p.to_path_buf(),
        source,
    })?;
    let mut out = PathBuf::new();
    for c in abs.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    Ok(out)
}

/// `target` relative to the directory `base`, using `..` where needed.
/// Falls back to the absolute path when no relative one exists (different
/// Windows drives).
fn relative_to(target: &Path, base: &Path) -> Result<PathBuf> {
    let (t, b) = (normalised(target)?, normalised(base)?);
    let tc: Vec<_> = t.components().collect();
    let bc: Vec<_> = b.components().collect();
    if tc.first() != bc.first() {
        return Ok(t);
    }
    let common = tc.iter().zip(&bc).take_while(|(x, y)| x == y).count();
    let mut rel = PathBuf::new();
    for _ in common..bc.len() {
        rel.push("..");
    }
    for c in &tc[common..] {
        rel.push(c.as_os_str());
    }
    Ok(rel)
}

fn params(f: &soroban_gauge_spec::Function) -> String {
    f.params
        .iter()
        .map(|p| format!("{}: {}", p.name, p.type_name))
        .collect::<Vec<_>>()
        .join(", ")
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(e.exit_code() as u8)
        }
    }
}
