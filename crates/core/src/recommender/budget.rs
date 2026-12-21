use crate::benchmark::MeasuredBandwidth;
use crate::hardware::{DiskType, GpuMemoryType, HardwareInfo};

use super::RecommendError;

pub const MIB: u64 = 1024 * 1024;
pub const GIB: u64 = 1024 * MIB;

// Kept free for the OS and other apps while the model runs
pub const RAM_SAFETY_RESERVE: u64 = GIB;
// Kept free for the OS in the "close other apps" scenario
pub const RAM_CLOSE_APPS_RESERVE: u64 = 2 * GIB;
// Driver and compute context allocated on the GPU before any model data
pub const VRAM_DRIVER_RESERVE: u64 = 600 * MIB;

#[derive(Debug, Clone, PartialEq)]
pub struct MemoryBudget {
    pub ram_total: u64,
    pub ram_available: u64,
    pub ram_budget: u64,
    pub ram_budget_if_closed: u64,
    pub swap_bytes: u64,
    pub gpu: GpuBudget,
    pub threads: Option<usize>,
    pub measured_threads: Option<MeasuredThreads>,
    // Memory bandwidth implied by a speed measurement on this machine and backend
    pub measured_bandwidth: Option<MeasuredBandwidth>,
    // Bytes per second, from a measurement that used the GPU
    pub vram_bandwidth: Option<f64>,
    // The disk that holds the model
    pub disk: DiskBudget,
    // Whether the backend can keep experts on the CPU while their layer is on the GPU
    pub expert_placement: bool,
    // Active energy preference, when it slows the CPU down
    pub power_saving: Option<&'static str>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DiskBudget {
    pub kind: DiskType,
    // None until the disk is measured
    pub random_bytes_per_second: Option<f64>,
}

impl DiskBudget {
    pub const UNKNOWN: Self = Self {
        kind: DiskType::Unknown,
        random_bytes_per_second: None,
    };
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MeasuredThreads {
    pub threads: usize,
    pub tokens_per_second: f64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GpuBudget {
    // Dedicated VRAM with a known free amount
    Dedicated { available: u64, budget: u64 },
    // Only integrated or unknown GPUs: CPU-only for now
    NotUsable,
    // The GPU would be used, but the active backend was built without GPU support
    BackendCpuOnly { suggested: &'static str },
}

impl GpuBudget {
    pub fn vram_budget(&self) -> Option<u64> {
        match self {
            Self::Dedicated { budget, .. } => Some(*budget),
            Self::NotUsable | Self::BackendCpuOnly { .. } => None,
        }
    }
}

impl MemoryBudget {
    // `suggested` is the backend variant that would enable the GPU
    pub fn for_cpu_only_backend(mut self, suggested: &'static str) -> Self {
        if self.gpu.vram_budget().is_some() {
            self.gpu = GpuBudget::BackendCpuOnly { suggested };
        }
        self
    }

    pub fn from_hardware(hardware: &HardwareInfo) -> Result<Self, RecommendError> {
        let memory = hardware
            .memory
            .as_ref()
            .ok_or(RecommendError::HardwareUnavailable)?;

        // Multi-GPU splitting is not planned yet, so only the GPU with most free VRAM counts
        let best_gpu = hardware
            .gpus
            .iter()
            .filter(|gpu| gpu.memory_type == GpuMemoryType::Dedicated)
            .filter_map(|gpu| gpu.vram_available_bytes)
            .max();
        let gpu = match best_gpu {
            Some(available) => GpuBudget::Dedicated {
                available,
                budget: available.saturating_sub(VRAM_DRIVER_RESERVE),
            },
            None => GpuBudget::NotUsable,
        };

        let swap_bytes = [memory.disk_swap, memory.zram_swap]
            .into_iter()
            .flatten()
            .map(|swap| swap.total_bytes)
            .sum();

        Ok(Self {
            ram_total: memory.total_bytes,
            ram_available: memory.available_bytes,
            ram_budget: memory.available_bytes.saturating_sub(RAM_SAFETY_RESERVE),
            ram_budget_if_closed: memory.total_bytes.saturating_sub(RAM_CLOSE_APPS_RESERVE),
            swap_bytes,
            gpu,
            threads: hardware.cpu.as_ref().and_then(|cpu| cpu.physical_cores),
            measured_threads: None,
            measured_bandwidth: None,
            vram_bandwidth: None,
            disk: DiskBudget::UNKNOWN,
            expert_placement: false,
            power_saving: hardware
                .power
                .as_ref()
                .and_then(|power| power.saving_preference()),
        })
    }
}
