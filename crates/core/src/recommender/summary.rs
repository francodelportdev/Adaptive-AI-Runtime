use serde::Serialize;

use super::budget::{GIB, GpuBudget, MemoryBudget};
use super::usability::INTERACTIVE_MIN_SPEED;

// Q4_K_M files take about this much per parameter: Qwen3-4B's is 2.50 GB for 4.02B
const BYTES_PER_PARAMETER: f64 = 0.62;
// Left for the context and llama.cpp's own buffers
const CONTEXT_RESERVE: u64 = GIB;
// Sizes models are usually published in, so limits read like model names
const MODEL_SIZES: [f64; 18] = [
    0.5, 1.0, 1.5, 2.0, 3.0, 4.0, 7.0, 8.0, 12.0, 14.0, 20.0, 27.0, 30.0, 32.0, 70.0, 120.0, 235.0,
    480.0,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum LimitedBy {
    // What fits in RAM with other apps closed, or in VRAM
    Memory,
    // What still reaches the interactive speed with the measured bandwidth
    Speed,
}

// Rough model sizes this machine handles well, at 4 bits per weight
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SizeLimits {
    // Billions of parameters, rounded down to a usual model size; None when nothing fits
    pub dense_billions: Option<f64>,
    pub dense_limited_by: LimitedBy,
    // Mixture-of-experts models read only a few experts per token, so memory is the limit
    pub moe_billions: Option<f64>,
    // False when the dense limit ignores speed because none was measured
    pub speed_measured: bool,
}

fn parameters(bytes: u64) -> f64 {
    bytes.saturating_sub(CONTEXT_RESERVE) as f64 / BYTES_PER_PARAMETER
}

fn model_size(parameters: f64) -> Option<f64> {
    MODEL_SIZES
        .iter()
        .rev()
        .find(|size| **size * 1e9 <= parameters)
        .copied()
}

pub fn size_limits(budget: &MemoryBudget) -> SizeLimits {
    let vram = match budget.gpu {
        GpuBudget::Dedicated { budget, .. } => Some(budget),
        GpuBudget::NotUsable | GpuBudget::BackendCpuOnly { .. } => None,
    };
    let in_ram = parameters(budget.ram_budget_if_closed);
    let ram_bandwidth = budget.measured_bandwidth.map(|b| b.bytes_per_second);
    let fast_enough =
        ram_bandwidth.map(|bandwidth| bandwidth / (INTERACTIVE_MIN_SPEED * BYTES_PER_PARAMETER));
    let (from_ram, by) = match fast_enough {
        Some(fast) if fast < in_ram => (fast, LimitedBy::Speed),
        _ => (in_ram, LimitedBy::Memory),
    };
    // VRAM is fast enough for anything that fits in it
    let (dense, dense_limited_by) = match vram.map(parameters) {
        Some(in_vram) if in_vram > from_ram => (in_vram, LimitedBy::Memory),
        _ => (from_ram, by),
    };
    let all_memory = budget.ram_budget_if_closed + vram.unwrap_or(0);
    SizeLimits {
        dense_billions: model_size(dense),
        dense_limited_by,
        moe_billions: model_size(parameters(all_memory)),
        speed_measured: ram_bandwidth.is_some() || budget.vram_bandwidth.is_some(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::benchmark::MeasuredBandwidth;
    use crate::recommender::DiskBudget;

    fn budget(ram_if_closed: u64, vram: Option<u64>, bandwidth: Option<f64>) -> MemoryBudget {
        MemoryBudget {
            ram_total: ram_if_closed + 2 * GIB,
            ram_available: ram_if_closed,
            ram_budget: ram_if_closed,
            ram_budget_if_closed: ram_if_closed,
            swap_bytes: 0,
            gpu: vram.map_or(GpuBudget::NotUsable, |budget| GpuBudget::Dedicated {
                available: budget,
                budget,
            }),
            threads: Some(2),
            measured_threads: None,
            measured_bandwidth: bandwidth.map(|bytes_per_second| MeasuredBandwidth {
                bytes_per_second,
                bytes_per_token: 2_500_000_000,
                tokens_per_second: bytes_per_second / 2.5e9,
            }),
            vram_bandwidth: None,
            disk: DiskBudget::UNKNOWN,
            expert_placement: true,
            power_saving: None,
        }
    }

    #[test]
    fn the_dev_laptop_handles_4b_dense_and_20b_moe() {
        // 16 GB laptop: 15.4 GiB total, so 13.4 GiB with other apps closed, and 15.7 GB/s measured
        let ram = 13_400 * 1024 * 1024 * 1024 / 1000;
        let limits = size_limits(&budget(ram, None, Some(15.7e9)));
        assert_eq!(limits.dense_billions, Some(4.0));
        assert_eq!(limits.dense_limited_by, LimitedBy::Speed);
        assert_eq!(limits.moe_billions, Some(20.0));
        assert!(limits.speed_measured);

        let unmeasured = size_limits(&budget(ram, None, None));
        assert_eq!(unmeasured.dense_billions, Some(20.0));
        assert_eq!(unmeasured.dense_limited_by, LimitedBy::Memory);
        assert!(!unmeasured.speed_measured);
    }

    #[test]
    fn dedicated_vram_raises_both_limits() {
        // 6 GB card next to 16 GB of RAM
        let limits = size_limits(&budget(14 * GIB, Some(5 * GIB), Some(15.7e9)));
        assert_eq!(limits.dense_billions, Some(4.0));
        let big_card = size_limits(&budget(14 * GIB, Some(22 * GIB), Some(15.7e9)));
        assert_eq!(big_card.dense_billions, Some(32.0));
        assert_eq!(big_card.dense_limited_by, LimitedBy::Memory);
        assert_eq!(big_card.moe_billions, Some(32.0));
    }

    #[test]
    fn tiny_machines_get_no_limit() {
        assert_eq!(size_limits(&budget(GIB, None, None)).dense_billions, None);
        assert_eq!(
            size_limits(&budget(GIB + GIB / 2, None, None)).dense_billions,
            Some(0.5)
        );
    }
}
