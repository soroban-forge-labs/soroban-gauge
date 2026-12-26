//! The report a run produces. Serialised as JSON with `--format json`, and
//! read back by `diff`.
//!
//! Changing a field name or meaning is a breaking change for everyone who
//! committed a baseline: bump [`REPORT_FORMAT_VERSION`] and say so in the PR
//! title (`breaking(report): ...`). Adding a field is not breaking.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{GaugeError, Result};

/// Version of the JSON layout below. `diff` refuses reports with a different
/// major version.
pub const REPORT_FORMAT_VERSION: u32 = 1;

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub struct Report {
    pub format_version: u32,
    /// soroban-gauge version that produced the report.
    pub gauge_version: String,
    /// soroban-sdk (and so cost model) version the measurement ran on.
    /// Instruction counts are only comparable between equal versions.
    pub sdk_version: String,
    pub wasm: WasmInfo,
    pub scenarios: Vec<ScenarioResult>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub struct WasmInfo {
    /// Hex sha256 of the wasm bytes.
    pub sha256: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq)]
pub struct ScenarioResult {
    pub name: String,
    /// The `[[contract]]` the scenario called, when gauge.toml has several.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contract: Option<String>,
    #[serde(rename = "fn")]
    pub function: String,
    pub status: Status,
    /// Present when `status` is `failed`: the first line of the error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The rest of a multi-line error (host diagnostics, panic payloads).
    /// Only in JSON, so tables and PR comments stay one line per failure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_details: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resources: Option<Resources>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fee: Option<Fee>,
    /// Limits from gauge.toml this scenario exceeded.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub limit_violations: Vec<String>,
    /// Wall-clock time the scenario took (setup included). For finding slow
    /// scenarios only: it varies between runs, so `diff` never compares it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elapsed_ms: Option<u64>,
    /// Contract events the measured call emitted, in order. Explains a
    /// change in `contract_events_size_bytes`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub events: Vec<Event>,
    /// Ledger sequence of the snapshot the scenario started from, when the
    /// contract has a `snapshot`. Real state changes between ledgers, so
    /// `diff` notes when two reports measured against different ones.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ledger: Option<u32>,
}

/// One emitted contract event, in short form.
#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct Event {
    /// Each topic: symbols and strings as text, numbers as decimals,
    /// anything else by its type (`address`, `bytes`, `vec`, ...).
    pub topics: Vec<String>,
}

#[derive(Debug, Clone, Copy, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    #[default]
    Ok,
    Failed,
}

/// Resources metered for the measured call. Mirrors soroban-env-host's
/// `InvocationResources`; see `docs/metrics.md` for what each one means and
/// which ones affect the fee.
#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct Resources {
    pub instructions: i64,
    pub mem_bytes: i64,
    pub disk_read_entries: u32,
    pub memory_read_entries: u32,
    pub write_entries: u32,
    pub disk_read_bytes: u32,
    pub write_bytes: u32,
    pub contract_events_size_bytes: u32,
    pub persistent_rent_ledger_bytes: i64,
    pub persistent_entry_rent_bumps: u32,
    pub temporary_rent_ledger_bytes: i64,
    pub temporary_entry_rent_bumps: u32,
}

impl Resources {
    /// Metric names, in display order. Also the valid keys of
    /// `[budget.metrics]` (together with `fee_total`).
    pub const METRICS: [&'static str; 12] = [
        "instructions",
        "mem_bytes",
        "disk_read_entries",
        "memory_read_entries",
        "write_entries",
        "disk_read_bytes",
        "write_bytes",
        "contract_events_size_bytes",
        "persistent_rent_ledger_bytes",
        "persistent_entry_rent_bumps",
        "temporary_rent_ledger_bytes",
        "temporary_entry_rent_bumps",
    ];

    /// Value of the metric called `name`, if it exists.
    pub fn get(&self, name: &str) -> Option<i64> {
        Some(match name {
            "instructions" => self.instructions,
            "mem_bytes" => self.mem_bytes,
            "disk_read_entries" => self.disk_read_entries.into(),
            "memory_read_entries" => self.memory_read_entries.into(),
            "write_entries" => self.write_entries.into(),
            "disk_read_bytes" => self.disk_read_bytes.into(),
            "write_bytes" => self.write_bytes.into(),
            "contract_events_size_bytes" => self.contract_events_size_bytes.into(),
            "persistent_rent_ledger_bytes" => self.persistent_rent_ledger_bytes,
            "persistent_entry_rent_bumps" => self.persistent_entry_rent_bumps.into(),
            "temporary_rent_ledger_bytes" => self.temporary_rent_ledger_bytes,
            "temporary_entry_rent_bumps" => self.temporary_entry_rent_bumps.into(),
            _ => return None,
        })
    }
}

/// Fee estimate in stroops for the measured call's resources, using the
/// mainnet fee snapshot built into soroban-sdk. Excludes the transaction-size
/// fee and the inclusion fee.
#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct Fee {
    pub total: i64,
    pub instructions: i64,
    pub disk_read_entries: i64,
    pub write_entries: i64,
    pub disk_read_bytes: i64,
    pub write_bytes: i64,
    pub contract_events: i64,
    pub persistent_entry_rent: i64,
    pub temporary_entry_rent: i64,
}

impl Report {
    /// Reads a JSON report from `path` and checks its format version.
    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path).map_err(|source| GaugeError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        let report: Report = serde_json::from_str(&text).map_err(|e| GaugeError::Report {
            path: path.to_path_buf(),
            message: e.to_string(),
        })?;
        if report.format_version != REPORT_FORMAT_VERSION {
            return Err(GaugeError::Report {
                path: path.to_path_buf(),
                message: format!(
                    "format_version {} is not supported (this build reads {})",
                    report.format_version, REPORT_FORMAT_VERSION
                ),
            });
        }
        Ok(report)
    }

    /// Value of `metric` for the scenario called `name`. `fee_total` reads the
    /// fee; every other name reads [`Resources`].
    pub fn metric(&self, name: &str, metric: &str) -> Option<i64> {
        let s = self.scenarios.iter().find(|s| s.name == name)?;
        if metric == "fee_total" {
            return s.fee.as_ref().map(|f| f.total);
        }
        s.resources.as_ref()?.get(metric)
    }

    pub fn failed(&self) -> usize {
        self.scenarios
            .iter()
            .filter(|s| s.status == Status::Failed)
            .count()
    }

    pub fn limit_violations(&self) -> usize {
        self.scenarios
            .iter()
            .map(|s| s.limit_violations.len())
            .sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Report {
        Report {
            format_version: REPORT_FORMAT_VERSION,
            gauge_version: "0.1.0".into(),
            sdk_version: "30.1.0".into(),
            wasm: WasmInfo {
                sha256: "00".into(),
                size_bytes: 10,
            },
            scenarios: vec![ScenarioResult {
                name: "a".into(),
                function: "f".into(),
                status: Status::Ok,
                error: None,
                resources: Some(Resources {
                    instructions: 100,
                    write_bytes: 7,
                    ..Default::default()
                }),
                fee: Some(Fee {
                    total: 42,
                    ..Default::default()
                }),
                limit_violations: vec![],
                ..Default::default()
            }],
        }
    }

    #[test]
    fn round_trips_through_json() {
        let r = sample();
        let json = serde_json::to_string(&r).unwrap();
        assert!(json.contains("\"fn\":\"f\""));
        assert!(json.contains("\"status\":\"ok\""));
        assert_eq!(serde_json::from_str::<Report>(&json).unwrap(), r);
    }

    #[test]
    fn metric_lookup_covers_resources_and_fee() {
        let r = sample();
        assert_eq!(r.metric("a", "instructions"), Some(100));
        assert_eq!(r.metric("a", "write_bytes"), Some(7));
        assert_eq!(r.metric("a", "fee_total"), Some(42));
        assert_eq!(r.metric("a", "nope"), None);
        assert_eq!(r.metric("missing", "instructions"), None);
    }

    #[test]
    fn every_metric_name_resolves() {
        let res = Resources::default();
        for m in Resources::METRICS {
            assert!(res.get(m).is_some(), "{m}");
        }
    }

    #[test]
    fn load_rejects_other_format_versions() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("r.json");
        let mut r = sample();
        r.format_version = 99;
        std::fs::write(&path, serde_json::to_string(&r).unwrap()).unwrap();
        let e = Report::load(&path).unwrap_err();
        assert!(e.to_string().contains("format_version 99"), "{e}");
    }
}
