use std::collections::VecDeque;
use std::sync::Mutex;

use serde::Serialize;

pub const LOG_CAPACITY: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum LogStream {
    Stdout,
    Stderr,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LogLine {
    pub stream: LogStream,
    pub text: String,
}

#[derive(Debug, Default)]
pub struct LogBuffer(Mutex<VecDeque<LogLine>>);

impl LogBuffer {
    pub fn push(&self, line: LogLine) {
        if let Ok(mut lines) = self.0.lock() {
            if lines.len() == LOG_CAPACITY {
                lines.pop_front();
            }
            lines.push_back(line);
        }
    }

    pub fn snapshot(&self) -> Vec<LogLine> {
        self.0
            .lock()
            .map(|lines| lines.iter().cloned().collect())
            .unwrap_or_default()
    }

    pub fn clear(&self) {
        if let Ok(mut lines) = self.0.lock() {
            lines.clear();
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    OutOfMemory,
    ModelLoadFailed,
    PortInUse,
}

// Ordered: an allocation failure usually also logs "failed to load model"
const PATTERNS: [(Failure, &[&str]); 3] = [
    (
        Failure::OutOfMemory,
        &[
            "out of memory",
            "failed to allocate",
            "cudamalloc failed",
            "erroroutofdevicememory",
            "unable to allocate",
        ],
    ),
    (
        Failure::PortInUse,
        &["address already in use", "couldn't bind", "failed to bind"],
    ),
    (
        Failure::ModelLoadFailed,
        &[
            "failed to load model",
            "error loading model",
            "unable to load model",
        ],
    ),
];

pub fn classify_failure(lines: &[LogLine]) -> Option<Failure> {
    let lowered: Vec<String> = lines.iter().map(|l| l.text.to_lowercase()).collect();
    PATTERNS.iter().find_map(|(failure, needles)| {
        lowered
            .iter()
            .any(|line| needles.iter().any(|n| line.contains(n)))
            .then_some(*failure)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(texts: &[&str]) -> Vec<LogLine> {
        texts
            .iter()
            .map(|t| LogLine {
                stream: LogStream::Stderr,
                text: (*t).into(),
            })
            .collect()
    }

    #[test]
    fn keeps_only_the_last_lines() {
        let buffer = LogBuffer::default();
        for i in 0..LOG_CAPACITY + 10 {
            buffer.push(LogLine {
                stream: LogStream::Stdout,
                text: i.to_string(),
            });
        }
        let snapshot = buffer.snapshot();
        assert_eq!(snapshot.len(), LOG_CAPACITY);
        assert_eq!(snapshot[0].text, "10");
    }

    #[test]
    fn classifies_common_failures() {
        let oom = lines(&[
            "ggml_backend_cuda_buffer_type_alloc_buffer: allocating 4096.00 MiB on device 0: cudaMalloc failed: out of memory",
            "llama_model_load: error loading model: unable to allocate CUDA0 buffer",
        ]);
        assert_eq!(classify_failure(&oom), Some(Failure::OutOfMemory));

        let load = lines(&[
            "llama_model_load: error loading model: invalid magic",
            "main: failed to load model",
        ]);
        assert_eq!(classify_failure(&load), Some(Failure::ModelLoadFailed));

        let port = lines(&["couldn't bind HTTP server socket, hostname: 127.0.0.1, port: 8080"]);
        assert_eq!(classify_failure(&port), Some(Failure::PortInUse));

        assert_eq!(
            classify_failure(&lines(&["main: server is listening"])),
            None
        );
    }
}
