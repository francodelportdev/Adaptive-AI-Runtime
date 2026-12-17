use serde::Serialize;
use sysinfo::{MemoryRefreshKind, RefreshKind, System};

use super::HardwareError;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryInfo {
    pub total_bytes: u64,
    pub available_bytes: u64,
    pub disk_swap: Option<SwapInfo>,
    // None where zram does not exist (non-Linux) or swap could not be read
    pub zram_swap: Option<SwapInfo>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SwapInfo {
    pub total_bytes: u64,
    pub free_bytes: u64,
}

pub fn detect() -> Result<MemoryInfo, HardwareError> {
    let system = System::new_with_specifics(
        RefreshKind::nothing().with_memory(MemoryRefreshKind::everything()),
    )
    .map_err(|e| HardwareError::System(e.to_string()))?;

    let total_bytes = system.total_memory();
    if total_bytes == 0 {
        return Err(HardwareError::System(
            "total memory reported as zero".into(),
        ));
    }

    let (disk_swap, zram_swap) = detect_swap(&system);
    Ok(MemoryInfo {
        total_bytes,
        available_bytes: system.available_memory(),
        disk_swap,
        zram_swap,
    })
}

#[cfg(target_os = "linux")]
fn detect_swap(_system: &System) -> (Option<SwapInfo>, Option<SwapInfo>) {
    match std::fs::read_to_string("/proc/swaps") {
        Ok(content) => {
            let (disk, zram) = parse_proc_swaps(&content);
            (Some(disk), Some(zram))
        }
        Err(_) => (None, None),
    }
}

#[cfg(not(target_os = "linux"))]
fn detect_swap(system: &System) -> (Option<SwapInfo>, Option<SwapInfo>) {
    let disk = SwapInfo {
        total_bytes: system.total_swap(),
        free_bytes: system.free_swap(),
    };
    (Some(disk), None)
}

// Columns: Filename Type Size Used Priority, sizes in KiB
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn parse_proc_swaps(content: &str) -> (SwapInfo, SwapInfo) {
    let mut disk = SwapInfo::default();
    let mut zram = SwapInfo::default();

    for line in content.lines().skip(1) {
        let fields: Vec<&str> = line.split_whitespace().collect();
        let [name, _kind, size, used, ..] = fields.as_slice() else {
            continue;
        };
        let (Ok(size_kib), Ok(used_kib)) = (size.parse::<u64>(), used.parse::<u64>()) else {
            continue;
        };

        let target = if is_zram_device(name) {
            &mut zram
        } else {
            &mut disk
        };
        target.total_bytes += size_kib * 1024;
        target.free_bytes += size_kib.saturating_sub(used_kib) * 1024;
    }
    (disk, zram)
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn is_zram_device(name: &str) -> bool {
    name.strip_prefix("/dev/zram")
        .is_some_and(|rest| !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEADER: &str = "Filename\t\t\t\tType\t\tSize\t\tUsed\t\tPriority\n";

    #[test]
    fn splits_zram_and_disk_swap() {
        let content = format!(
            "{HEADER}/dev/zram0  partition  8000  3000  100\n\
             /dev/nvme0n1p3  partition  4000  1000  -2\n\
             /swapfile  file  2000  0  -3\n"
        );
        let (disk, zram) = parse_proc_swaps(&content);

        assert_eq!(
            zram,
            SwapInfo {
                total_bytes: 8000 * 1024,
                free_bytes: 5000 * 1024
            }
        );
        assert_eq!(
            disk,
            SwapInfo {
                total_bytes: 6000 * 1024,
                free_bytes: 5000 * 1024
            }
        );
    }

    #[test]
    fn handles_no_swap_and_malformed_lines() {
        let (disk, zram) = parse_proc_swaps(HEADER);
        assert_eq!(disk, SwapInfo::default());
        assert_eq!(zram, SwapInfo::default());

        let content = format!("{HEADER}/dev/zram0 partition abc 0 100\nbroken\n");
        assert_eq!(
            parse_proc_swaps(&content),
            (SwapInfo::default(), SwapInfo::default())
        );
    }

    #[test]
    fn recognizes_zram_devices_only() {
        assert!(is_zram_device("/dev/zram0"));
        assert!(is_zram_device("/dev/zram12"));
        assert!(!is_zram_device("/dev/zram"));
        assert!(!is_zram_device("/dev/sda2"));
        assert!(!is_zram_device("/zram0.img"));
    }
}
