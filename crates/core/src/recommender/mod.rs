mod budget;
mod ggml;
mod plan;
mod profile;
mod summary;
mod tiers;
mod usability;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use serde::Serialize;
use serde::ser::SerializeStruct;

use crate::backends;
use crate::benchmark::{BackendKey, DiskStore, MachineKey, ModelKey, TuningKey, TuningStore};
use crate::hardware::{HardwareInfo, disk_for};
use crate::model::{self, ModelError};

pub use budget::{DiskBudget, GpuBudget, MeasuredThreads, MemoryBudget};
pub use plan::{DeviceMode, Plan, PlanStatus, plan_for_context, recommend};
pub use profile::ModelProfile;
pub use summary::{LimitedBy, SizeLimits, size_limits};
pub use tiers::{Tier, Tiers};
pub use usability::{Usability, UsabilityLevel};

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
    summary: ModelSummary,
}

// How a model describes itself in its header
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelSummary {
    pub name: Option<String>,
    pub quantization: Option<String>,
}

impl ProfileCache {
    pub(crate) fn get_or_load(&self, path: &Path) -> Result<Arc<ModelProfile>, RecommendError> {
        self.load(path).map(|(profile, _)| profile)
    }

    fn load(&self, path: &Path) -> Result<(Arc<ModelProfile>, ModelSummary), RecommendError> {
        let metadata = std::fs::metadata(path).map_err(ModelError::from)?;
        let size = metadata.len();
        let modified = metadata.modified().ok();

        if let Ok(cache) = self.0.lock()
            && let Some(entry) = cache.get(path)
            && entry.size == size
            && entry.modified == modified
        {
            return Ok((Arc::clone(&entry.profile), entry.summary.clone()));
        }

        let parsed = model::load(path)?;
        let profile = Arc::new(ModelProfile::from_parsed(&parsed)?);
        let summary = ModelSummary {
            name: parsed.info.name,
            quantization: parsed.info.quantization.map(|q| q.name),
        };
        if let Ok(mut cache) = self.0.lock() {
            cache.insert(
                path.to_path_buf(),
                CachedProfile {
                    size,
                    modified,
                    profile: Arc::clone(&profile),
                    summary: summary.clone(),
                },
            );
        }
        Ok((profile, summary))
    }
}

// What the planner needs to know about the backend that would run the model
#[derive(Debug, Clone)]
pub struct PlanBackend {
    pub supports_gpu: bool,
    // Whether it can keep experts on the CPU while the rest of their layer is on the GPU
    pub places_experts: bool,
    // None when no backend was found
    pub key: Option<BackendKey>,
}

pub fn build_plan(
    cache: &ProfileCache,
    tuning: &TuningStore,
    disks: &DiskStore,
    path: &Path,
    context: Option<u64>,
    backend: PlanBackend,
) -> Result<Plan, RecommendError> {
    let profile = cache.get_or_load(path)?;
    // Hardware is re-read every time because free RAM and VRAM change
    let hardware = HardwareInfo::collect();
    plan_profile(&profile, &hardware, tuning, disks, path, context, backend)
}

// The recommended plan plus how the model describes itself, for hardware that was already read
pub fn plan_with_summary(
    cache: &ProfileCache,
    hardware: &HardwareInfo,
    tuning: &TuningStore,
    disks: &DiskStore,
    path: &Path,
    backend: PlanBackend,
) -> Result<(Plan, ModelSummary), RecommendError> {
    let (profile, summary) = cache.load(path)?;
    let plan = plan_profile(&profile, hardware, tuning, disks, path, None, backend)?;
    Ok((plan, summary))
}

fn plan_profile(
    profile: &ModelProfile,
    hardware: &HardwareInfo,
    tuning: &TuningStore,
    disks: &DiskStore,
    path: &Path,
    context: Option<u64>,
    backend: PlanBackend,
) -> Result<Plan, RecommendError> {
    let key = backend.key.clone();
    let mut budget = current_budget(hardware, backend, tuning, disks, path)?;
    budget.measured_threads = tuning_key(hardware, key, path)
        .and_then(|key| tuning.best(&key))
        .map(|best| MeasuredThreads {
            threads: best.threads,
            tokens_per_second: best.generation_tokens_per_second,
        });
    Ok(match context {
        Some(context) => plan_for_context(profile, &budget, context),
        None => recommend(profile, &budget),
    })
}

// What this machine can give a model now. `location` is where the model is or would be saved
pub fn current_budget(
    hardware: &HardwareInfo,
    backend: PlanBackend,
    tuning: &TuningStore,
    disks: &DiskStore,
    location: &Path,
) -> Result<MemoryBudget, RecommendError> {
    let mut budget = MemoryBudget::from_hardware(hardware)?;
    if let (Some(machine), Some(key)) = (MachineKey::from_hardware(hardware), &backend.key) {
        budget.measured_bandwidth = tuning.bandwidth(&machine, key);
        budget.vram_bandwidth = tuning.vram_bandwidth(&machine, key);
    }
    budget.expert_placement = backend.places_experts;
    if let Some(disk) = disk_for(&hardware.disks, location) {
        budget.disk = DiskBudget {
            kind: disk.kind,
            random_bytes_per_second: disks.get(disk).map(|s| s.random_bytes_per_second),
        };
    }
    Ok(if backend.supports_gpu {
        budget
    } else {
        budget.for_cpu_only_backend(backends::suggested_gpu_variant(&hardware.gpus))
    })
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
