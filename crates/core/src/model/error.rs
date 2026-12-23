use serde::ser::SerializeStruct;
use serde::{Serialize, Serializer};

#[derive(Debug, thiserror::Error)]
pub enum ModelError {
    #[error("not a GGUF file")]
    NotGguf,
    #[error("unsupported GGUF version {0}")]
    UnsupportedVersion(u32),
    #[error("uses the {0} quantization, which llama.cpp no longer loads")]
    UnsupportedQuantization(&'static str),
    #[error("file is truncated")]
    Truncated,
    #[error("file is corrupt: {0}")]
    Corrupt(String),
    #[error("I/O error: {0}")]
    Io(std::io::Error),
    #[error("background task failed: {0}")]
    Task(String),
}

impl From<std::io::Error> for ModelError {
    fn from(err: std::io::Error) -> Self {
        if err.kind() == std::io::ErrorKind::UnexpectedEof {
            Self::Truncated
        } else {
            Self::Io(err)
        }
    }
}

impl ModelError {
    pub(crate) fn kind(&self) -> &'static str {
        match self {
            Self::NotGguf => "notGguf",
            Self::UnsupportedVersion(_) => "unsupportedVersion",
            Self::UnsupportedQuantization(_) => "unsupportedQuantization",
            Self::Truncated => "truncated",
            Self::Corrupt(_) => "corrupt",
            Self::Io(_) => "io",
            Self::Task(_) => "task",
        }
    }
}

// Sent to the frontend as { kind, message } so the UI can translate by kind
impl Serialize for ModelError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut state = serializer.serialize_struct("ModelError", 2)?;
        state.serialize_field("kind", self.kind())?;
        state.serialize_field("message", &self.to_string())?;
        state.end()
    }
}
