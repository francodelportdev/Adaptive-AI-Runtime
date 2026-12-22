use std::sync::Arc;

use crate::backends::InstallProgress;
use crate::benchmark::BenchmarkProgress;
use crate::hf::DownloadProgress;
use crate::runtime::{LogLine, RuntimeStatus};

pub enum Event<'a> {
    RuntimeState(&'a RuntimeStatus),
    RuntimeLog(&'a LogLine),
    InstallProgress(&'a InstallProgress),
    BenchmarkProgress(&'a BenchmarkProgress),
    DownloadProgress(&'a DownloadProgress),
}

// Called from background tasks, so it must not block
pub type EventHandler = Arc<dyn Fn(Event<'_>) + Send + Sync>;
