use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use super::error::BenchmarkError;
use super::store::write_json;
use crate::hardware::{DiskInfo, DiskType, MemoryInfo};

const STORE_FILE: &str = "disk-speeds.json";
const BLOCK: usize = 4 * 1024 * 1024;
// Direct reads need buffers aligned to the disk's sector size, which is at most this
const ALIGNMENT: usize = 4096;
const SEQUENTIAL_BLOCKS: u64 = 512;
const RANDOM_BLOCKS: u64 = 256;
// Slow disks stop here instead of reading every block
const TIME_LIMIT: Duration = Duration::from_secs(10);
// Fewer blocks would say little about the disk
const MIN_BLOCKS: u64 = 64;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskKey {
    device: String,
    // Only when the name does not identify the device, as with Windows volume labels
    mount_point: Option<String>,
    total_bytes: u64,
}

impl From<&DiskInfo> for DiskKey {
    fn from(disk: &DiskInfo) -> Self {
        Self {
            device: disk.device.clone(),
            mount_point: (!disk.device.starts_with("/dev/"))
                .then(|| disk.mount_points.first().cloned())
                .flatten(),
            total_bytes: disk.total_bytes,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskSpeed {
    pub sequential_bytes_per_second: f64,
    // Blocks of 4 MB in random order, one at a time
    pub random_bytes_per_second: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskBenchmark {
    pub device: String,
    pub file_system: String,
    pub disk_type: DiskType,
    pub encrypted: bool,
    #[serde(flatten)]
    pub speed: DiskSpeed,
}

impl DiskBenchmark {
    pub fn new(disk: &DiskInfo, speed: DiskSpeed) -> Self {
        Self {
            device: disk.device.clone(),
            file_system: disk.file_system.clone(),
            disk_type: disk.kind,
            encrypted: disk.mapper.as_ref().is_some_and(|m| m.encrypted),
            speed,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    disk: DiskKey,
    measured_at_unix: u64,
    #[serde(flatten)]
    speed: DiskSpeed,
}

// One result per device, shared by the app and the CLI
#[derive(Debug, Clone)]
pub struct DiskStore {
    path: PathBuf,
}

impl DiskStore {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            path: data_dir.join(STORE_FILE),
        }
    }

    // An unreadable file only means measuring again
    fn load(&self) -> Vec<Record> {
        fs::read_to_string(&self.path)
            .ok()
            .and_then(|content| serde_json::from_str(&content).ok())
            .unwrap_or_default()
    }

    pub fn get(&self, disk: &DiskInfo) -> Option<DiskSpeed> {
        let key = DiskKey::from(disk);
        self.load()
            .into_iter()
            .find(|r| r.disk == key)
            .map(|r| r.speed)
    }

    pub fn save(&self, disk: &DiskInfo, speed: DiskSpeed) -> io::Result<()> {
        let key = DiskKey::from(disk);
        let mut records = self.load();
        records.retain(|r| r.disk != key);
        records.push(Record {
            disk: key,
            measured_at_unix: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_secs()),
            speed,
        });
        write_json(&self.path, &records)
    }
}

// Reads parts of an existing file without writing anything. Blocks the thread
pub fn measure_disk(
    file: &Path,
    memory: Option<&MemoryInfo>,
    cancelled: impl Fn() -> bool,
    mut on_progress: impl FnMut(u32, u32),
) -> Result<DiskSpeed, BenchmarkError> {
    let blocks = fs::metadata(file)?.len() / BLOCK as u64;
    if blocks < MIN_BLOCKS {
        return Err(BenchmarkError::FileTooSmall);
    }
    let mut reader = match BlockReader::direct(file) {
        Ok(reader) => reader,
        // Without direct reads, only a file larger than free RAM cannot be served from the cache
        Err(_) if memory.is_some_and(|m| blocks * BLOCK as u64 > m.available_bytes) => {
            BlockReader::new(File::open(file)?)
        }
        Err(_) => return Err(BenchmarkError::CacheNotAvoided),
    };
    let seed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::from(d.subsec_nanos()));
    on_progress(0, 2);
    let sequential_bytes_per_second = reader.speed(0..blocks.min(SEQUENTIAL_BLOCKS), &cancelled)?;
    on_progress(1, 2);
    let random_bytes_per_second = reader.speed(random_blocks(blocks, seed), &cancelled)?;
    Ok(DiskSpeed {
        sequential_bytes_per_second,
        random_bytes_per_second,
    })
}

// Distinct blocks spread over the file: one random block from each of equal stretches, shuffled
fn random_blocks(blocks: u64, seed: u64) -> Vec<u64> {
    let mut state = seed | 1;
    let mut next = move |limit: u64| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state % limit
    };
    let count = blocks.min(RANDOM_BLOCKS);
    let stretch = blocks / count;
    let mut picked: Vec<u64> = (0..count).map(|i| i * stretch + next(stretch)).collect();
    for i in (1..picked.len()).rev() {
        picked.swap(i, usize::try_from(next(i as u64 + 1)).unwrap_or(i));
    }
    picked
}

struct BlockReader {
    file: File,
    buffer: Vec<u8>,
    start: usize,
}

impl BlockReader {
    fn new(file: File) -> Self {
        let buffer = vec![0; BLOCK + ALIGNMENT];
        let start = buffer.as_ptr().align_offset(ALIGNMENT).min(ALIGNMENT);
        Self {
            file,
            buffer,
            start,
        }
    }

    // Some file systems accept the flag and then refuse the reads, so one is tried
    fn direct(path: &Path) -> io::Result<Self> {
        let mut reader = Self::new(open_direct(path)?);
        reader.read(0)?;
        Ok(reader)
    }

    fn read(&mut self, block: u64) -> io::Result<()> {
        self.file.seek(SeekFrom::Start(block * BLOCK as u64))?;
        self.file
            .read_exact(&mut self.buffer[self.start..self.start + BLOCK])
    }

    fn speed(
        &mut self,
        blocks: impl IntoIterator<Item = u64>,
        cancelled: &impl Fn() -> bool,
    ) -> Result<f64, BenchmarkError> {
        let started = Instant::now();
        let mut bytes = 0u64;
        for block in blocks {
            if cancelled() {
                return Err(BenchmarkError::Cancelled);
            }
            self.read(block)?;
            bytes += BLOCK as u64;
            if started.elapsed() > TIME_LIMIT {
                break;
            }
        }
        Ok(bytes as f64 / started.elapsed().as_secs_f64().max(f64::EPSILON))
    }
}

#[cfg(target_os = "linux")]
fn open_direct(path: &Path) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECT)
        .open(path)
}

#[cfg(windows)]
fn open_direct(path: &Path) -> io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_FLAG_NO_BUFFERING: u32 = 0x2000_0000;
    OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_NO_BUFFERING)
        .open(path)
}

#[cfg(not(any(target_os = "linux", windows)))]
fn open_direct(_path: &Path) -> io::Result<File> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn disk(device: &str, mount: &str) -> DiskInfo {
        DiskInfo {
            device: device.into(),
            file_system: "ext4".into(),
            total_bytes: 100,
            free_bytes: 50,
            kind: DiskType::Ssd,
            removable: false,
            mount_points: vec![mount.into()],
            mapper: None,
        }
    }

    fn speed(random: f64) -> DiskSpeed {
        DiskSpeed {
            sequential_bytes_per_second: 500.0,
            random_bytes_per_second: random,
        }
    }

    #[test]
    fn picks_distinct_blocks_inside_the_file() {
        for blocks in [MIN_BLOCKS, 300, 5000] {
            let mut picked = random_blocks(blocks, 12345);
            assert_eq!(picked.len() as u64, blocks.min(RANDOM_BLOCKS));
            assert!(picked.windows(2).any(|w| w[1] < w[0]), "not shuffled");
            picked.sort_unstable();
            picked.dedup();
            assert_eq!(picked.len() as u64, blocks.min(RANDOM_BLOCKS));
            assert!(picked.iter().all(|&b| b < blocks));
        }
    }

    #[test]
    fn keeps_one_speed_per_device() {
        let dir = std::env::temp_dir().join(format!("disk-speeds-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let store = DiskStore::new(&dir);
        let first = disk("/dev/sda1", "/");
        assert_eq!(store.get(&first), None);
        store.save(&first, speed(1.0)).expect("save");
        store.save(&first, speed(2.0)).expect("save");
        assert_eq!(store.get(&first), Some(speed(2.0)));
        // The same device under another mount point
        assert_eq!(store.get(&disk("/dev/sda1", "/home")), Some(speed(2.0)));
        assert_eq!(store.get(&disk("/dev/sdb1", "/")), None);
        // Windows labels may repeat
        store.save(&disk("Data", "D:\\"), speed(3.0)).expect("save");
        assert_eq!(store.get(&disk("Data", "E:\\")), None);
        fs::remove_dir_all(dir).expect("clean");
    }

    #[test]
    fn refuses_small_files() {
        let path = std::env::temp_dir().join(format!("disk-small-{}", std::process::id()));
        fs::write(&path, [0; 100]).expect("write");
        let result = measure_disk(&path, None, || false, |_, _| {});
        assert!(matches!(result, Err(BenchmarkError::FileTooSmall)));
        fs::remove_file(path).expect("clean");
    }

    #[test]
    fn reads_whole_blocks_and_stops_when_cancelled() {
        let path = std::env::temp_dir().join(format!("disk-blocks-{}", std::process::id()));
        fs::write(&path, vec![7; 2 * BLOCK]).expect("write");
        let mut reader = BlockReader::new(File::open(&path).expect("open"));
        assert!(reader.speed([1, 0], &|| false).expect("speed") > 0.0);
        assert_eq!(reader.buffer[reader.start + BLOCK - 1], 7);
        assert!(matches!(
            reader.speed([0], &|| true),
            Err(BenchmarkError::Cancelled)
        ));
        fs::remove_file(path).expect("clean");
    }
}
