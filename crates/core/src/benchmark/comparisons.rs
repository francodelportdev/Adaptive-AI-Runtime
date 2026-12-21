use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::BackendComparison;
use super::store::{MachineKey, write_json};

const STORE_FILE: &str = "backend-comparisons.json";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedComparison {
    pub machine: MachineKey,
    // File name of the model both backends ran
    pub model: String,
    pub measured_at_unix: u64,
    #[serde(flatten)]
    pub comparison: BackendComparison,
}

impl SavedComparison {
    // The same two variants on the same machine, whichever build and model
    fn replaces(&self, other: &Self) -> bool {
        self.machine == other.machine
            && self.comparison.active.variant == other.comparison.active.variant
            && self.comparison.candidate.variant == other.comparison.candidate.variant
    }
}

// Read from disk every time, because the app and the CLI share the folder
#[derive(Debug, Clone)]
pub struct ComparisonStore {
    path: PathBuf,
}

impl ComparisonStore {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            path: data_dir.join(STORE_FILE),
        }
    }

    // An unreadable file only means measuring again
    fn load(&self) -> Vec<SavedComparison> {
        fs::read_to_string(&self.path)
            .ok()
            .and_then(|content| serde_json::from_str(&content).ok())
            .unwrap_or_default()
    }

    // Newest first
    pub fn list(&self, machine: &MachineKey) -> Vec<SavedComparison> {
        let mut saved = self.load();
        saved.retain(|s| s.machine == *machine);
        saved.sort_by_key(|s| std::cmp::Reverse(s.measured_at_unix));
        saved
    }

    pub fn save(&self, comparison: SavedComparison) -> io::Result<()> {
        let mut saved = self.load();
        saved.retain(|s| !comparison.replaces(s));
        saved.push(comparison);
        write_json(&self.path, &saved)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{BackendBenchmark, BenchmarkResult};
    use super::*;

    fn comparison(ram_gib: u64, candidate: &str, speed: f64, at: u64) -> SavedComparison {
        let backend = |variant: &str, speed| BackendBenchmark {
            id: Some(format!("b1-{variant}")),
            variant: Some(variant.into()),
            build: Some(1),
            result: BenchmarkResult {
                threads: 2,
                gpu_layers: 0,
                prompt_tokens_per_second: 10.0,
                generation_tokens_per_second: speed,
            },
        };
        SavedComparison {
            machine: MachineKey {
                cpu: Some("CPU".into()),
                ram_gib,
            },
            model: "m.gguf".into(),
            measured_at_unix: at,
            comparison: BackendComparison::new(backend("cpu", 6.0), backend(candidate, speed)),
        }
    }

    #[test]
    fn keeps_the_latest_result_per_pair_and_machine() {
        let dir = std::env::temp_dir().join(format!("comparisons-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let store = ComparisonStore::new(&dir);
        let machine = comparison(16, "vulkan", 0.0, 0).machine;
        assert!(store.list(&machine).is_empty());

        for saved in [
            comparison(16, "vulkan", 3.0, 1),
            comparison(16, "sycl-fp16", 5.0, 2),
            comparison(16, "vulkan", 4.0, 3),
            comparison(8, "vulkan", 1.0, 4),
        ] {
            store.save(saved).expect("save");
        }
        assert_eq!(
            store.list(&machine),
            [
                comparison(16, "vulkan", 4.0, 3),
                comparison(16, "sycl-fp16", 5.0, 2)
            ]
        );
        fs::remove_dir_all(dir).expect("clean");
    }
}
