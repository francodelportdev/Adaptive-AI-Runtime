use serde::Serialize;
use serde::ser::SerializeStruct;

use crate::library::LibraryError;
use crate::model::ModelError;
use crate::recommender::RecommendError;
use crate::runtime::RuntimeError;

#[derive(Debug, thiserror::Error)]
pub enum HfError {
    #[error("Hugging Face is limiting requests; try again in {retry_after_secs:?} seconds")]
    RateLimited { retry_after_secs: Option<u64> },
    #[error("{repo} is gated: accept its license at {url} and use a token with access")]
    Gated { repo: String, url: String },
    #[error("{0} was not found on Hugging Face, or it is private")]
    NotFound(String),
    #[error("the Hugging Face token was rejected")]
    InvalidToken,
    #[error("Hugging Face answered {status}: {message}")]
    Http { status: u16, message: String },
    #[error("could not reach Hugging Face: {0}")]
    Network(String),
    #[error("unexpected answer from Hugging Face: {0}")]
    InvalidResponse(String),
    #[error("the model header is larger than {0} bytes")]
    HeaderTooLarge(u64),
    #[error("{repo} has no quantization {quant}")]
    QuantNotFound { repo: String, quant: String },
    #[error("not enough disk space: {needed} bytes needed, {available} bytes free")]
    DiskSpace { needed: u64, available: u64 },
    #[error("{0} does not match its published SHA-256")]
    ChecksumMismatch(String),
    #[error("another download is running")]
    Busy,
    #[error("download paused")]
    Cancelled,
    #[error(transparent)]
    Model(#[from] ModelError),
    #[error(transparent)]
    Plan(#[from] RecommendError),
    #[error(transparent)]
    Library(#[from] LibraryError),
    #[error(transparent)]
    Settings(#[from] RuntimeError),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

impl From<reqwest::Error> for HfError {
    fn from(error: reqwest::Error) -> Self {
        // Without the URL, which can carry signed download parameters
        Self::Network(error.without_url().to_string())
    }
}

impl HfError {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::RateLimited { .. } => "rateLimited",
            Self::Gated { .. } => "gated",
            Self::NotFound(_) => "notFound",
            Self::InvalidToken => "invalidToken",
            Self::Http { .. } => "http",
            Self::Network(_) => "network",
            Self::InvalidResponse(_) => "invalidResponse",
            Self::HeaderTooLarge(_) => "headerTooLarge",
            Self::QuantNotFound { .. } => "quantNotFound",
            Self::DiskSpace { .. } => "diskSpace",
            Self::ChecksumMismatch(_) => "checksumMismatch",
            Self::Busy => "busy",
            Self::Cancelled => "cancelled",
            // Why a header could not be read, for the user to tell apart
            Self::Model(error) => match error {
                ModelError::NotGguf => "notGguf",
                ModelError::UnsupportedVersion(_) => "unsupportedVersion",
                ModelError::UnsupportedQuantization(_) => "unsupportedQuantization",
                ModelError::Truncated | ModelError::Corrupt(_) => "corrupt",
                ModelError::Io(_) | ModelError::Task(_) => "model",
            },
            Self::Plan(_) => "plan",
            Self::Library(_) => "library",
            Self::Settings(RuntimeError::Keyring(_)) => "keyring",
            Self::Settings(_) => "settings",
            Self::Io(_) => "io",
        }
    }

    // Recovers an error that crossed a `Read` implementation as an I/O error
    // The file itself cannot run on llama.cpp, unlike failures to reach or read it
    pub fn is_incompatible(&self) -> bool {
        matches!(
            self,
            Self::Model(
                ModelError::NotGguf
                    | ModelError::UnsupportedVersion(_)
                    | ModelError::UnsupportedQuantization(_)
            )
        )
    }

    pub fn from_model(error: ModelError) -> Self {
        match error {
            ModelError::Io(io) if io.get_ref().is_some_and(|e| e.is::<HfError>()) => io
                .into_inner()
                .and_then(|e| e.downcast::<HfError>().ok())
                .map_or_else(|| Self::Network("read failed".into()), |e| *e),
            other => Self::Model(other),
        }
    }
}

impl Serialize for HfError {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut state = serializer.serialize_struct("HfError", 4)?;
        state.serialize_field("kind", self.kind())?;
        state.serialize_field("message", &self.to_string())?;
        // Where to accept a gated repo's license
        let url = match self {
            Self::Gated { url, .. } => Some(url.as_str()),
            _ => None,
        };
        state.serialize_field("url", &url)?;
        let retry = match self {
            Self::RateLimited { retry_after_secs } => *retry_after_secs,
            _ => None,
        };
        state.serialize_field("retryAfterSecs", &retry)?;
        state.end()
    }
}
