use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};

use super::output::{BenchmarkResult, fastest};
use crate::hardware::HardwareInfo;

const STORE_FILE: &str = "benchmarks.json";
const GIB: u64 = 1024 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MachineKey {
    pub cpu: Option<String>,
    // Rounded, because kernel updates change the reported total by a few MB
    pub ram_gib: u64,
}

impl MachineKey {
    pub fn from_hardware(hardware: &HardwareInfo) -> Option<Self> {
        Some(Self {
            cpu: hardware.cpu.as_ref()?.brand.clone(),
            ram_gib: (hardware.memory.as_ref()?.total_bytes + GIB / 2) / GIB,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum BackendKey {
    Managed {
        build: u64,
        variant: String,
    },
    // Custom path or system PATH; a replaced binary changes the mtime
    #[serde(rename_all = "camelCase")]
    Unmanaged {
        path: PathBuf,
        modified_nanos: u64,
    },
}

impl BackendKey {
    pub fn unmanaged(path: &Path) -> Option<Self> {
        Some(Self::Unmanaged {
            path: path.to_path_buf(),
            modified_nanos: modified_nanos(&fs::metadata(path).ok()?)?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelKey {
    pub size_bytes: u64,
    pub modified_nanos: u64,
}

impl ModelKey {
    pub fn from_file(path: &Path) -> Option<Self> {
        let metadata = fs::metadata(path).ok()?;
        Some(Self {
            size_bytes: metadata.len(),
            modified_nanos: modified_nanos(&metadata)?,
        })
    }
}

fn modified_nanos(metadata: &fs::Metadata) -> Option<u64> {
    let elapsed = metadata.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    u64::try_from(elapsed.as_nanos()).ok()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TuningKey {
    pub machine: MachineKey,
    pub backend: BackendKey,
    pub model: ModelKey,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MeasuredBandwidth {
    pub bytes_per_second: f64,
    // Weights the measured model reads per token
    pub bytes_per_token: u64,
    pub tokens_per_second: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    #[serde(flatten)]
    key: TuningKey,
    measured_at_unix: u64,
    results: Vec<BenchmarkResult>,
    // Weights read per generated token; older records only have the file size
    #[serde(default, skip_serializing_if = "Option::is_none")]
    bytes_per_token: Option<u64>,
}

// Read from disk every time, because the app and the CLI share the file
#[derive(Debug, Clone)]
pub struct TuningStore {
    path: PathBuf,
}

impl TuningStore {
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

    pub fn best(&self, key: &TuningKey) -> Option<BenchmarkResult> {
        let records = self.load();
        let record = records.iter().find(|r| r.key == *key)?;
        fastest(&record.results).copied()
    }

    // Memory bandwidth implied by the latest CPU-only measurement on this machine and backend.
    // Generating a token reads every weight once, so bytes per second is about
    // model size times tokens per second
    pub fn bandwidth(
        &self,
        machine: &MachineKey,
        backend: &BackendKey,
    ) -> Option<MeasuredBandwidth> {
        self.load()
            .iter()
            .filter(|r| r.key.machine == *machine && r.key.backend == *backend)
            .filter_map(|r| {
                let best = fastest(&r.results).filter(|b| b.gpu_layers == 0)?;
                Some((
                    r.measured_at_unix,
                    r.bytes_per_token.unwrap_or(r.key.model.size_bytes),
                    best.generation_tokens_per_second,
                ))
            })
            .filter(|(_, size, speed)| *size > 0 && *speed > 0.0)
            .max_by_key(|(at, _, _)| *at)
            .map(
                |(_, bytes_per_token, tokens_per_second)| MeasuredBandwidth {
                    bytes_per_second: bytes_per_token as f64 * tokens_per_second,
                    bytes_per_token,
                    tokens_per_second,
                },
            )
    }

    pub fn save(
        &self,
        key: TuningKey,
        results: Vec<BenchmarkResult>,
        measured_at_unix: u64,
        bytes_per_token: Option<u64>,
    ) -> io::Result<()> {
        let mut records = self.load();
        records.retain(|r| r.key != key);
        records.push(Record {
            key,
            measured_at_unix,
            results,
            bytes_per_token,
        });
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir)?;
        }
        let temporary = self
            .path
            .with_extension(format!("{}.tmp", std::process::id()));
        fs::write(&temporary, serde_json::to_string_pretty(&records)?)?;
        fs::rename(temporary, &self.path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(ram_gib: u64, build: u64, size_bytes: u64) -> TuningKey {
        TuningKey {
            machine: MachineKey {
                cpu: Some("CPU".into()),
                ram_gib,
            },
            backend: BackendKey::Managed {
                build,
                variant: "cpu".into(),
            },
            model: ModelKey {
                size_bytes,
                modified_nanos: 1,
            },
        }
    }

    fn result(threads: usize, speed: f64) -> BenchmarkResult {
        BenchmarkResult {
            threads,
            gpu_layers: 0,
            prompt_tokens_per_second: 10.0,
            generation_tokens_per_second: speed,
        }
    }

    #[test]
    fn derives_bandwidth_from_the_latest_cpu_measurement() {
        let dir = std::env::temp_dir().join(format!("bandwidth-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let store = TuningStore::new(&dir);
        let old = key(16, 1, 4_000_000_000);
        let new = key(16, 1, 2_000_000_000);
        store
            .save(old.clone(), vec![result(4, 5.0)], 10, None)
            .expect("save");
        store
            .save(new.clone(), vec![result(2, 8.0), result(4, 10.0)], 20, None)
            .expect("save");
        store
            .save(key(32, 1, 1_000_000_000), vec![result(4, 99.0)], 30, None)
            .expect("save");
        let measured = store
            .bandwidth(&new.machine, &new.backend)
            .expect("bandwidth");
        assert_eq!(measured.bytes_per_token, 2_000_000_000);
        assert!((measured.bytes_per_second - 20e9).abs() < 1.0);
        // A MoE measurement counts the bytes it read per token, not its file size
        let moe = key(16, 1, 9_000_000_000);
        store
            .save(moe.clone(), vec![result(4, 10.0)], 40, Some(3_000_000_000))
            .expect("save");
        let measured = store
            .bandwidth(&moe.machine, &moe.backend)
            .expect("bandwidth");
        assert!((measured.bytes_per_second - 30e9).abs() < 1.0);
        assert!(
            store
                .bandwidth(&new.machine, &key(16, 2, 1).backend)
                .is_none()
        );
        fs::remove_dir_all(dir).expect("clean");
    }

    #[test]
    fn keeps_one_result_per_machine_backend_and_model() {
        let dir = std::env::temp_dir().join(format!("tuning-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let store = TuningStore::new(&dir);
        let threads = |key: &TuningKey| store.best(key).map(|r| r.threads);
        assert_eq!(threads(&key(16, 1, 5)), None);

        let results = vec![result(2, 5.0), result(4, 6.0)];
        store.save(key(16, 1, 5), results, 0, None).expect("save");
        assert_eq!(threads(&key(16, 1, 5)), Some(4));
        for other in [key(8, 1, 5), key(16, 2, 5), key(16, 1, 6)] {
            assert_eq!(threads(&other), None);
        }

        let newer = vec![result(2, 7.0), result(4, 6.0)];
        store.save(key(16, 1, 5), newer, 1, None).expect("save");
        assert_eq!(threads(&key(16, 1, 5)), Some(2));
        assert_eq!(store.load().len(), 1);

        fs::write(&store.path, "not json").expect("write");
        assert_eq!(threads(&key(16, 1, 5)), None);
        fs::remove_dir_all(&dir).expect("clean");
    }
}
