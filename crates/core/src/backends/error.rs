use serde::Serialize;
use serde::ser::SerializeStruct;

#[derive(Debug, thiserror::Error)]
pub enum BackendError {
    #[error("network error: {0}")]
    Network(String),
    #[error("GitHub rate limit reached")]
    RateLimited,
    #[error("no llama.cpp build matches {0}")]
    NoMatchingAsset(String),
    #[error("checksum mismatch for {0}")]
    ChecksumMismatch(String),
    #[error(
        "{0} has no published checksum, so it cannot be verified; confirm to install it anyway"
    )]
    Unverified(String),
    #[error("could not extract {name}: {reason}")]
    ExtractionFailed { name: String, reason: String },
    #[error("the installed build does not work: {0}")]
    ValidationFailed(String),
    #[error("installation cancelled")]
    Cancelled,
    #[error("another installation is in progress")]
    Busy,
    #[error("this backend is running a model")]
    InUse,
    #[error("backend {0} is not installed")]
    NotInstalled(String),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

impl From<reqwest::Error> for BackendError {
    fn from(err: reqwest::Error) -> Self {
        Self::Network(err.to_string())
    }
}

impl BackendError {
    fn kind(&self) -> &'static str {
        match self {
            Self::Network(_) => "network",
            Self::RateLimited => "rateLimited",
            Self::NoMatchingAsset(_) => "noMatchingAsset",
            Self::ChecksumMismatch(_) => "checksumMismatch",
            Self::Unverified(_) => "unverified",
            Self::ExtractionFailed { .. } => "extractionFailed",
            Self::ValidationFailed(_) => "validationFailed",
            Self::Cancelled => "cancelled",
            Self::Busy => "busy",
            Self::InUse => "inUse",
            Self::NotInstalled(_) => "notInstalled",
            Self::Io(_) => "io",
        }
    }
}

impl Serialize for BackendError {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut state = serializer.serialize_struct("BackendError", 2)?;
        state.serialize_field("kind", self.kind())?;
        state.serialize_field("message", &self.to_string())?;
        state.end()
    }
}
