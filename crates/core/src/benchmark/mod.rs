mod comparisons;
mod disk;
mod error;
mod output;
mod runner;
mod store;

use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tokio::sync::watch;

use crate::hardware::CpuInfo;

pub use comparisons::{ComparisonStore, SavedComparison};
pub use disk::{DiskBenchmark, DiskSpeed, DiskStore, measure_disk};
pub use error::BenchmarkError;
pub use output::{BenchmarkResult, fastest};
pub use runner::{BenchmarkRequest, run};
pub use store::{
    BackendKey, GpuReads, MachineKey, MeasuredBandwidth, Measurement, ModelKey, TuningKey,
    TuningStore,
};

// Smaller differences are within the noise of a short benchmark
const SIMILAR_SPEED_PERCENT: f64 = 5.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct BenchmarkProgress {
    pub completed: u32,
    pub total: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadBenchmark {
    pub best_threads: usize,
    // Whether plans for this model now use `best_threads`
    pub saved: bool,
    pub results: Vec<BenchmarkResult>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackendBenchmark {
    // None for a custom path or a server found on the system PATH
    pub id: Option<String>,
    pub variant: Option<String>,
    pub build: Option<u64>,
    pub result: BenchmarkResult,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Verdict {
    ActiveFaster,
    CandidateFaster,
    Similar,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackendComparison {
    pub active: BackendBenchmark,
    pub candidate: BackendBenchmark,
    pub verdict: Verdict,
}

impl BackendComparison {
    pub fn new(active: BackendBenchmark, candidate: BackendBenchmark) -> Self {
        let verdict = verdict(
            active.result.generation_tokens_per_second,
            candidate.result.generation_tokens_per_second,
        );
        Self {
            active,
            candidate,
            verdict,
        }
    }
}

fn verdict(active: f64, candidate: f64) -> Verdict {
    if (candidate - active).abs() * 100.0 <= active * SIMILAR_SPEED_PERCENT {
        Verdict::Similar
    } else if candidate > active {
        Verdict::CandidateFaster
    } else {
        Verdict::ActiveFaster
    }
}

pub fn thread_candidates(cpu: &CpuInfo) -> Vec<usize> {
    let mut candidates: Vec<usize> = cpu.physical_cores.into_iter().collect();
    candidates.push(cpu.logical_cores);
    normalize_threads(candidates)
}

pub fn normalize_threads(mut threads: Vec<usize>) -> Vec<usize> {
    threads.sort_unstable();
    threads.dedup();
    threads
}

// Allows one benchmark at a time
#[derive(Default)]
pub struct BenchmarkSlot(Mutex<Option<watch::Sender<bool>>>);

// Frees the slot even if the benchmark future is dropped
pub struct SlotGuard<'a>(&'a BenchmarkSlot);

impl Drop for SlotGuard<'_> {
    fn drop(&mut self) {
        if let Ok(mut running) = self.0.0.lock() {
            *running = None;
        }
    }
}

impl BenchmarkSlot {
    pub fn claim(&self) -> Result<(SlotGuard<'_>, watch::Receiver<bool>), BenchmarkError> {
        let mut running = self.0.lock().map_err(|_| BenchmarkError::Busy)?;
        if running.is_some() {
            return Err(BenchmarkError::Busy);
        }
        let (sender, receiver) = watch::channel(false);
        *running = Some(sender);
        Ok((SlotGuard(self), receiver))
    }

    pub fn is_claimed(&self) -> bool {
        self.0.lock().is_ok_and(|running| running.is_some())
    }

    pub fn cancel(&self) {
        if let Ok(running) = self.0.lock()
            && let Some(sender) = running.as_ref()
        {
            sender.send_replace(true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_differences_are_not_a_win() {
        assert_eq!(verdict(6.0, 6.2), Verdict::Similar);
        assert_eq!(verdict(6.0, 5.8), Verdict::Similar);
        assert_eq!(verdict(6.0, 3.0), Verdict::ActiveFaster);
        assert_eq!(verdict(6.0, 20.0), Verdict::CandidateFaster);
        assert_eq!(verdict(0.0, 5.0), Verdict::CandidateFaster);
    }

    #[test]
    fn candidates_are_physical_and_logical_cores() {
        let cpu = |physical_cores, logical_cores| CpuInfo {
            brand: None,
            vendor: None,
            architecture: String::new(),
            physical_cores,
            logical_cores,
            base_frequency_mhz: None,
            simd: vec![],
        };
        assert_eq!(thread_candidates(&cpu(Some(2), 4)), [2, 4]);
        assert_eq!(thread_candidates(&cpu(Some(8), 8)), [8]);
        assert_eq!(thread_candidates(&cpu(None, 4)), [4]);
    }

    #[test]
    fn only_one_benchmark_runs_at_a_time() {
        let slot = BenchmarkSlot::default();
        let (guard, receiver) = slot.claim().expect("free slot");
        assert!(matches!(slot.claim(), Err(BenchmarkError::Busy)));
        slot.cancel();
        assert!(*receiver.borrow());
        drop(guard);
        assert!(!slot.is_claimed());
    }
}
