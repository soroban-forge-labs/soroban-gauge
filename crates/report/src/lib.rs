//! Output formats. Rendering never changes numbers: every function takes a
//! finished [`Report`] and returns a `String`.
//!
//! - `table`: aligned plain text for terminals.
//! - `markdown`: a GitHub-flavoured table for PR comments and job summaries.
//! - `json`: the report itself (the format `diff` reads back).

mod table;

use soroban_gauge_core::{Report, Status};

pub use table::Table;

/// Output format selected with `--format`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Table,
    Markdown,
    Json,
}

impl std::str::FromStr for Format {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        match s {
            "table" => Ok(Format::Table),
            "markdown" | "md" => Ok(Format::Markdown),
            "json" => Ok(Format::Json),
            _ => Err(format!("unknown format `{s}` (table, markdown, json)")),
        }
    }
}

/// Thousands separators make instruction counts readable: 1,204,331.
pub fn group(n: i64) -> String {
    let s = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    if n < 0 {
        format!("-{out}")
    } else {
        out
    }
}

const COLUMNS: [&str; 8] = [
    "scenario",
    "instructions",
    "mem bytes",
    "entries read",
    "writes",
    "write bytes",
    "events bytes",
    "fee (stroops)",
];

fn rows(report: &Report) -> Vec<Vec<String>> {
    report
        .scenarios
        .iter()
        .map(|s| match (&s.status, &s.resources, &s.fee) {
            (Status::Ok, Some(r), Some(f)) => {
                let mut name = s.name.clone();
                if !s.limit_violations.is_empty() {
                    name.push_str(" (over limit)");
                }
                // Limit violations read "<metric>: <actual> > limit <n>".
                let over = |metric: &str| {
                    s.limit_violations
                        .iter()
                        .any(|v| v.split(':').next() == Some(metric))
                };
                let cell = |metric: &str, value: i64| {
                    let text = group(value);
                    if over(metric) {
                        format!("{text}{OVER_LIMIT_MARK}")
                    } else {
                        text
                    }
                };
                vec![
                    name,
                    cell("instructions", r.instructions),
                    cell("mem_bytes", r.mem_bytes),
                    group((r.disk_read_entries + r.memory_read_entries).into()),
                    group(r.write_entries.into()),
                    cell("write_bytes", r.write_bytes.into()),
                    group(r.contract_events_size_bytes.into()),
                    cell("fee_total", f.total),
                ]
            }
            _ => {
                let mut row = vec![format!("{} (failed)", s.name)];
                row.extend(std::iter::repeat_n("-".to_string(), COLUMNS.len() - 1));
                row
            }
        })
        .collect()
}

/// Appended to a cell whose value exceeded the scenario's `[scenario.limits]`.
const OVER_LIMIT_MARK: &str = "!";

/// Explains the one column that is a sum, since only part of it is charged.
const ENTRIES_READ_NOTE: &str =
    "entries read = disk + in-memory ledger entries; only disk reads are charged";

fn footer(report: &Report) -> Vec<String> {
    let mut lines = vec![
        ENTRIES_READ_NOTE.to_string(),
        format!(
            "wasm {} bytes, sha256 {}…, soroban-sdk {}",
            group(report.wasm.size_bytes as i64),
            &report.wasm.sha256[..report.wasm.sha256.len().min(12)],
            report.sdk_version
        ),
    ];
    if report.limit_violations() > 0 {
        lines.push(format!(
            "{OVER_LIMIT_MARK} = over the scenario's limit in gauge.toml"
        ));
    }
    for s in &report.scenarios {
        if let Some(e) = &s.error {
            lines.push(format!("failed: {}: {e}", s.name));
        }
        for v in &s.limit_violations {
            lines.push(format!("over limit: {}: {v}", s.name));
        }
    }
    lines
}

/// Renders `report` in `format`.
pub fn render(report: &Report, format: Format) -> String {
    match format {
        Format::Json => serde_json::to_string_pretty(report).expect("report serialises") + "\n",
        Format::Table => {
            let mut t = Table::new(COLUMNS.iter().map(|c| c.to_string()).collect());
            for r in rows(report) {
                t.push(r);
            }
            let mut out = t.render_plain();
            out.push('\n');
            for line in footer(report) {
                out.push_str(&line);
                out.push('\n');
            }
            out
        }
        Format::Markdown => {
            let mut t = Table::new(COLUMNS.iter().map(|c| c.to_string()).collect());
            for r in rows(report) {
                t.push(r);
            }
            let mut out = String::from("### soroban-gauge\n\n");
            out.push_str(&t.render_markdown());
            out.push('\n');
            for line in footer(report) {
                out.push_str(&format!("- {line}\n"));
            }
            out
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use soroban_gauge_core::report::{ScenarioResult, WasmInfo};
    use soroban_gauge_core::{Fee, Resources, REPORT_FORMAT_VERSION};

    pub(crate) fn sample() -> Report {
        Report {
            format_version: REPORT_FORMAT_VERSION,
            gauge_version: "0.1.0".into(),
            sdk_version: "30.1.0".into(),
            wasm: WasmInfo {
                sha256: "ab".repeat(32),
                size_bytes: 2411,
            },
            scenarios: vec![
                ScenarioResult {
                    name: "increment".into(),
                    function: "increment".into(),
                    status: Status::Ok,
                    error: None,
                    resources: Some(Resources {
                        instructions: 1_204_331,
                        write_entries: 2,
                        ..Default::default()
                    }),
                    fee: Some(Fee {
                        total: 98_412,
                        ..Default::default()
                    }),
                    limit_violations: vec![],
                    ..Default::default()
                },
                ScenarioResult {
                    name: "broken".into(),
                    function: "increment".into(),
                    status: Status::Failed,
                    error: Some("boom".into()),
                    resources: None,
                    fee: None,
                    limit_violations: vec![],
                    ..Default::default()
                },
            ],
        }
    }

    #[test]
    fn groups_thousands() {
        assert_eq!(group(0), "0");
        assert_eq!(group(999), "999");
        assert_eq!(group(1000), "1,000");
        assert_eq!(group(1_204_331), "1,204,331");
        assert_eq!(group(-12_345), "-12,345");
    }

    #[test]
    fn table_has_values_and_failure_line() {
        let out = render(&sample(), Format::Table);
        assert!(out.contains("1,204,331"), "{out}");
        assert!(out.contains("broken (failed)"), "{out}");
        assert!(out.contains("failed: broken: boom"), "{out}");
    }

    #[test]
    fn entries_read_column_is_explained() {
        for f in [Format::Table, Format::Markdown] {
            let out = render(&sample(), f);
            assert!(out.contains("entries read"), "{out}");
            assert!(out.contains("only disk reads are charged"), "{out}");
        }
    }

    #[test]
    fn marks_the_cell_that_exceeded_its_limit() {
        let mut r = sample();
        r.scenarios[0].limit_violations = vec!["instructions: 1204331 > limit 10".into()];
        let out = render(&r, Format::Table);
        assert!(out.contains("1,204,331!"), "{out}");
        assert!(!out.contains("98,412!"), "{out}");
        assert!(out.contains("! = over the scenario's limit"), "{out}");
        assert!(!render(&sample(), Format::Table).contains("! = over"));
    }

    #[test]
    fn markdown_is_a_github_table() {
        let out = render(&sample(), Format::Markdown);
        assert!(out.contains("| scenario |"), "{out}");
        assert!(out.contains("|---"), "{out}");
    }

    #[test]
    fn json_round_trips() {
        let out = render(&sample(), Format::Json);
        let back: Report = serde_json::from_str(&out).unwrap();
        assert_eq!(back, sample());
    }

    #[test]
    fn parses_formats() {
        assert_eq!("md".parse::<Format>().unwrap(), Format::Markdown);
        assert!("xml".parse::<Format>().is_err());
    }
}
