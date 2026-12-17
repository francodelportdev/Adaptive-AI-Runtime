mod args;
mod chat;
mod error;
mod locator;
mod logs;
mod manager;
mod settings;
mod spawn;
mod sse;

pub use args::LaunchConfig;
pub use chat::{ChatEvent, ChatMessage, stream_chat};
pub use error::RuntimeError;
pub use locator::{
    BINARY_NAME, BackendInfo, BackendSource, DeviceCache, list_devices, locate, probe_version,
    unmanaged_path,
};
pub use logs::LogLine;
pub use manager::{RuntimeManager, RuntimeStatus};
pub use settings::{RuntimeSettings, SettingsState};
pub(crate) use spawn::Spawner;
