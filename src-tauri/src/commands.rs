use std::path::{Path, PathBuf};
use std::sync::Arc;

use adaptive_runtime_core::backends::{BackendError, Catalog, Registry};
use adaptive_runtime_core::benchmark::{
    BackendComparison, BenchmarkError, DiskBenchmark, SavedComparison, ThreadBenchmark,
};
use adaptive_runtime_core::hardware::HardwareInfo;
use adaptive_runtime_core::hf::{
    CuratedModel, CuratedPick, DownloadProgress, HfError, PartialDownload, QuantPriority,
    QuickPlan, RepoPlans, RepoSummary, SearchFilters,
};
use adaptive_runtime_core::library::{LibraryError, ModelEntry, RemovedModel};
use adaptive_runtime_core::model::{self, ModelAnalysis, ModelError};
use adaptive_runtime_core::recommender::{Plan, RecommendError};
use adaptive_runtime_core::runtime::{
    BackendInfo, ChatEvent, ChatMessage, LogLine, RuntimeError, RuntimeStatus,
};
use adaptive_runtime_core::{Engine, MachineSummary, ModelOverview};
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
pub async fn benchmark_disk(
    engine: State<'_, Arc<Engine>>,
    file_path: String,
) -> Result<DiskBenchmark, BenchmarkError> {
    engine.benchmark_disk(Path::new(&file_path)).await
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

#[tauri::command]
pub fn list_models(engine: State<'_, Arc<Engine>>) -> Vec<ModelEntry> {
    engine.models()
}

#[tauri::command]
pub async fn remove_model(
    engine: State<'_, Arc<Engine>>,
    id: String,
) -> Result<RemovedModel, LibraryError> {
    engine.remove_model(&id).await
}

#[tauri::command]
pub async fn get_model_overviews(
    engine: State<'_, Arc<Engine>>,
) -> Result<Vec<ModelOverview>, RecommendError> {
    engine.model_overviews().await
}

#[tauri::command]
pub async fn get_backend_comparisons(
    engine: State<'_, Arc<Engine>>,
) -> Result<Vec<SavedComparison>, BenchmarkError> {
    engine.backend_comparisons().await
}

#[tauri::command]
pub async fn hf_search(
    engine: State<'_, Arc<Engine>>,
    query: String,
    filters: SearchFilters,
) -> Result<Vec<RepoSummary>, HfError> {
    engine.hf_search(&query, &filters).await
}

#[tauri::command]
pub async fn hf_quick_plans(
    engine: State<'_, Arc<Engine>>,
    repos: Vec<String>,
) -> Result<Vec<QuickPlan>, HfError> {
    engine.hf_quick_plans(&repos).await
}

#[tauri::command]
pub fn hf_curated() -> Vec<CuratedModel> {
    adaptive_runtime_core::hf::curated()
}

#[tauri::command]
pub async fn hf_curated_picks(engine: State<'_, Arc<Engine>>) -> Result<Vec<CuratedPick>, HfError> {
    engine.curated_picks().await
}

#[tauri::command]
pub async fn get_machine_summary(
    engine: State<'_, Arc<Engine>>,
) -> Result<MachineSummary, RecommendError> {
    engine.machine_summary().await
}

#[tauri::command]
pub async fn hf_plans(engine: State<'_, Arc<Engine>>, repo: String) -> Result<RepoPlans, HfError> {
    engine.hf_plans(&repo, None).await
}

// Resolves when the download ends; progress arrives as events
#[tauri::command]
pub async fn hf_download(
    engine: State<'_, Arc<Engine>>,
    repo: String,
    quant: String,
) -> Result<ModelEntry, HfError> {
    engine.hf_download(&repo, &quant).await
}

#[tauri::command]
pub async fn hf_resume(engine: State<'_, Arc<Engine>>, id: String) -> Result<ModelEntry, HfError> {
    engine.hf_resume(&id).await
}

#[tauri::command]
pub fn hf_cancel_download(engine: State<'_, Arc<Engine>>) {
    engine.hf_cancel_download();
}

#[tauri::command]
pub fn hf_active_download(engine: State<'_, Arc<Engine>>) -> Option<DownloadProgress> {
    engine.hf_active_download()
}

#[tauri::command]
pub fn hf_partial_downloads(engine: State<'_, Arc<Engine>>) -> Vec<PartialDownload> {
    engine.hf_partial_downloads()
}

#[tauri::command]
pub fn hf_discard_download(engine: State<'_, Arc<Engine>>, id: String) -> Result<(), HfError> {
    engine.hf_discard_download(&id)
}

// Never returns the token itself
#[tauri::command]
pub fn get_hf_token_status(engine: State<'_, Arc<Engine>>) -> bool {
    engine.has_hf_token()
}

#[tauri::command]
pub async fn set_hf_token(
    engine: State<'_, Arc<Engine>>,
    token: Option<String>,
) -> Result<bool, RuntimeError> {
    engine.set_hf_token(token).await?;
    Ok(engine.has_hf_token())
}

#[tauri::command]
pub fn get_quant_priority(engine: State<'_, Arc<Engine>>) -> QuantPriority {
    engine.quant_priority()
}

#[tauri::command]
pub fn set_quant_priority(
    engine: State<'_, Arc<Engine>>,
    priority: QuantPriority,
) -> Result<(), RuntimeError> {
    engine.set_quant_priority(priority)
}
