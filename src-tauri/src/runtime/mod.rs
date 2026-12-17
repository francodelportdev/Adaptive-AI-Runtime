mod args;
mod chat;
mod error;
mod locator;
mod logs;
mod manager;
mod settings;
mod spawn;
mod sse;

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};

use crate::backends::BackendsState;
use crate::recommender::{PlanStatus, ProfileCache, build_plan};

pub use chat::{ChatEvent, ChatMessage};
pub use error::RuntimeError;
pub use locator::{BINARY_NAME, BackendInfo, DeviceCache, list_devices, probe_version};
pub use logs::LogLine;
pub use manager::{RuntimeManager, RuntimeStatus};
pub use settings::RuntimeSettings;

use args::LaunchConfig;

pub struct SettingsState {
    pub config_dir: PathBuf,
    pub settings: Mutex<RuntimeSettings>,
}

impl SettingsState {
    pub fn load(app: &AppHandle) -> Result<Self, RuntimeError> {
        let config_dir = app
            .path()
            .app_config_dir()
            .map_err(|e| RuntimeError::Settings(e.to_string()))?;
        let settings = RuntimeSettings::load(&config_dir);
        Ok(Self {
            config_dir,
            settings: Mutex::new(settings),
        })
    }

    fn current(&self) -> Result<RuntimeSettings, RuntimeError> {
        self.settings
            .lock()
            .map(|s| s.clone())
            .map_err(|e| RuntimeError::Settings(e.to_string()))
    }
}

// Whether the backend that would run a model can use a GPU; true when it cannot be determined
pub async fn backend_supports_gpu(app: &AppHandle) -> bool {
    let configured = app
        .state::<SettingsState>()
        .current()
        .ok()
        .and_then(|s| s.llama_server_path);
    if configured.is_none()
        && let Some(supported) = app.state::<BackendsState>().active_supports_gpu()
    {
        return supported;
    }
    match locator::unmanaged_path(configured) {
        Some(path) => app.state::<DeviceCache>().has_devices(&path).await,
        None => true,
    }
}

#[tauri::command]
pub async fn get_backend(
    settings: State<'_, SettingsState>,
    backends: State<'_, BackendsState>,
) -> Result<BackendInfo, RuntimeError> {
    let configured = settings.current()?.llama_server_path;
    locator::locate(configured.as_deref(), backends.active_server().as_deref()).await
}

#[tauri::command]
pub fn get_custom_backend_path(
    settings: State<'_, SettingsState>,
) -> Result<Option<PathBuf>, RuntimeError> {
    Ok(settings.current()?.llama_server_path)
}

#[tauri::command]
pub async fn set_backend_path(
    settings: State<'_, SettingsState>,
    backends: State<'_, BackendsState>,
    path: Option<String>,
) -> Result<BackendInfo, RuntimeError> {
    let path = path.map(PathBuf::from);
    // Validate before saving so a broken path is never persisted
    let backend = locator::locate(path.as_deref(), backends.active_server().as_deref()).await;
    if path.is_some() && backend.is_err() {
        return backend;
    }
    let updated = {
        let mut current = settings
            .settings
            .lock()
            .map_err(|e| RuntimeError::Settings(e.to_string()))?;
        current.llama_server_path = path;
        current.clone()
    };
    updated.save(&settings.config_dir)?;
    backend
}

#[tauri::command]
pub async fn start_runtime(
    app: AppHandle,
    manager: State<'_, RuntimeManager>,
    settings: State<'_, SettingsState>,
    backends: State<'_, BackendsState>,
    cache: State<'_, ProfileCache>,
    model_path: String,
    context_size: u64,
) -> Result<RuntimeStatus, RuntimeError> {
    let current = settings.current()?;
    let backend = locator::locate(
        current.llama_server_path.as_deref(),
        backends.active_server().as_deref(),
    )
    .await?;

    let supports_gpu = backend_supports_gpu(&app).await;
    let cache = cache.inner().clone();
    let plan_path = model_path.clone();
    let plan = tauri::async_runtime::spawn_blocking(move || {
        build_plan(
            &cache,
            Path::new(&plan_path),
            Some(context_size),
            supports_gpu,
        )
    })
    .await
    .map_err(|e| RuntimeError::Settings(e.to_string()))??;
    if plan.status == PlanStatus::DoesNotFit {
        return Err(RuntimeError::PlanDoesNotFit);
    }

    manager
        .start(
            &app,
            Path::new(&backend.path),
            Path::new(&model_path),
            LaunchConfig::from(&plan),
            Duration::from_secs(current.health_timeout_secs),
        )
        .await
}

#[tauri::command]
pub async fn stop_runtime(
    app: AppHandle,
    manager: State<'_, RuntimeManager>,
) -> Result<RuntimeStatus, RuntimeError> {
    Ok(manager.stop(&app).await)
}

#[tauri::command]
pub async fn get_runtime_status(
    manager: State<'_, RuntimeManager>,
) -> Result<RuntimeStatus, RuntimeError> {
    Ok(manager.status().await)
}

#[tauri::command]
pub fn get_runtime_logs(manager: State<'_, RuntimeManager>) -> Vec<LogLine> {
    manager.logs()
}

#[tauri::command]
pub async fn chat_send(
    manager: State<'_, RuntimeManager>,
    messages: Vec<ChatMessage>,
    on_event: Channel<ChatEvent>,
) -> Result<(), RuntimeError> {
    chat::stream_chat(&manager, messages, &on_event).await
}

#[tauri::command]
pub fn cancel_chat(manager: State<'_, RuntimeManager>) {
    manager.cancel_generation();
}
