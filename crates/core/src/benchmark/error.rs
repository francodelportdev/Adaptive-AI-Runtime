use serde::Serialize;
use serde::ser::SerializeStruct;

use crate::backends::BackendError;
use crate::recommender::RecommendError;
use crate::runtime::RuntimeError;

#[derive(Debug, thiserror::Error)]
pub enum BenchmarkError {
    #[error("a model is loaded")]
    ModelLoaded,
    #[error("another benchmark is running")]
    Busy,
    #[error("benchmark cancelled")]
    Cancelled,
    #[error("llama-bench was not found next to {0}")]
    Unavailable(String),
    #[error("llama-bench failed: {0}")]
    Failed(String),
    #[error("{0} did not finish a run in time")]
    TimedOut(String),
    #[error("the disk that holds the file could not be identified")]
    DiskUnknown,
    #[error("the file is too small to measure the disk; use one of at least 256 MB")]
    FileTooSmall,
    #[error(
        "this disk does not support direct reads, and the file fits in free RAM, so the page cache would distort the result"
    )]
    CacheNotAvoided,
    #[error("thread counts must be greater than zero")]
    InvalidThreads,
    #[error(transparent)]
    Plan(#[from] RecommendError),
    #[error(transparent)]
    Runtime(#[from] RuntimeError),
    #[error(transparent)]
    Backend(#[from] BackendError),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

impl BenchmarkError {
    fn kind(&self) -> &'static str {
        match self {
            Self::ModelLoaded => "modelLoaded",
            Self::Busy => "busy",
            Self::Cancelled => "cancelled",
            Self::Unavailable(_) => "unavailable",
            Self::Failed(_) => "failed",
            Self::TimedOut(_) => "timedOut",
            Self::DiskUnknown => "diskUnknown",
            Self::FileTooSmall => "fileTooSmall",
            Self::CacheNotAvoided => "cacheNotAvoided",
            Self::InvalidThreads => "invalidThreads",
            Self::Plan(_) => "plan",
            Self::Runtime(_) | Self::Backend(_) => "backend",
            Self::Io(_) => "io",
        }
    }
}

impl Serialize for BenchmarkError {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut state = serializer.serialize_struct("BenchmarkError", 2)?;
        state.serialize_field("kind", self.kind())?;
        state.serialize_field("message", &self.to_string())?;
        state.end()
    }
}
