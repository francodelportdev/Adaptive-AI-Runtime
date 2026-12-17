mod budget;
mod ggml;
mod plan;
mod profile;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use serde::Serialize;
use serde::ser::SerializeStruct;
use tauri::AppHandle;

use crate::backends;
use crate::hardware::HardwareInfo;
use crate::model::{self, ModelError};
use crate::runtime;

pub use budget::MemoryBudget;
pub use plan::{Plan, PlanStatus, plan_for_context, recommend};
pub use profile::ModelProfile;

#[derive(Debug, thiserror::Error)]
pub enum RecommendError {
    #[error(transparent)]
    Model(#[from] ModelError),
    #[error("model metadata is missing {0}")]
    MissingMetadata(&'static str),
    #[error("memory information is unavailable")]
    HardwareUnavailable,
    #[error("context size must be greater than zero")]
    InvalidContext,
    #[error("background task failed: {0}")]
    Task(String),
}

impl RecommendError {
    fn kind(&self) -> &'static str {
        match self {
            Self::Model(_) => "model",
            Self::MissingMetadata(_) => "missingMetadata",
            Self::HardwareUnavailable => "hardwareUnavailable",
            Self::InvalidContext => "invalidContext",
            Self::Task(_) => "task",
        }
    }
}

impl Serialize for RecommendError {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut state = serializer.serialize_struct("RecommendError", 2)?;
        state.serialize_field("kind", self.kind())?;
        state.serialize_field("message", &self.to_string())?;
        state.end()
    }
}

// Profiles keyed by path; size and mtime detect a file replaced on disk
#[derive(Default, Clone)]
pub struct ProfileCache(Arc<Mutex<HashMap<PathBuf, CachedProfile>>>);

struct CachedProfile {
    size: u64,
    modified: Option<SystemTime>,
    profile: Arc<ModelProfile>,
}

impl ProfileCache {
    fn get_or_load(&self, path: &Path) -> Result<Arc<ModelProfile>, RecommendError> {
        let metadata = std::fs::metadata(path).map_err(ModelError::from)?;
        let size = metadata.len();
        let modified = metadata.modified().ok();

        if let Ok(cache) = self.0.lock()
            && let Some(entry) = cache.get(path)
            && entry.size == size
            && entry.modified == modified
        {
            return Ok(Arc::clone(&entry.profile));
        }

        let profile = Arc::new(ModelProfile::from_parsed(&model::load(path)?)?);
        if let Ok(mut cache) = self.0.lock() {
            cache.insert(
                path.to_path_buf(),
                CachedProfile {
                    size,
                    modified,
                    profile: Arc::clone(&profile),
                },
            );
        }
        Ok(profile)
    }
}

pub fn build_plan(
    cache: &ProfileCache,
    path: &Path,
    context: Option<u64>,
    backend_supports_gpu: bool,
) -> Result<Plan, RecommendError> {
    let profile = cache.get_or_load(path)?;
    // Hardware is re-read every time because free RAM and VRAM change
    let hardware = HardwareInfo::collect();
    let mut budget = MemoryBudget::from_hardware(&hardware)?;
    if !backend_supports_gpu {
        budget = budget.for_cpu_only_backend(backends::suggested_gpu_variant(&hardware.gpus));
    }
    Ok(match context {
        Some(context) => plan_for_context(&profile, &budget, context),
        None => recommend(&profile, &budget),
    })
}

async fn run_plan(
    app: &AppHandle,
    cache: ProfileCache,
    path: String,
    context: Option<u64>,
) -> Result<Plan, RecommendError> {
    let supports_gpu = runtime::backend_supports_gpu(app).await;
    tauri::async_runtime::spawn_blocking(move || {
        build_plan(&cache, Path::new(&path), context, supports_gpu)
    })
    .await
    .map_err(|e| RecommendError::Task(e.to_string()))?
}

#[tauri::command]
pub async fn recommend_plan(
    app: AppHandle,
    cache: tauri::State<'_, ProfileCache>,
    model_path: String,
) -> Result<Plan, RecommendError> {
    run_plan(&app, cache.inner().clone(), model_path, None).await
}

#[tauri::command]
pub async fn evaluate_plan(
    app: AppHandle,
    cache: tauri::State<'_, ProfileCache>,
    model_path: String,
    context_size: u64,
) -> Result<Plan, RecommendError> {
    if context_size == 0 {
        return Err(RecommendError::InvalidContext);
    }
    run_plan(&app, cache.inner().clone(), model_path, Some(context_size)).await
}
