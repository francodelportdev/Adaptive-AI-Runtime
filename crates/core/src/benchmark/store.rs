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

// Benchmark results plus what is needed to derive bandwidths from them
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Measurement {
    pub measured_at_unix: u64,
    pub results: Vec<BenchmarkResult>,
    // Weights read per generated token; older records only have the file size
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes_per_token: Option<u64>,
    // How the results that used the GPU split those reads
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gpu_reads: Option<GpuReads>,
    // The weights did not all fit in free memory, so the speed says nothing about bandwidth
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub exceeded_memory: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuReads {
    pub vram_bytes: u64,
    pub ram_bytes: u64,
}

impl Measurement {
    fn fastest_where(&self, uses: impl Fn(&BenchmarkResult) -> bool) -> Option<f64> {
        self.results
            .iter()
            .filter(|r| uses(r))
            .map(|r| r.generation_tokens_per_second)
            .filter(|speed| *speed > 0.0)
            .max_by(f64::total_cmp)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    #[serde(flatten)]
    key: TuningKey,
    #[serde(flatten)]
    measurement: Measurement,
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
        fastest(&record.measurement.results).copied()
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
            .filter(|r| !r.measurement.exceeded_memory)
            .filter_map(|r| {
                let speed = r.measurement.fastest_where(|b| b.gpu_layers == 0)?;
                let size = r.measurement.bytes_per_token;
                Some((
                    r.measurement.measured_at_unix,
                    size.unwrap_or(r.key.model.size_bytes),
                    speed,
                ))
            })
            .filter(|(_, size, _)| *size > 0)
            .max_by_key(|(at, _, _)| *at)
            .map(
                |(_, bytes_per_token, tokens_per_second)| MeasuredBandwidth {
                    bytes_per_second: bytes_per_token as f64 * tokens_per_second,
                    bytes_per_token,
                    tokens_per_second,
                },
            )
    }

    // VRAM bandwidth implied by the measurements that used the GPU. When part of the weights
    // stayed in RAM, the time spent there is taken out using the RAM bandwidth
    pub fn vram_bandwidth(&self, machine: &MachineKey, backend: &BackendKey) -> Option<f64> {
        let ram = self.bandwidth(machine, backend).map(|b| b.bytes_per_second);
        self.load()
            .iter()
            .filter(|r| r.key.machine == *machine && r.key.backend == *backend)
            .filter(|r| !r.measurement.exceeded_memory)
            .filter_map(|r| {
                let reads = r
                    .measurement
                    .gpu_reads
                    .filter(|reads| reads.vram_bytes > 0)?;
                let speed = r.measurement.fastest_where(|b| b.gpu_layers > 0)?;
                let in_ram = match reads.ram_bytes {
                    0 => 0.0,
                    bytes => bytes as f64 / ram?,
                };
                let in_vram = 1.0 / speed - in_ram;
                (in_vram > 0.0).then(|| {
                    // A model held whole in VRAM needs no correction, so it is the better source
                    let order = (reads.ram_bytes == 0, r.measurement.measured_at_unix);
                    (order, reads.vram_bytes as f64 / in_vram)
                })
            })
            .max_by_key(|(order, _)| *order)
            .map(|(_, bandwidth)| bandwidth)
    }

    pub fn save(&self, key: TuningKey, measurement: Measurement) -> io::Result<()> {
        let mut records = self.load();
        records.retain(|r| r.key != key);
        records.push(Record { key, measurement });
        write_json(&self.path, &records)
    }
}

// Replaces the file in one step, so a crash never leaves half of it
pub fn write_json(path: &Path, value: &impl Serialize) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&temporary, serde_json::to_string_pretty(value)?)?;
    fs::rename(temporary, path)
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

    fn measurement(results: Vec<BenchmarkResult>, at: u64, bytes: Option<u64>) -> Measurement {
        Measurement {
            measured_at_unix: at,
            results,
            bytes_per_token: bytes,
            ..Measurement::default()
        }
    }

    #[test]
    fn reads_records_of_older_versions() {
        let json = r#"[{"machine":{"cpu":"CPU","ramGib":16},"backend":{"kind":"managed","build":1,"variant":"cpu"},
            "model":{"sizeBytes":2000,"modifiedNanos":1},"measuredAtUnix":5,
            "results":[{"threads":2,"gpuLayers":0,"promptTokensPerSecond":14.0,"generationTokensPerSecond":6.0}]}]"#;
        let dir = std::env::temp_dir().join(format!("old-tuning-{}", std::process::id()));
        let store = TuningStore::new(&dir);
        fs::create_dir_all(&dir).expect("dir");
        fs::write(&store.path, json).expect("write");
        let key = key(16, 1, 2000);
        let measured = store.bandwidth(&key.machine, &key.backend);
        assert_eq!(measured.map(|m| m.bytes_per_second), Some(12_000.0));
        fs::remove_dir_all(dir).expect("clean");
    }

    #[test]
    fn derives_vram_bandwidth_from_gpu_measurements() {
        let dir = std::env::temp_dir().join(format!("vram-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let store = TuningStore::new(&dir);
        let gpu = |speed| BenchmarkResult {
            gpu_layers: 10,
            ..result(4, speed)
        };
        let reads = |vram_bytes, ram_bytes| {
            Some(GpuReads {
                vram_bytes,
                ram_bytes,
            })
        };
        let first = key(16, 1, 3_000);
        let vram = || store.vram_bandwidth(&first.machine, &first.backend);
        // Half of the time goes to 1000 bytes at 10,000 B/s in RAM
        let hybrid = |results| Measurement {
            gpu_reads: reads(2_000, 1_000),
            ..measurement(results, 10, Some(3_000))
        };
        store
            .save(first.clone(), hybrid(vec![gpu(5.0)]))
            .expect("save");
        assert_eq!(vram(), None, "RAM was not measured");
        // 3000 bytes per token on the CPU alone at 10/3 tok/s
        let results = vec![gpu(5.0), result(4, 10.0 / 3.0)];
        store.save(first.clone(), hybrid(results)).expect("save");
        assert!((vram().expect("vram") - 20_000.0).abs() < 1e-6);
        // Older, but it needs no correction
        let whole = Measurement {
            gpu_reads: reads(1_000, 0),
            ..measurement(vec![gpu(50.0)], 5, Some(1_000))
        };
        store.save(key(16, 1, 1_000), whole).expect("save");
        assert!((vram().expect("vram") - 50_000.0).abs() < 1e-6);
        fs::remove_dir_all(dir).expect("clean");
    }

    #[test]
    fn ignores_the_bandwidth_of_a_model_read_from_disk() {
        let dir = std::env::temp_dir().join(format!("thrash-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let store = TuningStore::new(&dir);
        let slow = key(16, 1, 9_000);
        let measured = Measurement {
            exceeded_memory: true,
            ..measurement(vec![result(4, 0.1)], 99, Some(2_000))
        };
        store.save(slow.clone(), measured).expect("save");
        assert!(store.bandwidth(&slow.machine, &slow.backend).is_none());
        assert_eq!(store.best(&slow).map(|r| r.threads), Some(4));
        fs::remove_dir_all(dir).expect("clean");
    }

    #[test]
    fn derives_bandwidth_from_the_latest_cpu_measurement() {
        let dir = std::env::temp_dir().join(format!("bandwidth-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let store = TuningStore::new(&dir);
        let old = key(16, 1, 4_000_000_000);
        let new = key(16, 1, 2_000_000_000);
        store
            .save(old.clone(), measurement(vec![result(4, 5.0)], 10, None))
            .expect("save");
        store
            .save(
                new.clone(),
                measurement(vec![result(2, 8.0), result(4, 10.0)], 20, None),
            )
            .expect("save");
        store
            .save(
                key(32, 1, 1_000_000_000),
                measurement(vec![result(4, 99.0)], 30, None),
            )
            .expect("save");
        let measured = store
            .bandwidth(&new.machine, &new.backend)
            .expect("bandwidth");
        assert_eq!(measured.bytes_per_token, 2_000_000_000);
        assert!((measured.bytes_per_second - 20e9).abs() < 1.0);
        // A MoE measurement counts the bytes it read per token, not its file size
        let moe = key(16, 1, 9_000_000_000);
        store
            .save(
                moe.clone(),
                measurement(vec![result(4, 10.0)], 40, Some(3_000_000_000)),
            )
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
        store
            .save(key(16, 1, 5), measurement(results, 0, None))
            .expect("save");
        assert_eq!(threads(&key(16, 1, 5)), Some(4));
        for other in [key(8, 1, 5), key(16, 2, 5), key(16, 1, 6)] {
            assert_eq!(threads(&other), None);
        }

        let newer = vec![result(2, 7.0), result(4, 6.0)];
        store
            .save(key(16, 1, 5), measurement(newer, 1, None))
            .expect("save");
        assert_eq!(threads(&key(16, 1, 5)), Some(2));
        assert_eq!(store.load().len(), 1);

        fs::write(&store.path, "not json").expect("write");
        assert_eq!(threads(&key(16, 1, 5)), None);
        fs::remove_dir_all(&dir).expect("clean");
    }
}
