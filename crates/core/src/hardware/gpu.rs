use nvml_wrapper::{Nvml, cuda_driver_version_major};
use serde::Serialize;

use super::HardwareError;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuInfo {
    pub vendor: GpuVendor,
    pub name: Option<String>,
    pub memory_type: GpuMemoryType,
    pub vram_total_bytes: Option<u64>,
    pub vram_available_bytes: Option<u64>,
    pub source: GpuSource,
    // Only known when the NVIDIA driver answers through NVML
    pub cuda: Option<CudaSupport>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CudaSupport {
    pub driver_major: Option<u32>,
    pub compute_capability: Option<(u32, u32)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum GpuVendor {
    Nvidia,
    Amd,
    Intel,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum GpuMemoryType {
    Dedicated,
    Shared,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum GpuSource {
    Nvml,
    Sysfs,
}

const PCI_VENDOR_NVIDIA: u16 = 0x10de;
const PCI_VENDOR_AMD: u16 = 0x1002;
const PCI_VENDOR_INTEL: u16 = 0x8086;

impl GpuVendor {
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    fn from_pci_id(id: u16) -> Self {
        match id {
            PCI_VENDOR_NVIDIA => Self::Nvidia,
            PCI_VENDOR_AMD => Self::Amd,
            PCI_VENDOR_INTEL => Self::Intel,
            _ => Self::Other,
        }
    }
}

pub fn detect() -> Result<Vec<GpuInfo>, HardwareError> {
    let mut gpus = detect_nvidia()?;
    let has_nvml_data = !gpus.is_empty();
    gpus.extend(platform::detect(has_nvml_data)?);
    Ok(gpus)
}

fn detect_nvidia() -> Result<Vec<GpuInfo>, HardwareError> {
    // NVML is loaded at runtime; a missing driver just means no NVIDIA data
    let Ok(nvml) = Nvml::init() else {
        return Ok(Vec::new());
    };

    let driver_major = nvml
        .sys_cuda_driver_version()
        .ok()
        .and_then(|v| u32::try_from(cuda_driver_version_major(v)).ok());

    (0..nvml.device_count()?)
        .map(|index| {
            let device = nvml.device_by_index(index)?;
            let memory = device.memory_info()?;
            Ok(GpuInfo {
                vendor: GpuVendor::Nvidia,
                name: device.name().ok(),
                memory_type: GpuMemoryType::Dedicated,
                vram_total_bytes: Some(memory.total),
                vram_available_bytes: Some(memory.free),
                source: GpuSource::Nvml,
                cuda: Some(CudaSupport {
                    driver_major,
                    compute_capability: device.cuda_compute_capability().ok().and_then(|c| {
                        Some((u32::try_from(c.major).ok()?, u32::try_from(c.minor).ok()?))
                    }),
                }),
            })
        })
        .collect()
}

#[cfg(target_os = "linux")]
mod platform {
    use std::fs;
    use std::path::Path;

    use super::super::sysfs::{parse_hex_u16, parse_u64, read_trimmed};
    use super::{GpuInfo, GpuMemoryType, GpuSource, GpuVendor, HardwareError};

    const DRM_PATH: &str = "/sys/class/drm";
    const PCI_IDS_PATHS: [&str; 2] = ["/usr/share/hwdata/pci.ids", "/usr/share/misc/pci.ids"];

    pub fn detect(skip_nvidia: bool) -> Result<Vec<GpuInfo>, HardwareError> {
        let entries = match fs::read_dir(DRM_PATH) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e.into()),
        };

        let pci_ids = PCI_IDS_PATHS
            .iter()
            .find_map(|path| fs::read_to_string(path).ok());

        let mut card_names: Vec<String> = entries
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| is_card_entry(name))
            .collect();
        card_names.sort();

        let mut gpus = Vec::new();
        for card in card_names {
            let device_dir = Path::new(DRM_PATH).join(&card).join("device");
            let Some(vendor_id) = read_trimmed(&device_dir.join("vendor"))?
                .as_deref()
                .and_then(parse_hex_u16)
            else {
                continue;
            };
            let vendor = GpuVendor::from_pci_id(vendor_id);
            if skip_nvidia && vendor == GpuVendor::Nvidia {
                continue;
            }

            let device_id = read_trimmed(&device_dir.join("device"))?
                .as_deref()
                .and_then(parse_hex_u16);
            let name = match (pci_ids.as_deref(), device_id) {
                (Some(db), Some(device_id)) => lookup_pci_device_name(db, vendor_id, device_id),
                _ => None,
            };

            let vram_total = read_u64(&device_dir.join("mem_info_vram_total"))?;
            let vram_used = read_u64(&device_dir.join("mem_info_vram_used"))?;
            let vram_available = vram_total.zip(vram_used).map(|(t, u)| t.saturating_sub(u));

            gpus.push(GpuInfo {
                vendor,
                name,
                memory_type: memory_type_for(vendor, vram_total.is_some()),
                vram_total_bytes: vram_total,
                vram_available_bytes: vram_available,
                source: GpuSource::Sysfs,
                cuda: None,
            });
        }
        Ok(gpus)
    }

    fn read_u64(path: &Path) -> Result<Option<u64>, HardwareError> {
        Ok(read_trimmed(path)?.as_deref().and_then(parse_u64))
    }

    // Matches "card0" but not connector entries like "card0-HDMI-A-1"
    pub(super) fn is_card_entry(name: &str) -> bool {
        name.strip_prefix("card")
            .is_some_and(|rest| !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()))
    }

    pub(super) fn memory_type_for(vendor: GpuVendor, has_vram_info: bool) -> GpuMemoryType {
        match vendor {
            GpuVendor::Nvidia => GpuMemoryType::Dedicated,
            GpuVendor::Amd if has_vram_info => GpuMemoryType::Dedicated,
            GpuVendor::Intel => GpuMemoryType::Shared,
            _ => GpuMemoryType::Unknown,
        }
    }

    // pci.ids format: vendor lines at column 0, device lines indented with one tab
    pub(super) fn lookup_pci_device_name(db: &str, vendor: u16, device: u16) -> Option<String> {
        let vendor_prefix = format!("{vendor:04x}  ");
        let device_prefix = format!("\t{device:04x}  ");
        let mut in_vendor = false;

        for line in db.lines() {
            if line.starts_with('#') || line.is_empty() {
                continue;
            }
            if !line.starts_with('\t') {
                if in_vendor {
                    return None;
                }
                in_vendor = line.starts_with(&vendor_prefix);
            } else if in_vendor && let Some(name) = line.strip_prefix(&device_prefix) {
                return Some(name.trim().to_owned());
            }
        }
        None
    }
}

#[cfg(not(target_os = "linux"))]
mod platform {
    use super::{GpuInfo, HardwareError};

    pub fn detect(_skip_nvidia: bool) -> Result<Vec<GpuInfo>, HardwareError> {
        Ok(Vec::new())
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::platform::{is_card_entry, lookup_pci_device_name, memory_type_for};
    use super::*;

    const PCI_IDS: &str = "# comment\n\
8086  Intel Corporation\n\
\t1916  Skylake GT2 [HD Graphics 520]\n\
\t\t1028 06f3  Subsystem name\n\
10de  NVIDIA Corporation\n\
\t1c8d  GP107M [GeForce GTX 1050 Mobile]\n";

    #[test]
    fn finds_device_names_in_pci_ids() {
        assert_eq!(
            lookup_pci_device_name(PCI_IDS, 0x8086, 0x1916).as_deref(),
            Some("Skylake GT2 [HD Graphics 520]")
        );
        assert_eq!(
            lookup_pci_device_name(PCI_IDS, 0x10de, 0x1c8d).as_deref(),
            Some("GP107M [GeForce GTX 1050 Mobile]")
        );
    }

    #[test]
    fn does_not_match_device_from_another_vendor() {
        assert_eq!(lookup_pci_device_name(PCI_IDS, 0x8086, 0x1c8d), None);
        assert_eq!(lookup_pci_device_name(PCI_IDS, 0x1002, 0x1916), None);
    }

    #[test]
    fn recognizes_card_entries_only() {
        assert!(is_card_entry("card0"));
        assert!(is_card_entry("card12"));
        assert!(!is_card_entry("card1-eDP-1"));
        assert!(!is_card_entry("renderD128"));
        assert!(!is_card_entry("card"));
    }

    #[test]
    fn classifies_memory_type() {
        assert_eq!(
            memory_type_for(GpuVendor::Intel, false),
            GpuMemoryType::Shared
        );
        assert_eq!(
            memory_type_for(GpuVendor::Amd, true),
            GpuMemoryType::Dedicated
        );
        assert_eq!(
            memory_type_for(GpuVendor::Amd, false),
            GpuMemoryType::Unknown
        );
        assert_eq!(
            memory_type_for(GpuVendor::Other, false),
            GpuMemoryType::Unknown
        );
    }

    #[test]
    fn maps_pci_vendor_ids() {
        assert_eq!(GpuVendor::from_pci_id(0x10de), GpuVendor::Nvidia);
        assert_eq!(GpuVendor::from_pci_id(0x1002), GpuVendor::Amd);
        assert_eq!(GpuVendor::from_pci_id(0x8086), GpuVendor::Intel);
        assert_eq!(GpuVendor::from_pci_id(0x1234), GpuVendor::Other);
    }
}
