use std::path::PathBuf;

/// Every failure soroban-gauge reports. The binary maps each variant to a
/// process exit code with [`GaugeError::exit_code`]; see `docs/exit-codes.md`
/// and the [troubleshooting guide](https://github.com/soroban-forge-labs/soroban-gauge/blob/main/docs/troubleshooting.md).
#[derive(Debug, thiserror::Error)]
pub enum GaugeError {
    #[error("reading {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },

    #[error("writing {path}: {source}")]
    Write {
        path: PathBuf,
        source: std::io::Error,
    },

    #[error("invalid config {path}: {message}")]
    Config { path: PathBuf, message: String },

    #[error("invalid report {path}: {message}")]
    Report { path: PathBuf, message: String },

    #[error("contract spec: {0}")]
    Spec(String),

    #[error("scenario `{scenario}`: {message}")]
    Arguments { scenario: String, message: String },

    #[error("{failed} of {total} scenario(s) failed")]
    ScenarioFailed { failed: usize, total: usize },

    #[error("{0} budget violation(s)")]
    BudgetExceeded(usize),
}

impl GaugeError {
    /// Process exit code for this error.
    ///
    /// | code | meaning |
    /// |------|---------|
    /// | 1 | a budget or limit was exceeded (the measurement worked) |
    /// | 2 | bad input: config, report, arguments, spec, file access |
    /// | 3 | a scenario's contract call failed |
    pub fn exit_code(&self) -> i32 {
        match self {
            GaugeError::BudgetExceeded(_) => 1,
            GaugeError::ScenarioFailed { .. } => 3,
            _ => 2,
        }
    }
}

pub type Result<T, E = GaugeError> = std::result::Result<T, E>;
