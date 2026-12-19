use std::path::{Path, PathBuf};
use std::sync::Arc;

use adaptive_runtime_core::Engine;
use adaptive_runtime_core::backends::{BackendError, Catalog, Registry};
use adaptive_runtime_core::benchmark::{BackendComparison, BenchmarkError, ThreadBenchmark};
use adaptive_runtime_core::hardware::HardwareInfo;
use adaptive_runtime_core::model::{self, ModelAnalysis, ModelError};
use adaptive_runtime_core::recommender::{Plan, RecommendError};
use adaptive_runtime_core::runtime::{
    BackendInfo, ChatEvent, ChatMessage, LogLine, RuntimeError, RuntimeStatus,
};
use adaptive_runtime_server::LocalApiSettings;
use serde::Serialize;
use tauri::State;
use tauri::async_runtime::spawn_blocking;
use tauri::ipc::Channel;

use crate::local_api::{LocalApi, LocalApiError, LocalApiStatus};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandError {
    message: String,
}

#[tauri::command]
pub async fn get_hardware_info() -> Result<HardwareInfo, CommandError> {
    spawn_blocking(HardwareInfo::collect)
        .await
        .map_err(|e| CommandError {
            message: e.to_string(),
        })
}

#[tauri::command]
pub async fn analyze_model(path: PathBuf) -> Result<ModelAnalysis, ModelError> {
    spawn_blocking(move || model::analyze(&path))
        .await
        .map_err(|e| ModelError::Task(e.to_string()))?
}

#[tauri::command]
pub async fn recommend_plan(
    engine: State<'_, Arc<Engine>>,
    model_path: String,
) -> Result<Plan, RecommendError> {
    engine.recommend_plan(Path::new(&model_path)).await
}

#[tauri::command]
pub async fn evaluate_plan(
    engine: State<'_, Arc<Engine>>,
    model_path: String,
    context_size: u64,
) -> Result<Plan, RecommendError> {
    engine
        .evaluate_plan(Path::new(&model_path), context_size)
        .await
}

#[tauri::command]
pub async fn get_backend_catalog(
    engine: State<'_, Arc<Engine>>,
    refresh: bool,
) -> Result<Catalog, BackendError> {
    engine.backend_catalog(refresh).await
}

#[tauri::command]
pub fn get_installed_backends(engine: State<'_, Arc<Engine>>) -> Result<Registry, BackendError> {
    engine.installed_backends()
}

#[tauri::command]
pub async fn install_backend(
    engine: State<'_, Arc<Engine>>,
    variant: String,
    activate: bool,
) -> Result<Registry, BackendError> {
    engine.install_backend(variant, activate).await
}

#[tauri::command]
pub fn cancel_backend_install(engine: State<'_, Arc<Engine>>) {
    engine.cancel_backend_install();
}

#[tauri::command]
pub fn set_active_backend(
    engine: State<'_, Arc<Engine>>,
    id: String,
) -> Result<Registry, BackendError> {
    engine.set_active_backend(&id)
}

#[tauri::command]
pub async fn uninstall_backend(
    engine: State<'_, Arc<Engine>>,
    id: String,
) -> Result<Registry, BackendError> {
    engine.uninstall_backend(&id).await
}

#[tauri::command]
pub async fn benchmark_threads(
    engine: State<'_, Arc<Engine>>,
    model_path: String,
) -> Result<ThreadBenchmark, BenchmarkError> {
    engine.benchmark_threads(Path::new(&model_path), None).await
}

#[tauri::command]
pub async fn compare_backend(
    engine: State<'_, Arc<Engine>>,
    id: String,
    model_path: String,
) -> Result<BackendComparison, BenchmarkError> {
    engine.compare_backend(&id, Path::new(&model_path)).await
}

#[tauri::command]
pub fn cancel_benchmark(engine: State<'_, Arc<Engine>>) {
    engine.cancel_benchmark();
}

#[tauri::command]
pub async fn get_backend(engine: State<'_, Arc<Engine>>) -> Result<BackendInfo, RuntimeError> {
    engine.backend().await
}

#[tauri::command]
pub fn get_custom_backend_path(
    engine: State<'_, Arc<Engine>>,
) -> Result<Option<PathBuf>, RuntimeError> {
    engine.custom_backend_path()
}

#[tauri::command]
pub async fn set_backend_path(
    engine: State<'_, Arc<Engine>>,
    path: Option<PathBuf>,
) -> Result<BackendInfo, RuntimeError> {
    engine.set_backend_path(path).await
}

#[tauri::command]
pub async fn start_runtime(
    engine: State<'_, Arc<Engine>>,
    model_path: String,
    context_size: u64,
) -> Result<RuntimeStatus, RuntimeError> {
    engine.start(Path::new(&model_path), context_size).await
}

#[tauri::command]
pub async fn stop_runtime(engine: State<'_, Arc<Engine>>) -> Result<RuntimeStatus, RuntimeError> {
    Ok(engine.stop().await)
}

#[tauri::command]
pub async fn get_runtime_status(
    engine: State<'_, Arc<Engine>>,
) -> Result<RuntimeStatus, RuntimeError> {
    Ok(engine.status().await)
}

#[tauri::command]
pub fn get_runtime_logs(engine: State<'_, Arc<Engine>>) -> Vec<LogLine> {
    engine.logs()
}

#[tauri::command]
pub async fn chat_send(
    engine: State<'_, Arc<Engine>>,
    messages: Vec<ChatMessage>,
    on_event: Channel<ChatEvent>,
) -> Result<(), RuntimeError> {
    engine
        .chat(messages, |event| {
            on_event
                .send(event)
                .map_err(|e| RuntimeError::Http(format!("could not reach the window: {e}")))
        })
        .await
}

#[tauri::command]
pub fn cancel_chat(engine: State<'_, Arc<Engine>>) {
    engine.cancel_chat();
}

#[tauri::command]
pub async fn get_local_api(api: State<'_, LocalApi>) -> Result<LocalApiStatus, LocalApiError> {
    api.status().await
}

#[tauri::command]
pub async fn set_local_api(
    api: State<'_, LocalApi>,
    settings: LocalApiSettings,
) -> Result<LocalApiStatus, LocalApiError> {
    api.apply(settings).await
}
