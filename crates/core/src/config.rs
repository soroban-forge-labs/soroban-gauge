//! `gauge.toml`: which contract to load and which calls to measure.
//!
//! The full reference is `docs/gauge-toml.md`. A minimal file:
//!
//! ```toml
//! [contract]
//! wasm = "target/wasm32v1-none/release/counter.wasm"
//! constructor = { admin = "@admin" }
//!
//! [[scenario]]
//! name = "increment"
//! fn = "increment"
//! args = { user = "@alice", by = 1 }
//! ```
//!
//! Several contracts can be measured from one file with `[[contract]]`
//! entries that each have a `name`, and a `contract = "name"` key on every
//! scenario.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::{GaugeError, Result};

/// Default file name looked up when `--config` is not given.
pub const DEFAULT_CONFIG_FILE: &str = "gauge.toml";

/// Finds [`DEFAULT_CONFIG_FILE`] in `start` or the nearest parent directory
/// that has one. The search stops at the filesystem root, or after checking
/// a directory that contains `.git`, so it never leaves the repository.
pub fn find_config(start: &Path) -> Result<PathBuf> {
    for dir in start.ancestors() {
        let candidate = dir.join(DEFAULT_CONFIG_FILE);
        if candidate.is_file() {
            return Ok(candidate);
        }
        if dir.join(".git").exists() {
            break;
        }
    }
    Err(GaugeError::Config {
        path: start.join(DEFAULT_CONFIG_FILE),
        message: format!(
            "no {DEFAULT_CONFIG_FILE} here or in any parent directory up to the repository root (pass one with --config)"
        ),
    })
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GaugeConfig {
    /// The contracts to measure: one `[contract]` table, or several
    /// `[[contract]]` entries with names. Never empty after parsing.
    #[serde(rename = "contract", deserialize_with = "one_or_many")]
    #[schemars(schema_with = "one_or_many_schema")]
    pub contracts: Vec<ContractConfig>,
    /// Default regression budget applied by `diff`.
    #[serde(default)]
    pub budget: Budget,
    #[serde(default, rename = "scenario")]
    pub scenarios: Vec<Scenario>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ContractConfig {
    /// Required when the file has more than one contract; scenarios refer to
    /// their contract by this name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Path to the contract wasm, relative to the config file.
    pub wasm: PathBuf,
    /// Constructor arguments, by parameter name (or positionally as an array).
    #[serde(default)]
    #[schemars(with = "Option<serde_json::Value>")]
    pub constructor: Option<toml::Value>,
    /// Ledger snapshot to start every scenario from, as written by
    /// `stellar snapshot create`. Relative to the config file. Without it,
    /// scenarios start from an empty ledger.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot: Option<PathBuf>,
    /// Address (`C...`) of a contract that is already deployed in
    /// `snapshot`. Scenarios call it, with its real storage, instead of
    /// deploying `wasm` fresh. Requires `snapshot`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// With `id`: swap the deployed contract's code for `wasm` before each
    /// scenario, keeping its storage, to measure an upgrade against real
    /// state. Without it, `wasm` must be the code that is deployed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub upgrade: bool,
}

/// How much a metric may grow between a baseline and a new report before
/// `diff` fails. Percentages are of the baseline value.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Budget {
    /// Applies to every metric without its own entry in `metrics`.
    #[serde(default = "Budget::default_max_increase_pct")]
    pub max_increase_pct: f64,
    /// Per-metric overrides, keyed by metric name (see `Resources::METRICS`).
    #[serde(default)]
    pub metrics: BTreeMap<String, f64>,
}

impl Budget {
    fn default_max_increase_pct() -> f64 {
        5.0
    }

    /// Checks every percentage is finite and non-negative and every metric
    /// name is known. Shared by gauge.toml loading and `--max-increase`.
    pub fn validate(&self) -> std::result::Result<(), String> {
        let check = |what: &str, pct: f64| {
            if !pct.is_finite() {
                Err(format!("{what} must be a finite number, got {pct}"))
            } else if pct < 0.0 {
                Err(format!("{what} must not be negative"))
            } else {
                Ok(())
            }
        };
        check("budget.max_increase_pct", self.max_increase_pct)?;
        for (metric, pct) in &self.metrics {
            if !crate::report::Resources::METRICS.contains(&metric.as_str())
                && metric != "fee_total"
            {
                return Err(format!("unknown budget metric `{metric}`"));
            }
            check(&format!("budget for `{metric}`"), *pct)?;
        }
        Ok(())
    }

    /// Allowed increase for `metric`, in percent.
    pub fn allowed_pct(&self, metric: &str) -> f64 {
        self.metrics
            .get(metric)
            .copied()
            .unwrap_or(self.max_increase_pct)
    }
}

impl Default for Budget {
    fn default() -> Self {
        Self {
            max_increase_pct: Self::default_max_increase_pct(),
            metrics: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Scenario {
    /// Unique name; it is the key `diff` matches reports on.
    pub name: String,
    /// Function to measure.
    #[serde(rename = "fn")]
    pub function: String,
    /// Name of the `[[contract]]` this scenario calls. Optional when the
    /// file has only one contract.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contract: Option<String>,
    /// Arguments, by parameter name (table) or positionally (array).
    #[serde(default)]
    #[schemars(with = "Option<serde_json::Value>")]
    pub args: Option<toml::Value>,
    /// Calls made before the measured one, in order. They are not measured.
    #[serde(default)]
    pub setup: Vec<Step>,
    /// Absolute ceilings checked by `run`.
    #[serde(default)]
    pub limits: Limits,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Step {
    #[serde(rename = "fn")]
    pub function: String,
    #[serde(default)]
    #[schemars(with = "Option<serde_json::Value>")]
    pub args: Option<toml::Value>,
}

/// Absolute per-scenario ceilings. Any metric left out is unchecked.
#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Limits {
    pub instructions: Option<i64>,
    pub mem_bytes: Option<i64>,
    pub write_bytes: Option<u32>,
    pub fee_total: Option<i64>,
}

/// JSON Schema for gauge.toml, derived from the config types. The committed
/// copy is `docs/gauge.schema.json`; a test fails when it is out of date.
pub fn json_schema() -> serde_json::Value {
    let mut schema = serde_json::to_value(schemars::schema_for!(GaugeConfig))
        .expect("a schema always serialises");
    schema["title"] = "gauge.toml".into();
    schema["$id"] =
        "https://raw.githubusercontent.com/soroban-forge-labs/soroban-gauge/main/docs/gauge.schema.json"
            .into();
    schema
}

/// Schema for `contract`: one table, or a non-empty array of tables, to
/// match what [`one_or_many`] accepts.
fn one_or_many_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
    let one = generator.subschema_for::<ContractConfig>();
    schemars::json_schema!({
        "description": "The contract to measure (`[contract]`), or several named contracts (`[[contract]]`).",
        "anyOf": [
            one.clone(),
            { "type": "array", "items": one, "minItems": 1 }
        ]
    })
}

/// Accepts `[contract]` (one table) or `[[contract]]` (an array of tables).
fn one_or_many<'de, D>(d: D) -> std::result::Result<Vec<ContractConfig>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    use serde::de::Error;
    // Going through a Value keeps the real error (unknown key, wrong type)
    // instead of the "did not match any variant" an untagged enum gives.
    match toml::Value::deserialize(d)? {
        v @ toml::Value::Array(_) => {
            Vec::<ContractConfig>::deserialize(v).map_err(D::Error::custom)
        }
        v => ContractConfig::deserialize(v)
            .map(|c| vec![c])
            .map_err(D::Error::custom),
    }
}

impl ContractConfig {
    /// The wasm path resolved against the directory holding `config_path`.
    pub fn wasm_path(&self, config_path: &Path) -> PathBuf {
        match config_path.parent() {
            Some(dir) if self.wasm.is_relative() => dir.join(&self.wasm),
            _ => self.wasm.clone(),
        }
    }

    /// The snapshot path, if any, resolved against the directory holding
    /// `config_path`.
    pub fn snapshot_path(&self, config_path: &Path) -> Option<PathBuf> {
        let snapshot = self.snapshot.as_ref()?;
        Some(match config_path.parent() {
            Some(dir) if snapshot.is_relative() => dir.join(snapshot),
            _ => snapshot.clone(),
        })
    }

    /// Checks that `snapshot`, `id`, `upgrade` and `constructor` fit
    /// together. `label` names the contract in messages.
    fn validate_deployment(&self, label: &str) -> std::result::Result<(), String> {
        match (&self.id, &self.snapshot) {
            (Some(_), None) => {
                return Err(format!(
                    "{label} sets `id` but no `snapshot`; a deployed contract can only be called from a ledger snapshot (see docs/snapshots.md)"
                ))
            }
            (Some(id), Some(_)) => {
                if !(id.len() == 56 && id.starts_with('C')) {
                    return Err(format!(
                        "{label}: `id` must be a contract address (56 characters starting with C), got `{id}`"
                    ));
                }
                if self.constructor.is_some() {
                    return Err(format!(
                        "{label} sets both `id` and `constructor`; a deployed contract was constructed already"
                    ));
                }
            }
            (None, _) if self.upgrade => {
                return Err(format!(
                    "{label} sets `upgrade` without `id`; upgrade replaces the code of a deployed contract"
                ))
            }
            (None, _) => {}
        }
        Ok(())
    }
}

impl GaugeConfig {
    /// The first (for single-contract files, the only) contract.
    pub fn contract(&self) -> &ContractConfig {
        &self.contracts[0]
    }

    /// A config holding only `contract` (by index) and the scenarios that
    /// call it, which is what the runner measures in one go.
    pub fn for_contract(&self, index: usize) -> GaugeConfig {
        let target = &self.contracts[index];
        let single = self.contracts.len() == 1;
        GaugeConfig {
            contracts: vec![target.clone()],
            budget: self.budget.clone(),
            scenarios: self
                .scenarios
                .iter()
                .filter(|s| single || s.contract == target.name)
                .cloned()
                .collect(),
        }
    }

    /// Parses `text`; `path` is only used in error messages.
    ///
    /// `${VAR}` and `${VAR:-default}` in the wasm path and in argument values
    /// are replaced from the environment (see [`GaugeConfig::expand_env`]).
    pub fn parse(text: &str, path: &Path) -> Result<Self> {
        Self::parse_with_env(text, path, &|name| std::env::var(name).ok())
    }

    /// [`GaugeConfig::parse`] with an explicit variable lookup, for tests.
    fn parse_with_env(
        text: &str,
        path: &Path,
        env: &dyn Fn(&str) -> Option<String>,
    ) -> Result<Self> {
        let mut config: GaugeConfig = toml::from_str(text).map_err(|e| GaugeError::Config {
            path: path.to_path_buf(),
            message: {
                let mut message = e.to_string();
                if let Some(hint) = unknown_field_hint(&message) {
                    message.push_str(&hint);
                }
                message
            },
        })?;
        config
            .expand_env(env)
            .map_err(|message| GaugeError::Config {
                path: path.to_path_buf(),
                message,
            })?;
        config.validate(path)?;
        Ok(config)
    }

    /// Expands `${VAR}` / `${VAR:-default}` in every contract's `wasm`,
    /// `snapshot`, `id` and constructor arguments, and every scenario and setup-step argument.
    /// It runs on parsed values, never on the raw text, so a variable cannot
    /// inject TOML. `$${` writes a literal `${`.
    fn expand_env(
        &mut self,
        env: &dyn Fn(&str) -> Option<String>,
    ) -> std::result::Result<(), String> {
        for (i, c) in self.contracts.iter_mut().enumerate() {
            let label = match &c.name {
                Some(name) => format!("contract `{name}`"),
                None if i == 0 => "contract".to_string(),
                None => format!("contract {}", i + 1),
            };
            let wasm = c.wasm.to_string_lossy().into_owned();
            c.wasm = PathBuf::from(expand(&wasm, env).map_err(|e| format!("{label}.wasm: {e}"))?);
            if let Some(snapshot) = &c.snapshot {
                let text = snapshot.to_string_lossy().into_owned();
                c.snapshot = Some(PathBuf::from(
                    expand(&text, env).map_err(|e| format!("{label}.snapshot: {e}"))?,
                ));
            }
            if let Some(id) = &c.id {
                c.id = Some(expand(id, env).map_err(|e| format!("{label}.id: {e}"))?);
            }
            if let Some(v) = &mut c.constructor {
                expand_value(v, env).map_err(|e| format!("{label}.constructor: {e}"))?;
            }
        }
        for s in &mut self.scenarios {
            if let Some(v) = &mut s.args {
                expand_value(v, env).map_err(|e| format!("scenario `{}`: {e}", s.name))?;
            }
            for (i, step) in s.setup.iter_mut().enumerate() {
                if let Some(v) = &mut step.args {
                    expand_value(v, env)
                        .map_err(|e| format!("scenario `{}`: setup step {}: {e}", s.name, i + 1))?;
                }
            }
        }
        Ok(())
    }

    /// Reads and parses the file at `path`.
    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path).map_err(|source| GaugeError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        Self::parse(&text, path)
    }

    /// The first contract's wasm path resolved against the directory
    /// holding `config_path`.
    pub fn wasm_path(&self, config_path: &Path) -> PathBuf {
        self.contract().wasm_path(config_path)
    }

    fn validate(&self, path: &Path) -> Result<()> {
        let err = |message: String| GaugeError::Config {
            path: path.to_path_buf(),
            message,
        };
        if self.contracts.is_empty() {
            return Err(err("no [contract] entry".into()));
        }
        let names = self.validate_contract_names().map_err(err)?;
        for (i, c) in self.contracts.iter().enumerate() {
            let label = match (&c.name, self.contracts.len()) {
                (Some(n), _) => format!("contract `{n}`"),
                (None, 1) => "[contract]".to_string(),
                (None, _) => format!("contract {}", i + 1),
            };
            c.validate_deployment(&label).map_err(err)?;
        }
        if self.scenarios.is_empty() {
            return Err(err("no [[scenario]] entries".into()));
        }
        let mut seen = std::collections::BTreeSet::new();
        for s in &self.scenarios {
            if s.name.trim().is_empty() {
                return Err(err("a scenario has an empty name".into()));
            }
            if !seen.insert(s.name.as_str()) {
                return Err(err(format!("duplicate scenario name `{}`", s.name)));
            }
            if s.function.trim().is_empty() {
                return Err(err(format!("scenario `{}` has an empty `fn`", s.name)));
            }
            match (&s.contract, self.contracts.len()) {
                (None, 1) => {}
                (None, _) => {
                    return Err(err(format!(
                        "scenario `{}` needs `contract = \"...\"` because the file has {} contracts ({})",
                        s.name,
                        self.contracts.len(),
                        names.join(", ")
                    )))
                }
                (Some(c), _) if !names.contains(&c.as_str()) => {
                    return Err(err(format!(
                        "scenario `{}` calls contract `{c}`, which is not defined{}",
                        s.name,
                        if names.is_empty() {
                            " (give the [contract] a `name`)".to_string()
                        } else {
                            format!(" (defined: {})", names.join(", "))
                        }
                    )))
                }
                _ => {}
            }
            for (i, step) in s.setup.iter().enumerate() {
                if step.function.trim().is_empty() {
                    return Err(err(format!(
                        "scenario `{}`: setup step {} has an empty `fn`",
                        s.name,
                        i + 1
                    )));
                }
            }
        }
        self.budget.validate().map_err(err)?;
        Ok(())
    }

    /// Checks contract names (required and unique when there are several)
    /// and returns the names that are set.
    fn validate_contract_names(&self) -> std::result::Result<Vec<&str>, String> {
        let mut names = Vec::new();
        for (i, c) in self.contracts.iter().enumerate() {
            match c.name.as_deref().map(str::trim) {
                Some("") => return Err(format!("contract {} has an empty `name`", i + 1)),
                Some(n) => {
                    if names.contains(&n) {
                        return Err(format!("duplicate contract name `{n}`"));
                    }
                    names.push(n);
                }
                None if self.contracts.len() > 1 => {
                    return Err(format!(
                        "contract {} needs a `name` because the file has {} contracts",
                        i + 1,
                        self.contracts.len()
                    ))
                }
                None => {}
            }
        }
        Ok(names)
    }
}

/// For serde's "unknown field `x`, expected `a` or `b`" errors, a
/// "did you mean" line naming the closest expected field, if any is close.
fn unknown_field_hint(message: &str) -> Option<String> {
    let rest = &message[message.find("unknown field `")? + "unknown field `".len()..];
    let end = rest.find('`')?;
    let field = &rest[..end];
    let expected = &rest[end + 1..];
    let expected = &expected[expected.find("expected")?..];
    let best = expected
        .split('`')
        .skip(1)
        .step_by(2)
        .map(|candidate| (edit_distance(field, candidate), candidate))
        .min()?;
    // Allow roughly one edit per three characters, and at least one.
    let max = (field.chars().count() / 3).max(1);
    (best.0 <= max).then(|| format!("\ndid you mean `{}`?", best.1))
}

/// Edit distance between `a` and `b`, counting an insertion, deletion,
/// substitution or swap of two neighbouring characters as one edit (so the
/// common `wsam` typo is one edit from `wasm`).
fn edit_distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut d = vec![vec![0; b.len() + 1]; a.len() + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, cell) in d[0].iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            d[i][j] = (d[i - 1][j] + 1)
                .min(d[i][j - 1] + 1)
                .min(d[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                d[i][j] = d[i][j].min(d[i - 2][j - 2] + 1);
            }
        }
    }
    d[a.len()][b.len()]
}

/// Expands every string inside `v` (recursing into arrays and tables).
fn expand_value(
    v: &mut toml::Value,
    env: &dyn Fn(&str) -> Option<String>,
) -> std::result::Result<(), String> {
    match v {
        toml::Value::String(s) => *s = expand(s, env)?,
        toml::Value::Array(items) => {
            for item in items {
                expand_value(item, env)?;
            }
        }
        toml::Value::Table(t) => {
            for (_, item) in t.iter_mut() {
                expand_value(item, env)?;
            }
        }
        _ => {}
    }
    Ok(())
}

/// Replaces `${VAR}` and `${VAR:-default}` in `s`. An unset variable with no
/// default is an error naming it; `$${` is a literal `${`; a `$` not
/// followed by `{` is left alone.
fn expand(s: &str, env: &dyn Fn(&str) -> Option<String>) -> std::result::Result<String, String> {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('$') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        if let Some(tail) = after.strip_prefix("${") {
            out.push_str("${");
            rest = tail;
        } else if let Some(body) = after.strip_prefix('{') {
            let end = body
                .find('}')
                .ok_or_else(|| format!("unclosed `${{` in `{s}`"))?;
            let inner = &body[..end];
            let (name, default) = match inner.split_once(":-") {
                Some((n, d)) => (n, Some(d)),
                None => (inner, None),
            };
            let valid = !name.is_empty()
                && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                && !name.as_bytes()[0].is_ascii_digit();
            if !valid {
                return Err(format!("`${{{inner}}}` is not a valid variable reference"));
            }
            match (env(name), default) {
                (Some(value), _) => out.push_str(&value),
                (None, Some(d)) => out.push_str(d),
                (None, None) => {
                    return Err(format!(
                        "environment variable `{name}` is not set (write `${{{name}:-default}}` to give a default)"
                    ))
                }
            }
            rest = &body[end + 1..];
        } else {
            out.push('$');
            rest = after;
        }
    }
    out.push_str(rest);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINIMAL: &str = r#"
[contract]
wasm = "counter.wasm"

[[scenario]]
name = "increment"
fn = "increment"
args = { user = "@alice", by = 1 }
"#;

    #[test]
    fn parses_minimal_config_with_defaults() {
        let c = GaugeConfig::parse(MINIMAL, Path::new("gauge.toml")).unwrap();
        assert_eq!(c.scenarios.len(), 1);
        assert_eq!(c.scenarios[0].function, "increment");
        assert_eq!(c.budget.max_increase_pct, 5.0);
        assert!(c.scenarios[0].setup.is_empty());
    }

    #[test]
    fn rejects_duplicate_scenario_names() {
        let text = format!("{MINIMAL}\n[[scenario]]\nname = \"increment\"\nfn = \"get\"\n");
        let e = GaugeConfig::parse(&text, Path::new("g.toml")).unwrap_err();
        assert!(e.to_string().contains("duplicate scenario name"), "{e}");
    }

    #[test]
    fn rejects_unknown_keys() {
        let text = MINIMAL.replace("[contract]", "[contract]\nwsam = 1");
        assert!(GaugeConfig::parse(&text, Path::new("g.toml")).is_err());
    }

    #[test]
    fn unknown_key_suggests_the_closest_one() {
        let text = MINIMAL.replace("wasm =", "wsam =");
        let e = GaugeConfig::parse(&text, Path::new("g.toml")).unwrap_err();
        assert!(e.to_string().contains("did you mean `wasm`?"), "{e}");

        let text = MINIMAL.replace("args =", "arsg =");
        let e = GaugeConfig::parse(&text, Path::new("g.toml")).unwrap_err();
        assert!(e.to_string().contains("did you mean `args`?"), "{e}");
    }

    #[test]
    fn unrelated_unknown_key_gets_no_suggestion() {
        let text = MINIMAL.replace(
            "[contract]",
            "[contract]
colour = 1",
        );
        let e = GaugeConfig::parse(&text, Path::new("g.toml")).unwrap_err();
        assert!(!e.to_string().contains("did you mean"), "{e}");
    }

    #[test]
    fn edit_distances() {
        assert_eq!(edit_distance("wsam", "wasm"), 1);
        assert_eq!(edit_distance("", "abc"), 3);
        assert_eq!(edit_distance("setup", "setup"), 0);
        assert_eq!(edit_distance("limit", "limits"), 1);
        assert_eq!(edit_distance("kitten", "sitting"), 3);
    }

    #[test]
    fn rejects_unknown_budget_metric() {
        let text = format!("{MINIMAL}\n[budget.metrics]\ninstrctions = 2.0\n");
        let e = GaugeConfig::parse(&text, Path::new("g.toml")).unwrap_err();
        assert!(e.to_string().contains("unknown budget metric"), "{e}");
    }

    #[test]
    fn per_metric_budget_overrides_default() {
        let text = format!(
            "{MINIMAL}\n[budget]\nmax_increase_pct = 3.0\n[budget.metrics]\nwrite_bytes = 0.0\n"
        );
        let c = GaugeConfig::parse(&text, Path::new("g.toml")).unwrap();
        assert_eq!(c.budget.allowed_pct("write_bytes"), 0.0);
        assert_eq!(c.budget.allowed_pct("instructions"), 3.0);
    }

    #[test]
    fn rejects_nan_and_infinite_budgets() {
        for bad in ["nan", "inf", "-inf"] {
            let text = format!("{MINIMAL}\n[budget]\nmax_increase_pct = {bad}\n");
            let e = GaugeConfig::parse(&text, Path::new("g.toml")).unwrap_err();
            assert!(e.to_string().contains("finite"), "{bad}: {e}");
            let text = format!("{MINIMAL}\n[budget.metrics]\ninstructions = {bad}\n");
            assert!(
                GaugeConfig::parse(&text, Path::new("g.toml")).is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn budget_validate_rejects_negative() {
        let b = Budget {
            max_increase_pct: -1.0,
            ..Default::default()
        };
        assert!(b.validate().unwrap_err().contains("negative"));
    }

    #[test]
    fn rejects_empty_function_names() {
        let text = MINIMAL.replace("fn = \"increment\"", "fn = \"\"");
        let e = GaugeConfig::parse(&text, Path::new("g.toml")).unwrap_err();
        assert!(e.to_string().contains("empty `fn`"), "{e}");
        let text = format!("{MINIMAL}setup = [{{ fn = \" \" }}]\n");
        let e = GaugeConfig::parse(&text, Path::new("g.toml")).unwrap_err();
        assert!(
            e.to_string().contains("setup step 1 has an empty `fn`"),
            "{e}"
        );
    }

    fn env(name: &str) -> Option<String> {
        match name {
            "WASM" => Some("build/x.wasm".into()),
            "USER_NAME" => Some("@bob".into()),
            "EMPTY" => Some(String::new()),
            _ => None,
        }
    }

    #[test]
    fn expands_variables_and_defaults() {
        assert_eq!(expand("${WASM}", &env).unwrap(), "build/x.wasm");
        assert_eq!(expand("a/${MISSING:-b}/c", &env).unwrap(), "a/b/c");
        assert_eq!(expand("${WASM:-other}", &env).unwrap(), "build/x.wasm");
        assert_eq!(expand("${EMPTY:-d}", &env).unwrap(), "");
        assert_eq!(expand("$${WASM} $5 $", &env).unwrap(), "${WASM} $5 $");
        assert_eq!(expand("${MISSING:-}", &env).unwrap(), "");
    }

    #[test]
    fn expand_errors_name_the_problem() {
        let e = expand("${MISSING}", &env).unwrap_err();
        assert!(e.contains("`MISSING` is not set"), "{e}");
        assert!(expand("${WASM", &env).unwrap_err().contains("unclosed"));
        assert!(expand("${1X}", &env).unwrap_err().contains("not a valid"));
        assert!(expand("${}", &env).unwrap_err().contains("not a valid"));
    }

    #[test]
    fn wasm_and_args_are_expanded_after_parsing() {
        let text = MINIMAL
            .replace("\"counter.wasm\"", "\"${WASM:-target/x.wasm}\"")
            .replace("\"@alice\"", "\"${USER_NAME}\"");
        let c = GaugeConfig::parse_with_env(&text, Path::new("g.toml"), &env).unwrap();
        assert_eq!(c.contract().wasm, PathBuf::from("build/x.wasm"));
        assert_eq!(
            c.scenarios[0].args.as_ref().unwrap()["user"].as_str(),
            Some("@bob")
        );
        // Without WASM set, the default is used.
        let c = GaugeConfig::parse_with_env(&text, Path::new("g.toml"), &|n| {
            (n == "USER_NAME").then(|| "@bob".to_string())
        })
        .unwrap();
        assert_eq!(c.contract().wasm, PathBuf::from("target/x.wasm"));
    }

    #[test]
    fn every_contract_is_expanded() {
        let text = TWO_CONTRACTS.replace("\"../token/token.wasm\"", "\"${WASM}\"");
        let c = GaugeConfig::parse_with_env(&text, Path::new("g.toml"), &env).unwrap();
        assert_eq!(c.contracts[1].wasm, PathBuf::from("build/x.wasm"));
        let text = TWO_CONTRACTS.replace("\"../token/token.wasm\"", "\"${NOPE}\"");
        let e = GaugeConfig::parse_with_env(&text, Path::new("g.toml"), &env).unwrap_err();
        assert!(e.to_string().contains("contract `token`.wasm"), "{e}");
    }

    #[test]
    fn unset_variable_is_a_config_error() {
        let text = MINIMAL.replace("\"@alice\"", "\"${NOPE}\"");
        let e = GaugeConfig::parse_with_env(&text, Path::new("g.toml"), &env).unwrap_err();
        assert!(e.to_string().contains("scenario `increment`"), "{e}");
        assert!(e.to_string().contains("`NOPE` is not set"), "{e}");
    }

    #[test]
    fn values_cannot_inject_toml() {
        let text = MINIMAL.replace("\"@alice\"", "\"${EVIL}\"");
        let c = GaugeConfig::parse_with_env(&text, Path::new("g.toml"), &|_| {
            Some("x\"\n[[scenario]]\nname = \"injected".into())
        })
        .unwrap();
        assert_eq!(c.scenarios.len(), 1);
    }

    const TWO_CONTRACTS: &str = r#"
[[contract]]
name = "counter"
wasm = "counter.wasm"

[[contract]]
name = "token"
wasm = "../token/token.wasm"

[[scenario]]
name = "increment"
contract = "counter"
fn = "increment"

[[scenario]]
name = "transfer"
contract = "token"
fn = "transfer"
"#;

    #[test]
    fn unknown_contract_key_error_is_kept() {
        let text = TWO_CONTRACTS.replace("wasm = \"counter.wasm\"", "wsam = \"counter.wasm\"");
        let e = GaugeConfig::parse(&text, Path::new("g.toml")).unwrap_err();
        assert!(e.to_string().contains("unknown field `wsam`"), "{e}");
        let text = MINIMAL.replace("wasm =", "wsam =");
        let e = GaugeConfig::parse(&text, Path::new("g.toml")).unwrap_err();
        assert!(e.to_string().contains("unknown field `wsam`"), "{e}");
    }

    #[test]
    fn parses_several_contracts() {
        let c = GaugeConfig::parse(TWO_CONTRACTS, Path::new("gauge.toml")).unwrap();
        assert_eq!(c.contracts.len(), 2);
        assert_eq!(c.contracts[1].name.as_deref(), Some("token"));
        let token = c.for_contract(1);
        assert_eq!(token.contracts.len(), 1);
        assert_eq!(token.scenarios.len(), 1);
        assert_eq!(token.scenarios[0].name, "transfer");
        assert_eq!(
            token.wasm_path(Path::new("a/gauge.toml")),
            PathBuf::from("a/../token/token.wasm")
        );
    }

    #[test]
    fn single_contract_form_still_parses() {
        let c = GaugeConfig::parse(MINIMAL, Path::new("gauge.toml")).unwrap();
        assert_eq!(c.contracts.len(), 1);
        assert_eq!(c.contract().name, None);
        assert_eq!(c.for_contract(0).scenarios.len(), 1);
    }

    #[test]
    fn several_contracts_need_names_and_scenario_contracts() {
        let text = TWO_CONTRACTS.replace("name = \"token\"\n", "");
        let e = GaugeConfig::parse(&text, Path::new("g.toml")).unwrap_err();
        assert!(e.to_string().contains("contract 2 needs a `name`"), "{e}");

        let text = TWO_CONTRACTS.replace("contract = \"token\"\n", "");
        let e = GaugeConfig::parse(&text, Path::new("g.toml")).unwrap_err();
        assert!(e.to_string().contains("needs `contract = "), "{e}");

        let text = TWO_CONTRACTS.replace("contract = \"token\"", "contract = \"tokn\"");
        let e = GaugeConfig::parse(&text, Path::new("g.toml")).unwrap_err();
        assert!(
            e.to_string().contains("`tokn`, which is not defined"),
            "{e}"
        );

        let text = TWO_CONTRACTS.replace("name = \"token\"", "name = \"counter\"");
        let e = GaugeConfig::parse(&text, Path::new("g.toml")).unwrap_err();
        assert!(e.to_string().contains("duplicate contract name"), "{e}");
    }

    #[test]
    fn scenario_names_are_unique_across_contracts() {
        let text = TWO_CONTRACTS.replace("name = \"transfer\"", "name = \"increment\"");
        let e = GaugeConfig::parse(&text, Path::new("g.toml")).unwrap_err();
        assert!(e.to_string().contains("duplicate scenario name"), "{e}");
    }

    #[test]
    fn find_config_searches_parents() {
        let dir = tempfile::tempdir().unwrap();
        let deep = dir.path().join("a/b/c");
        std::fs::create_dir_all(&deep).unwrap();
        std::fs::write(dir.path().join("a/gauge.toml"), "").unwrap();
        assert_eq!(find_config(&deep).unwrap(), dir.path().join("a/gauge.toml"));
    }

    #[test]
    fn find_config_stops_at_the_repository_root() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("gauge.toml"), "").unwrap();
        let repo = dir.path().join("repo");
        std::fs::create_dir_all(repo.join(".git")).unwrap();
        std::fs::create_dir_all(repo.join("src")).unwrap();
        let e = find_config(&repo.join("src")).unwrap_err();
        assert!(e.to_string().contains("no gauge.toml"), "{e}");
    }

    fn committed_schema_path() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/gauge.schema.json")
    }

    /// Fails when a config field changed without regenerating the schema.
    /// Regenerate with `UPDATE_SCHEMA=1 cargo test -p soroban-gauge-core schema`.
    #[test]
    fn committed_schema_is_up_to_date() {
        let fresh = serde_json::to_string_pretty(&json_schema()).unwrap() + "\n";
        let path = committed_schema_path();
        if std::env::var_os("UPDATE_SCHEMA").is_some() {
            std::fs::write(&path, &fresh).unwrap();
        }
        let committed = std::fs::read_to_string(&path).unwrap_or_default();
        assert!(
            committed.replace("\r\n", "\n") == fresh,
            "docs/gauge.schema.json is out of date; run `UPDATE_SCHEMA=1 cargo test -p soroban-gauge-core schema`"
        );
    }

    fn schema_errors(config: &str) -> Vec<String> {
        let validator = jsonschema::validator_for(&json_schema()).unwrap();
        let toml: toml::Value = toml::from_str(config).unwrap();
        let json = serde_json::to_value(toml).unwrap();
        validator
            .iter_errors(&json)
            .map(|e| e.to_string())
            .collect()
    }

    #[test]
    fn schema_validates_the_example_config() {
        let example =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/counter/gauge.toml");
        let errors = schema_errors(&std::fs::read_to_string(example).unwrap());
        assert!(errors.is_empty(), "{errors:?}");
    }

    #[test]
    fn schema_accepts_both_contract_forms_and_rejects_unknown_keys() {
        assert!(schema_errors(MINIMAL).is_empty());
        assert!(schema_errors(TWO_CONTRACTS).is_empty());
        assert!(!schema_errors(&MINIMAL.replace("wasm =", "wsam =")).is_empty());
        assert!(!schema_errors(
            &TWO_CONTRACTS.replace("fn = \"transfer\"", "fn = \"transfer\"\nfun = 1")
        )
        .is_empty());
    }

    fn deployment(contract: &str) -> std::result::Result<GaugeConfig, String> {
        let text = format!(
            "[contract]\nwasm = \"pool.wasm\"\n{contract}\n[[scenario]]\nname = \"a\"\nfn = \"get\"\n"
        );
        GaugeConfig::parse(&text, Path::new("gauge.toml")).map_err(|e| e.to_string())
    }

    const POOL: &str = "CCEBVDYM32YNYCVNRXQKDFFPISJJCV557CDZEIRBEE4NCV4KHPQ44HGF";

    #[test]
    fn deployed_contract_settings() {
        let c = deployment(&format!(
            "snapshot = \"snap/testnet.json\"\nid = \"{POOL}\"\nupgrade = true"
        ))
        .unwrap();
        assert_eq!(c.contract().id.as_deref(), Some(POOL));
        assert!(c.contract().upgrade);
        assert_eq!(
            c.contract().snapshot_path(Path::new("bench/gauge.toml")),
            Some(PathBuf::from("bench/snap/testnet.json"))
        );
        assert_eq!(
            deployment("")
                .unwrap()
                .contract()
                .snapshot_path(Path::new("gauge.toml")),
            None
        );
        // A snapshot alone is fine: the wasm is deployed into it fresh.
        assert!(deployment("snapshot = \"s.json\"").is_ok());
    }

    #[test]
    fn deployed_contract_settings_must_fit_together() {
        let e = deployment(&format!("id = \"{POOL}\"")).unwrap_err();
        assert!(e.contains("sets `id` but no `snapshot`"), "{e}");
        let e = deployment("snapshot = \"s.json\"\nid = \"GABC\"").unwrap_err();
        assert!(e.contains("must be a contract address"), "{e}");
        let e = deployment(&format!(
            "snapshot = \"s.json\"\nid = \"{POOL}\"\nconstructor = {{ admin = \"@admin\" }}"
        ))
        .unwrap_err();
        assert!(e.contains("was constructed already"), "{e}");
        let e = deployment("snapshot = \"s.json\"\nupgrade = true").unwrap_err();
        assert!(e.contains("`upgrade` without `id`"), "{e}");
    }

    #[test]
    fn snapshot_and_id_expand_environment_variables() {
        let text = "[contract]\nwasm = \"pool.wasm\"\nsnapshot = \"${NET:-testnet}.json\"\nid = \"${POOL}\"\n[[scenario]]\nname = \"a\"\nfn = \"get\"\n";
        let env = |name: &str| (name == "POOL").then(|| POOL.to_string());
        let c = GaugeConfig::parse_with_env(text, Path::new("gauge.toml"), &env).unwrap();
        assert_eq!(
            c.contract().snapshot.as_deref(),
            Some(Path::new("testnet.json"))
        );
        assert_eq!(c.contract().id.as_deref(), Some(POOL));
    }

    #[test]
    fn wasm_path_is_relative_to_config() {
        let c = GaugeConfig::parse(MINIMAL, Path::new("gauge.toml")).unwrap();
        assert_eq!(
            c.wasm_path(Path::new("contracts/a/gauge.toml")),
            PathBuf::from("contracts/a/counter.wasm")
        );
    }
}
