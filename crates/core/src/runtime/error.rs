use serde::Serialize;
use serde::ser::SerializeStruct;

use crate::recommender::RecommendError;

#[derive(Debug, thiserror::Error)]
pub enum RuntimeError {
    #[error("llama-server was not found: no custom path, managed backend or system PATH entry")]
    BackendNotFound,
    #[error("{path} is not a working llama-server: {reason}")]
    BackendInvalid { path: String, reason: String },
    #[error("the plan for this context does not fit in memory")]
    PlanDoesNotFit,
    #[error(transparent)]
    Plan(#[from] RecommendError),
    #[error("llama-server ran out of memory")]
    OutOfMemory,
    #[error("llama-server could not load the model")]
    ModelLoadFailed,
    #[error("the port is already in use")]
    PortInUse,
    #[error("llama-server exited unexpectedly (exit code {0:?})")]
    ExitedUnexpectedly(Option<i32>),
    #[error("llama-server did not become ready within {0} seconds")]
    HealthTimeout(u64),
    #[error("a benchmark is running")]
    BenchmarkRunning,
    #[error(
        "llama-server is managed by another process ({0}); close it or stop its local API first"
    )]
    Locked(String),
    #[error("the system keyring is unavailable: {0}")]
    Keyring(String),
    #[error("no model is running")]
    NotRunning,
    #[error("request to llama-server failed: {0}")]
    Http(String),
    #[error("settings error: {0}")]
    Settings(String),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

impl From<reqwest::Error> for RuntimeError {
    fn from(err: reqwest::Error) -> Self {
        Self::Http(err.to_string())
    }
}

impl RuntimeError {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::BackendNotFound => "backendNotFound",
            Self::BackendInvalid { .. } => "backendInvalid",
            Self::PlanDoesNotFit => "planDoesNotFit",
            Self::Plan(_) => "plan",
            Self::OutOfMemory => "outOfMemory",
            Self::ModelLoadFailed => "modelLoadFailed",
            Self::PortInUse => "portInUse",
            Self::ExitedUnexpectedly(_) => "exitedUnexpectedly",
            Self::HealthTimeout(_) => "healthTimeout",
            Self::BenchmarkRunning => "benchmarkRunning",
            Self::Locked(_) => "locked",
            Self::Keyring(_) => "keyring",
            Self::NotRunning => "notRunning",
            Self::Http(_) => "http",
            Self::Settings(_) => "settings",
            Self::Io(_) => "io",
        }
    }

    pub fn payload(&self) -> ErrorPayload {
        ErrorPayload {
            kind: self.kind(),
            message: self.to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ErrorPayload {
    pub kind: &'static str,
    pub message: String,
}

impl Serialize for RuntimeError {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut state = serializer.serialize_struct("RuntimeError", 2)?;
        state.serialize_field("kind", self.kind())?;
        state.serialize_field("message", &self.to_string())?;
        state.end()
    }
}
