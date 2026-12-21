use serde::Serialize;
use sysinfo::{DiskKind, Disks};

use super::HardwareError;

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskInfo {
    pub device: String,
    pub file_system: String,
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub kind: DiskType,
    pub removable: bool,
    pub mount_points: Vec<String>,
    pub mapper: Option<MapperInfo>,
}

// Device-mapper details, so the UI can name e.g. LUKS volumes by their backing partition
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MapperInfo {
    pub encrypted: bool,
    pub backing_devices: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DiskType {
    Ssd,
    Hdd,
    Unknown,
}

impl From<DiskKind> for DiskType {
    fn from(kind: DiskKind) -> Self {
        match kind {
            DiskKind::SSD => Self::Ssd,
            DiskKind::HDD => Self::Hdd,
            DiskKind::Unknown(_) => Self::Unknown,
        }
    }
}

// One mounted filesystem as reported by the OS, before grouping
#[derive(Debug, Clone)]
struct MountEntry {
    device: String,
    mount_point: String,
    file_system: String,
    total_bytes: u64,
    free_bytes: u64,
    kind: DiskType,
    removable: bool,
}

const SYSTEM_MOUNT_POINTS: [&str; 2] = ["/boot", "/boot/efi"];

const VIRTUAL_FILE_SYSTEMS: [&str; 8] = [
    "tmpfs", "devtmpfs", "ramfs", "overlay", "squashfs", "proc", "sysfs", "efivarfs",
];

pub fn detect() -> Result<Vec<DiskInfo>, HardwareError> {
    let disks =
        Disks::new_with_refreshed_list().map_err(|e| HardwareError::System(e.to_string()))?;

    let entries = disks.iter().map(|disk| MountEntry {
        device: disk.name().to_string_lossy().into_owned(),
        mount_point: disk.mount_point().to_string_lossy().into_owned(),
        file_system: disk.file_system().to_string_lossy().into_owned(),
        total_bytes: disk.total_space(),
        free_bytes: disk.available_space(),
        kind: disk.kind().into(),
        removable: disk.is_removable(),
    });
    let mut groups = group_by_device(entries);
    for group in &mut groups {
        group.mapper = mapper::detect(&group.device);
    }
    Ok(groups)
}

#[cfg(target_os = "linux")]
mod mapper {
    use std::fs;
    use std::path::Path;

    use super::MapperInfo;

    pub fn detect(device: &str) -> Option<MapperInfo> {
        if !device.starts_with("/dev/mapper/") && !device.starts_with("/dev/dm-") {
            return None;
        }
        let resolved = fs::canonicalize(device).ok()?;
        let dm_name = resolved.file_name()?.to_str()?;
        let block_dir = Path::new("/sys/block").join(dm_name);

        let uuid = fs::read_to_string(block_dir.join("dm/uuid")).unwrap_or_default();
        let mut backing_devices: Vec<String> = fs::read_dir(block_dir.join("slaves"))
            .ok()?
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        backing_devices.sort();

        Some(MapperInfo {
            encrypted: is_crypt_uuid(&uuid),
            backing_devices,
        })
    }

    // dm-crypt targets (LUKS and plain) get a "CRYPT-" uuid prefix
    pub(super) fn is_crypt_uuid(uuid: &str) -> bool {
        uuid.trim().starts_with("CRYPT-")
    }
}

#[cfg(not(target_os = "linux"))]
mod mapper {
    use super::MapperInfo;

    pub fn detect(_device: &str) -> Option<MapperInfo> {
        None
    }
}

fn is_hidden(entry: &MountEntry) -> bool {
    entry.total_bytes == 0
        || SYSTEM_MOUNT_POINTS.contains(&entry.mount_point.as_str())
        || VIRTUAL_FILE_SYSTEMS.contains(&entry.file_system.to_ascii_lowercase().as_str())
        || entry.device.starts_with("/dev/loop")
}

// Device paths identify a partition; other names (e.g. Windows volume labels) may repeat
fn group_key(entry: &MountEntry) -> &str {
    if entry.device.starts_with("/dev/") {
        &entry.device
    } else {
        &entry.mount_point
    }
}

fn group_by_device(entries: impl IntoIterator<Item = MountEntry>) -> Vec<DiskInfo> {
    let mut groups: Vec<DiskInfo> = Vec::new();

    for entry in entries.into_iter().filter(|e| !is_hidden(e)) {
        let key = group_key(&entry);
        let existing = groups
            .iter_mut()
            .find(|g| g.device == key || g.mount_points.iter().any(|m| m == key));

        match existing {
            Some(group) => group.mount_points.push(entry.mount_point),
            None => groups.push(DiskInfo {
                device: entry.device,
                file_system: entry.file_system,
                total_bytes: entry.total_bytes,
                free_bytes: entry.free_bytes,
                kind: entry.kind,
                removable: entry.removable,
                mount_points: vec![entry.mount_point],
                mapper: None,
            }),
        }
    }

    for group in &mut groups {
        group.mount_points.sort();
    }
    groups.sort_by(|a, b| a.mount_points.first().cmp(&b.mount_points.first()));
    groups
}

// The disk that holds `path`, or its closest existing folder
pub fn disk_for<'a>(disks: &'a [DiskInfo], path: &std::path::Path) -> Option<&'a DiskInfo> {
    let path = path.ancestors().find_map(|p| p.canonicalize().ok())?;
    disks
        .iter()
        .filter_map(|disk| {
            let mounts = disk.mount_points.iter().map(std::path::Path::new);
            let depth = mounts
                .filter(|mount| path.starts_with(mount))
                .map(|mount| mount.as_os_str().len())
                .max()?;
            Some((depth, disk))
        })
        .max_by_key(|(depth, _)| *depth)
        .map(|(_, disk)| disk)
}

// Free space on the disk that holds `path`, which must exist; None when it cannot be told
pub fn free_space(path: &std::path::Path) -> Option<u64> {
    let path = path.canonicalize().ok()?;
    let disks = Disks::new_with_refreshed_list().ok()?;
    disks
        .iter()
        .filter(|disk| path.starts_with(disk.mount_point()))
        .max_by_key(|disk| disk.mount_point().as_os_str().len())
        .map(|disk| disk.available_space())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(device: &str, mount: &str, fs: &str, total: u64) -> MountEntry {
        MountEntry {
            device: device.into(),
            mount_point: mount.into(),
            file_system: fs.into(),
            total_bytes: total,
            free_bytes: total / 2,
            kind: DiskType::Ssd,
            removable: false,
        }
    }

    #[test]
    fn maps_disk_kinds() {
        assert_eq!(DiskType::from(DiskKind::SSD), DiskType::Ssd);
        assert_eq!(DiskType::from(DiskKind::HDD), DiskType::Hdd);
        assert_eq!(DiskType::from(DiskKind::Unknown(-1)), DiskType::Unknown);
    }

    #[test]
    fn groups_btrfs_subvolumes_on_same_device() {
        let disks = group_by_device([
            entry("/dev/mapper/luks-1", "/home", "btrfs", 100),
            entry("/dev/mapper/luks-1", "/", "btrfs", 100),
        ]);

        assert_eq!(disks.len(), 1);
        assert_eq!(disks[0].device, "/dev/mapper/luks-1");
        assert_eq!(disks[0].mount_points, vec!["/", "/home"]);
        assert_eq!(disks[0].total_bytes, 100);
    }

    #[test]
    fn ignores_virtual_and_loop_filesystems() {
        let disks = group_by_device([
            entry("tmpfs", "/tmp", "tmpfs", 50),
            entry("overlay", "/var/lib/containers", "overlay", 50),
            entry("/dev/loop3", "/snap/core/1", "squashfs", 50),
            entry("/dev/loop4", "/mnt/image", "ext4", 50),
            entry("/dev/sda1", "/data", "ext4", 0),
            entry("/dev/nvme0n1p2", "/", "ext4", 100),
        ]);

        assert_eq!(disks.len(), 1);
        assert_eq!(disks[0].device, "/dev/nvme0n1p2");
    }

    #[test]
    fn keeps_non_device_names_separate_by_mount_point() {
        let disks = group_by_device([
            entry("", "C:\\", "NTFS", 100),
            entry("", "D:\\", "NTFS", 200),
        ]);

        assert_eq!(disks.len(), 2);
    }

    #[cfg(unix)]
    #[test]
    fn finds_the_disk_with_the_deepest_mount_point() {
        let temp = std::env::temp_dir().canonicalize().expect("temp");
        let disks = group_by_device([
            entry("/dev/sda1", "/", "ext4", 100),
            entry("/dev/sdb1", &temp.to_string_lossy(), "ext4", 100),
        ]);
        let device = |path: &std::path::Path| disk_for(&disks, path).map(|d| d.device.as_str());
        // A folder that does not exist yet belongs to its closest existing parent
        assert_eq!(device(&temp.join("missing/m.gguf")), Some("/dev/sdb1"));
        assert_eq!(device(std::path::Path::new("/")), Some("/dev/sda1"));
    }

    #[test]
    fn hides_boot_partitions() {
        let disks = group_by_device([
            entry("/dev/sdb2", "/boot", "ext4", 10),
            entry("/dev/sdb1", "/boot/efi", "vfat", 10),
            entry("/dev/sdb3", "/", "ext4", 100),
        ]);

        assert_eq!(disks.len(), 1);
        assert_eq!(disks[0].mount_points, vec!["/"]);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn recognizes_crypt_uuids() {
        assert!(mapper::is_crypt_uuid("CRYPT-LUKS2-90b9-luks-90b9\n"));
        assert!(!mapper::is_crypt_uuid("LVM-abc"));
        assert!(!mapper::is_crypt_uuid(""));
    }
}
