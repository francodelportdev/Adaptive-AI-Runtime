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

use crate::backends;
use crate::benchmark::{
    BackendKey, MachineKey, MeasuredBandwidth, ModelKey, TuningKey, TuningStore,
};
use crate::hardware::HardwareInfo;
use crate::model::{self, ModelError};

pub use budget::{GpuBudget, MeasuredThreads, MemoryBudget};
pub use plan::{DeviceMode, Plan, PlanStatus, plan_for_context, recommend};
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
    pub(crate) fn get_or_load(&self, path: &Path) -> Result<Arc<ModelProfile>, RecommendError> {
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

// What the planner needs to know about the backend that would run the model
#[derive(Debug, Clone)]
pub struct PlanBackend {
    pub supports_gpu: bool,
    // None when no backend was found
    pub key: Option<BackendKey>,
}

pub fn build_plan(
    cache: &ProfileCache,
    tuning: &TuningStore,
    path: &Path,
    context: Option<u64>,
    backend: PlanBackend,
) -> Result<Plan, RecommendError> {
    let profile = cache.get_or_load(path)?;
    // Hardware is re-read every time because free RAM and VRAM change
    let hardware = HardwareInfo::collect();
    let mut budget = MemoryBudget::from_hardware(&hardware)?;
    budget.measured_threads = tuning_key(&hardware, backend.key.clone(), path)
        .and_then(|key| tuning.best(&key))
        .map(|best| MeasuredThreads {
            threads: best.threads,
            tokens_per_second: best.generation_tokens_per_second,
        });
    budget.measured_bandwidth = measured_bandwidth(&hardware, backend.key.as_ref(), tuning);
    if !backend.supports_gpu {
        budget = budget.for_cpu_only_backend(backends::suggested_gpu_variant(&hardware.gpus));
    }
    Ok(match context {
        Some(context) => plan_for_context(&profile, &budget, context),
        None => recommend(&profile, &budget),
    })
}

// What this machine can give a model now, for models that are not on disk yet
pub fn current_budget(
    hardware: &HardwareInfo,
    backend: PlanBackend,
    tuning: &TuningStore,
) -> Result<MemoryBudget, RecommendError> {
    let mut budget = MemoryBudget::from_hardware(hardware)?;
    budget.measured_bandwidth = measured_bandwidth(hardware, backend.key.as_ref(), tuning);
    Ok(if backend.supports_gpu {
        budget
    } else {
        budget.for_cpu_only_backend(backends::suggested_gpu_variant(&hardware.gpus))
    })
}

fn measured_bandwidth(
    hardware: &HardwareInfo,
    backend: Option<&BackendKey>,
    tuning: &TuningStore,
) -> Option<MeasuredBandwidth> {
    tuning.bandwidth(&MachineKey::from_hardware(hardware)?, backend?)
}

pub fn tuning_key(
    hardware: &HardwareInfo,
    backend: Option<BackendKey>,
    model: &Path,
) -> Option<TuningKey> {
    Some(TuningKey {
        machine: MachineKey::from_hardware(hardware)?,
        backend: backend?,
        model: ModelKey::from_file(model)?,
    })
}
