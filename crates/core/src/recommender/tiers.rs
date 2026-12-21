use serde::Serialize;

use super::budget::MemoryBudget;
use super::plan::RUNTIME_OVERHEAD;
use super::profile::ModelProfile;
use crate::hardware::DiskType;

// Weights kept in one kind of storage
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tier {
    pub weights_bytes: u64,
    // Routed experts, included in weights_bytes
    pub expert_bytes: u64,
    // Expected reads to generate one token
    pub bytes_per_token: u64,
    // None when it was not measured on this machine
    pub bytes_per_second: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tiers {
    pub vram: Option<Tier>,
    pub ram: Tier,
    // Experts left memory-mapped; only for mixture-of-experts models
    pub disk: Option<Tier>,
    pub disk_type: DiskType,
}

impl Tiers {
    // Each tier is read in turn, so their times add up. None when a tier in use was not measured
    pub fn tokens_per_second(&self) -> Option<f64> {
        let mut seconds = 0.0;
        for tier in [self.vram, Some(self.ram), self.disk].into_iter().flatten() {
            if tier.bytes_per_token > 0 {
                let speed = tier.bytes_per_second.filter(|s| *s > 0.0)?;
                seconds += tier.bytes_per_token as f64 / speed;
            }
        }
        (seconds > 0.0).then(|| 1.0 / seconds)
    }
}

// Layers on the GPU, counted from the last one as llama.cpp does
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Offload {
    pub gpu_layers: u64,
    // Layers whose routed experts are on the GPU too; never more than gpu_layers
    pub gpu_expert_layers: u64,
}

impl Offload {
    pub fn plan(profile: &ModelProfile, budget: &MemoryBudget, kv_per_layer: u64) -> Self {
        let Some(vram) = budget.gpu.vram_budget() else {
            return Self {
                gpu_layers: 0,
                gpu_expert_layers: 0,
            };
        };
        let split = profile.is_moe() && budget.expert_placement;
        let mut used = RUNTIME_OVERHEAD;
        let mut gpu_layers = 0;
        for (index, &layer) in profile.layer_bytes.iter().enumerate().rev() {
            let experts = if split {
                profile.expert_layer_bytes[index]
            } else {
                0
            };
            let needed = used
                .saturating_add(layer - experts)
                .saturating_add(kv_per_layer);
            if needed > vram {
                break;
            }
            used = needed;
            gpu_layers += 1;
        }
        // Full offload also moves the output projection, as llama.cpp does
        if gpu_layers == profile.layer_count() {
            if used.saturating_add(profile.output_bytes) > vram {
                gpu_layers -= 1;
            } else {
                used += profile.output_bytes;
            }
        }
        if !split {
            return Self {
                gpu_layers,
                gpu_expert_layers: gpu_layers,
            };
        }
        let mut gpu_expert_layers = 0;
        for &experts in profile.expert_layer_bytes.iter().rev() {
            used = used.saturating_add(experts);
            if gpu_expert_layers == gpu_layers || used > vram {
                break;
            }
            gpu_expert_layers += 1;
        }
        Self {
            gpu_layers,
            gpu_expert_layers,
        }
    }
}

// Weights on each side of the PCIe bus
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Split {
    pub vram_shared: u64,
    pub vram_experts: u64,
    pub ram_shared: u64,
    pub ram_experts: u64,
}

impl Split {
    pub fn new(profile: &ModelProfile, offload: Offload) -> Self {
        let last = |sizes: &[u64], count: u64| {
            let count = usize::try_from(count).unwrap_or(usize::MAX);
            sizes
                .iter()
                .rev()
                .take(count)
                .fold(0u64, |acc, &b| acc.saturating_add(b))
        };
        let layers = last(&profile.layer_bytes, u64::MAX);
        let experts = last(&profile.expert_layer_bytes, u64::MAX);
        let output = if offload.gpu_layers > 0 && offload.gpu_layers == profile.layer_count() {
            profile.output_bytes
        } else {
            0
        };
        let gpu_experts = last(&profile.expert_layer_bytes, offload.gpu_expert_layers);
        let gpu_shared = last(&profile.layer_bytes, offload.gpu_layers)
            - last(&profile.expert_layer_bytes, offload.gpu_layers);
        Self {
            vram_shared: gpu_shared.saturating_add(output),
            vram_experts: gpu_experts,
            ram_shared: (layers - experts - gpu_shared)
                .saturating_add(profile.non_layer_bytes - output),
            ram_experts: experts - gpu_experts,
        }
    }

    // `disk_experts` is the part of the RAM experts that does not fit there. Routing is taken as
    // uniform: each tier serves the active experts in proportion to the expert bytes it holds
    pub fn tiers(&self, profile: &ModelProfile, budget: &MemoryBudget, disk_experts: u64) -> Tiers {
        let ram_experts = self.ram_experts - disk_experts;
        Tiers {
            vram: budget.gpu.vram_budget().map(|_| Tier {
                weights_bytes: self.vram_shared.saturating_add(self.vram_experts),
                expert_bytes: self.vram_experts,
                bytes_per_token: self
                    .vram_shared
                    .saturating_add(profile.active_experts(self.vram_experts)),
                bytes_per_second: budget.vram_bandwidth,
            }),
            ram: Tier {
                weights_bytes: self.ram_shared.saturating_add(ram_experts),
                expert_bytes: ram_experts,
                // The embedding table always stays in RAM, and only one row is read
                bytes_per_token: self
                    .ram_shared
                    .saturating_sub(profile.lookup_bytes)
                    .saturating_add(profile.active_experts(ram_experts)),
                bytes_per_second: budget.measured_bandwidth.map(|b| b.bytes_per_second),
            },
            disk: (disk_experts > 0).then(|| Tier {
                weights_bytes: disk_experts,
                expert_bytes: disk_experts,
                bytes_per_token: profile.active_experts(disk_experts),
                bytes_per_second: budget.disk.random_bytes_per_second,
            }),
            disk_type: budget.disk.kind,
        }
    }
}
