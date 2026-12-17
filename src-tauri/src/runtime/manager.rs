use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::Serialize;
use std::process::Command as StdCommand;
use tauri::{AppHandle, Emitter, Runtime};
use tokio::io::{AsyncBufReadExt, AsyncRead, BufReader};
use tokio::sync::{Mutex, Notify};

use super::args::{LOCALHOST, LaunchConfig, build_args};
use super::error::{ErrorPayload, RuntimeError};
use super::logs::{Failure, LogBuffer, LogLine, LogStream, classify_failure};
use super::spawn::{ManagedChild, Spawner};

pub const STATE_EVENT: &str = "runtime-state";
pub const LOG_EVENT: &str = "runtime-log";

const POLL_INTERVAL: Duration = Duration::from_millis(500);
const HEALTH_REQUEST_TIMEOUT: Duration = Duration::from_secs(2);
const STOP_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RuntimeState {
    Stopped,
    Starting,
    Loading,
    Ready,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LoadedModel {
    pub name: String,
    pub path: String,
    pub context_size: u64,
    pub gpu_layers: u64,
    pub threads: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeStatus {
    pub state: RuntimeState,
    pub model: Option<LoadedModel>,
    pub port: Option<u16>,
    pub error: Option<ErrorPayload>,
}

impl RuntimeStatus {
    fn stopped() -> Self {
        Self {
            state: RuntimeState::Stopped,
            model: None,
            port: None,
            error: None,
        }
    }
}

struct Inner {
    // Bumped on every start and stop so background tasks of an old process exit
    session: u64,
    child: Option<ManagedChild>,
    backend: Option<PathBuf>,
    status: RuntimeStatus,
}

#[derive(Clone)]
pub struct RuntimeManager {
    inner: Arc<Mutex<Inner>>,
    logs: Arc<LogBuffer>,
    generation: Arc<std::sync::Mutex<Option<Arc<Notify>>>>,
    pub client: reqwest::Client,
    spawner: Spawner,
}

impl RuntimeManager {
    pub fn new() -> Result<Self, RuntimeError> {
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(5))
            .no_proxy()
            .build()?;
        Ok(Self {
            inner: Arc::new(Mutex::new(Inner {
                session: 0,
                child: None,
                backend: None,
                status: RuntimeStatus::stopped(),
            })),
            logs: Arc::new(LogBuffer::default()),
            generation: Arc::default(),
            client,
            spawner: Spawner::new(tauri::async_runtime::handle().inner().clone())?,
        })
    }

    pub async fn status(&self) -> RuntimeStatus {
        self.inner.lock().await.status.clone()
    }

    pub fn logs(&self) -> Vec<LogLine> {
        self.logs.snapshot()
    }

    pub async fn running_backend(&self) -> Option<PathBuf> {
        let inner = self.inner.lock().await;
        inner.child.as_ref().and(inner.backend.clone())
    }

    pub async fn ready_port(&self) -> Result<u16, RuntimeError> {
        let inner = self.inner.lock().await;
        match (inner.status.state, inner.status.port) {
            (RuntimeState::Ready, Some(port)) => Ok(port),
            _ => Err(RuntimeError::NotRunning),
        }
    }

    pub async fn start<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        backend: &Path,
        model: &Path,
        config: LaunchConfig,
        health_timeout: Duration,
    ) -> Result<RuntimeStatus, RuntimeError> {
        self.stop(app).await;
        self.logs.clear();

        let port = free_port()?;
        let mut command = StdCommand::new(backend);
        command
            .args(build_args(model, &config, port))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut managed = self.spawner.spawn(command).await?;
        let child = &mut managed.child;

        if let Some(stdout) = child.stdout.take() {
            self.spawn_log_reader(app, stdout, LogStream::Stdout);
        }
        if let Some(stderr) = child.stderr.take() {
            self.spawn_log_reader(app, stderr, LogStream::Stderr);
        }

        let status = RuntimeStatus {
            state: RuntimeState::Starting,
            model: Some(LoadedModel {
                name: model
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                path: model.to_string_lossy().into_owned(),
                context_size: config.context_size,
                gpu_layers: config.gpu_layers,
                threads: config.threads,
            }),
            port: Some(port),
            error: None,
        };

        let session = {
            let mut inner = self.inner.lock().await;
            inner.session += 1;
            inner.child = Some(managed);
            inner.backend = Some(backend.to_path_buf());
            inner.status = status.clone();
            inner.session
        };
        emit_state(app, &status);

        let manager = self.clone();
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            manager.supervise(&app, session, port, health_timeout).await;
        });
        Ok(status)
    }

    pub async fn stop<R: Runtime>(&self, app: &AppHandle<R>) -> RuntimeStatus {
        self.cancel_generation();
        let child = {
            let mut inner = self.inner.lock().await;
            inner.session += 1;
            inner.status = RuntimeStatus::stopped();
            inner.child.take()
        };
        if let Some(child) = child {
            kill(child).await;
        }
        let status = RuntimeStatus::stopped();
        emit_state(app, &status);
        status
    }

    // Used on app exit, where no events need to reach the closing window
    pub async fn shutdown(&self) {
        self.cancel_generation();
        let child = self.inner.lock().await.child.take();
        if let Some(child) = child {
            kill(child).await;
        }
    }

    pub fn begin_generation(&self) -> Arc<Notify> {
        let notify = Arc::new(Notify::new());
        if let Ok(mut current) = self.generation.lock() {
            *current = Some(Arc::clone(&notify));
        }
        notify
    }

    pub fn cancel_generation(&self) {
        if let Ok(mut current) = self.generation.lock()
            && let Some(notify) = current.take()
        {
            notify.notify_one();
        }
    }

    fn spawn_log_reader<R: Runtime, S>(&self, app: &AppHandle<R>, stream: S, kind: LogStream)
    where
        S: AsyncRead + Unpin + Send + 'static,
    {
        let logs = Arc::clone(&self.logs);
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            let mut lines = BufReader::new(stream).lines();
            while let Ok(Some(text)) = lines.next_line().await {
                let line = LogLine { stream: kind, text };
                // Emit failures only mean the window is gone; the buffer still has the line
                let _ = app.emit(LOG_EVENT, &line);
                logs.push(line);
            }
        });
    }

    async fn supervise<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        session: u64,
        port: u16,
        health_timeout: Duration,
    ) {
        let started = Instant::now();
        let health_url = format!("http://{LOCALHOST}:{port}/health");

        loop {
            tokio::time::sleep(POLL_INTERVAL).await;

            let state = {
                let mut inner = self.inner.lock().await;
                if inner.session != session {
                    return;
                }
                let exit = match inner.child.as_mut().map(|managed| managed.child.try_wait()) {
                    Some(Ok(Some(exit))) => Some(exit.code()),
                    Some(Err(_)) | None => Some(None),
                    Some(Ok(None)) => None,
                };
                if let Some(code) = exit {
                    inner.child = None;
                    // Give the log readers a moment to drain the last lines
                    drop(inner);
                    tokio::time::sleep(POLL_INTERVAL).await;
                    let error = match classify_failure(&self.logs.snapshot()) {
                        Some(Failure::OutOfMemory) => RuntimeError::OutOfMemory,
                        Some(Failure::ModelLoadFailed) => RuntimeError::ModelLoadFailed,
                        Some(Failure::PortInUse) => RuntimeError::PortInUse,
                        None => RuntimeError::ExitedUnexpectedly(code),
                    };
                    self.fail(app, session, &error).await;
                    return;
                }
                inner.status.state
            };

            if state == RuntimeState::Ready {
                continue;
            }
            if started.elapsed() > health_timeout {
                let error = RuntimeError::HealthTimeout(health_timeout.as_secs());
                let child = self.inner.lock().await.child.take();
                if let Some(child) = child {
                    kill(child).await;
                }
                self.fail(app, session, &error).await;
                return;
            }

            let next = match self
                .client
                .get(&health_url)
                .timeout(HEALTH_REQUEST_TIMEOUT)
                .send()
                .await
            {
                Ok(response) if response.status().is_success() => RuntimeState::Ready,
                // 503 while the model is loading
                Ok(_) => RuntimeState::Loading,
                Err(_) => RuntimeState::Starting,
            };
            if next != state {
                let mut inner = self.inner.lock().await;
                if inner.session != session {
                    return;
                }
                inner.status.state = next;
                emit_state(app, &inner.status);
            }
        }
    }

    async fn fail<R: Runtime>(&self, app: &AppHandle<R>, session: u64, error: &RuntimeError) {
        let mut inner = self.inner.lock().await;
        if inner.session != session {
            return;
        }
        inner.status.state = RuntimeState::Error;
        inner.status.port = None;
        inner.status.error = Some(error.payload());
        emit_state(app, &inner.status);
    }
}

async fn kill(mut managed: ManagedChild) {
    let _ = managed.child.start_kill();
    // Reap the process so it does not linger as a zombie
    let _ = tokio::time::timeout(STOP_TIMEOUT, managed.child.wait()).await;
}

fn emit_state<R: Runtime>(app: &AppHandle<R>, status: &RuntimeStatus) {
    let _ = app.emit(STATE_EVENT, status);
}

// The OS picks a free port; it is released right before llama-server binds it
fn free_port() -> Result<u16, RuntimeError> {
    let listener = TcpListener::bind((LOCALHOST, 0))?;
    Ok(listener.local_addr()?.port())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_a_bindable_localhost_port() {
        let port = free_port().expect("port");
        assert!(port > 0);
        assert!(TcpListener::bind((LOCALHOST, port)).is_ok());
    }
}
