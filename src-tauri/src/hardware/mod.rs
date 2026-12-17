mod cpu;
mod gpu;
mod memory;
mod storage;
mod sysfs;

use serde::Serialize;

pub use cpu::CpuInfo;
#[cfg(test)]
pub use gpu::GpuSource;
pub use gpu::{CudaSupport, GpuInfo, GpuMemoryType, GpuVendor};
pub use memory::MemoryInfo;
#[cfg(test)]
pub use memory::SwapInfo;
pub use storage::DiskInfo;

#[derive(Debug, thiserror::Error)]
pub enum HardwareError {
    #[error("system information unavailable: {0}")]
    System(String),
    #[error("NVML query failed: {0}")]
    Nvml(#[from] nvml_wrapper::error::NvmlError),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum HardwareSection {
    Cpu,
    Memory,
    Gpu,
    Storage,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SectionError {
    pub section: HardwareSection,
    pub message: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HardwareInfo {
    pub cpu: Option<CpuInfo>,
    pub memory: Option<MemoryInfo>,
    pub gpus: Vec<GpuInfo>,
    pub disks: Vec<DiskInfo>,
    pub errors: Vec<SectionError>,
}

impl HardwareInfo {
    // Each section is collected independently so one failure does not hide the others
    pub fn collect() -> Self {
        let mut errors = Vec::new();
        let mut record = |section, err: HardwareError| {
            errors.push(SectionError {
                section,
                message: err.to_string(),
            })
        };

        let cpu = cpu::detect()
            .map_err(|e| record(HardwareSection::Cpu, e))
            .ok();
        let memory = memory::detect()
            .map_err(|e| record(HardwareSection::Memory, e))
            .ok();
        let gpus = gpu::detect()
            .map_err(|e| record(HardwareSection::Gpu, e))
            .unwrap_or_default();
        let disks = storage::detect()
            .map_err(|e| record(HardwareSection::Storage, e))
            .unwrap_or_default();

        Self {
            cpu,
            memory,
            gpus,
            disks,
            errors,
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandError {
    pub message: String,
}

#[tauri::command]
pub async fn get_hardware_info() -> Result<HardwareInfo, CommandError> {
    tauri::async_runtime::spawn_blocking(HardwareInfo::collect)
        .await
        .map_err(|e| CommandError {
            message: e.to_string(),
        })
}
