use std::sync::Arc;

use crate::backends::InstallProgress;
use crate::runtime::{LogLine, RuntimeStatus};

pub enum Event<'a> {
    RuntimeState(&'a RuntimeStatus),
    RuntimeLog(&'a LogLine),
    InstallProgress(&'a InstallProgress),
}

// Called from background tasks, so it must not block
pub type EventHandler = Arc<dyn Fn(Event<'_>) + Send + Sync>;
