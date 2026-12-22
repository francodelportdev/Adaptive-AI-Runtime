use std::collections::BTreeMap;

use serde::Serialize;

use super::budget::{GpuBudget, MIB, MemoryBudget};
use super::profile::ModelProfile;
use super::tiers::{Offload, Split, Tiers};
use super::usability::Usability;
use crate::hardware::DiskType;

// Compute buffers (activations, scratch) allocated by the runtime on top of weights and
// KV cache; llama.cpp typically needs a few hundred MB for small and mid-size models.
pub const RUNTIME_OVERHEAD: u64 = 300 * MIB;
// A plan is "comfortable" when it uses at most this share of the RAM budget
const COMFORTABLE_PERCENT: u64 = 85;
const MIN_RECOMMENDED_CONTEXT: u64 = 2048;
const CONTEXT_CANDIDATES: [u64; 5] = [32768, 16384, 8192, 4096, 2048];
// Preferred minimum context; up to this share of layers may leave the GPU to reach it
const PREFERRED_CONTEXT: u64 = 4096;
const MAX_LAYERS_TRADED_PERCENT: u64 = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PlanStatus {
    Comfortable,
    Tight,
    // Mixture-of-experts model whose experts are partly read from disk while it runs
    RunsFromDisk,
    // Dense model larger than memory: every token would read the missing part again
    ExceedsRam,
    DoesNotFit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DeviceMode {
    Gpu,
    Hybrid,
    Cpu,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub status: PlanStatus,
    pub device_mode: DeviceMode,
    pub gpu_layers: u64,
    pub total_layers: u64,
    // Layers whose routed experts are on the GPU; None for dense models
    pub gpu_expert_layers: Option<u64>,
    pub context_size: u64,
    pub max_context_size: Option<u64>,
    pub threads: Option<usize>,
    // False when the count is only a rule of thumb
    pub threads_measured: bool,
    // From the bytes each tier reads per token and its measured speed; None when one of them was
    // not measured or the model does not run from memory as planned
    pub estimated_tokens_per_second: Option<f64>,
    // Present whenever there is an estimate
    pub usability: Option<Usability>,
    pub bytes_per_token: u64,
    pub requires_closing_apps: bool,
    pub weights_from_file_size: bool,
    pub memory: MemoryBreakdown,
    pub tiers: Tiers,
    pub reasons: Vec<Reason>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryBreakdown {
    pub ram: RamUsage,
    pub vram: Option<VramUsage>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RamUsage {
    pub budget_bytes: u64,
    pub budget_if_closed_bytes: u64,
    pub weights_bytes: u64,
    pub kv_bytes: u64,
    pub overhead_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VramUsage {
    pub budget_bytes: u64,
    pub weights_bytes: u64,
    pub kv_bytes: u64,
    pub overhead_bytes: u64,
}

impl Plan {
    pub fn weights_bytes(&self) -> u64 {
        [self.tiers.vram, Some(self.tiers.ram), self.tiers.disk]
            .into_iter()
            .flatten()
            .map(|tier| tier.weights_bytes)
            .sum()
    }

    // Expert layers count apart, since a mixture-of-experts model places them on their own
    fn offloaded(&self) -> u64 {
        self.gpu_layers + self.gpu_expert_layers.unwrap_or(0)
    }
}

impl RamUsage {
    fn used(&self) -> u64 {
        self.weights_bytes + self.kv_bytes + self.overhead_bytes
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ReasonKey {
    WeightsFromFileSize,
    ContextAtModelMax,
    ContextMaxUnknown,
    KvCacheLimitsContext,
    ContextLimitedToKeepGpuLayers,
    LayersTradedForContext,
    NoDedicatedGpu,
    BackendWithoutGpu,
    FullOffload,
    PartialOffload,
    GpuTooSmall,
    FitsComfortably,
    TightFit,
    CloseAppsToFit,
    ExceedsRamMmap,
    DoesNotFit,
    KvCacheSize,
    SwapNotCounted,
    ThreadsMeasured,
    ThreadsFromPhysicalCores,
    ThreadsUnknown,
    CpuPowerSaving,
    ExpertsSplit,
    SharedPartlyOnGpu,
    BackendWithoutExpertPlacement,
    RunsFromDisk,
    DiskSpeedMeasured,
    DiskSpeedUnknown,
    ContextLeavesRamForExperts,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(tag = "type", content = "value", rename_all = "camelCase")]
pub enum ReasonParam {
    Bytes(u64),
    Count(u64),
    Speed(f64),
    Text(&'static str),
    Disk(DiskType),
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Reason {
    pub key: ReasonKey,
    pub params: BTreeMap<&'static str, ReasonParam>,
}

impl Reason {
    fn new(key: ReasonKey, params: &[(&'static str, ReasonParam)]) -> Self {
        Self {
            key,
            params: params.iter().copied().collect(),
        }
    }
}

use ReasonParam::{Bytes, Count, Disk, Speed, Text};

pub fn plan_for_context(profile: &ModelProfile, budget: &MemoryBudget, context: u64) -> Plan {
    let layers = profile.layer_count();
    let kv_per_layer = profile.kv_bytes_per_token_per_layer.saturating_mul(context);

    let offload = Offload::plan(profile, budget, kv_per_layer);
    let gpu_layers = offload.gpu_layers;
    let split = Split::new(profile, offload);

    let mut ram = RamUsage {
        budget_bytes: budget.ram_budget,
        budget_if_closed_bytes: budget.ram_budget_if_closed,
        weights_bytes: split.ram_shared.saturating_add(split.ram_experts),
        kv_bytes: kv_per_layer.saturating_mul(layers - gpu_layers),
        overhead_bytes: if gpu_layers == 0 { RUNTIME_OVERHEAD } else { 0 },
    };
    let vram = budget.gpu.vram_budget().map(|vram_budget| VramUsage {
        budget_bytes: vram_budget,
        weights_bytes: split.vram_shared.saturating_add(split.vram_experts),
        kv_bytes: kv_per_layer.saturating_mul(gpu_layers),
        overhead_bytes: if gpu_layers > 0 { RUNTIME_OVERHEAD } else { 0 },
    });

    let ram_used = ram.used();
    // Everything but the experts, which every token needs
    let ram_fixed = ram_used.saturating_sub(split.ram_experts);
    let mut disk_experts = 0;
    let (status, requires_closing_apps) = if ram_used <= budget.ram_budget {
        let status = if within_percent(ram_used, budget.ram_budget) {
            PlanStatus::Comfortable
        } else {
            PlanStatus::Tight
        };
        (status, false)
    } else if ram_used <= budget.ram_budget_if_closed {
        (PlanStatus::Tight, true)
    } else if split.ram_experts > 0 && ram_fixed <= budget.ram_budget_if_closed {
        // Uses the RAM that is free now when the shared weights fit in it
        let closing_apps = ram_fixed > budget.ram_budget;
        let room = if closing_apps {
            budget.ram_budget_if_closed
        } else {
            budget.ram_budget
        };
        disk_experts = split.ram_experts.saturating_sub(room - ram_fixed);
        ram.weights_bytes -= disk_experts;
        (PlanStatus::RunsFromDisk, closing_apps)
    } else if ram.kv_bytes + ram.overhead_bytes <= budget.ram_budget_if_closed {
        (PlanStatus::ExceedsRam, false)
    } else {
        (PlanStatus::DoesNotFit, false)
    };
    let tiers = split.tiers(profile, budget, disk_experts);

    let device_mode = match gpu_layers {
        0 => DeviceMode::Cpu,
        g if g == layers && offload.gpu_expert_layers == layers => DeviceMode::Gpu,
        _ => DeviceMode::Hybrid,
    };

    let mut reasons = Vec::new();
    if profile.weights_from_file_size {
        reasons.push(Reason::new(
            ReasonKey::WeightsFromFileSize,
            &[("fileSize", Bytes(profile.file_size_bytes))],
        ));
    }
    reasons.push(offload_reason(profile, budget, offload, kv_per_layer));
    if profile.is_moe() && gpu_layers < layers && !budget.expert_placement && vram.is_some() {
        reasons.push(Reason::new(ReasonKey::BackendWithoutExpertPlacement, &[]));
    }
    reasons.push(memory_reason(
        status,
        requires_closing_apps,
        &ram,
        &tiers,
        budget,
    ));
    reasons.extend(disk_speed_reason(&tiers));
    reasons.push(Reason::new(
        ReasonKey::KvCacheSize,
        &[
            ("contextSize", Count(context)),
            ("kvBytes", Bytes(kv_per_layer.saturating_mul(layers))),
        ],
    ));
    if budget.swap_bytes > 0 {
        reasons.push(Reason::new(
            ReasonKey::SwapNotCounted,
            &[("swap", Bytes(budget.swap_bytes))],
        ));
    }
    let threads = budget
        .measured_threads
        .map(|m| m.threads)
        .or(budget.threads);
    reasons.push(threads_reason(budget));
    if let Some(setting) = budget.power_saving {
        reasons.push(Reason::new(
            ReasonKey::CpuPowerSaving,
            &[("setting", Text(setting))],
        ));
    }

    let runs = !matches!(status, PlanStatus::ExceedsRam | PlanStatus::DoesNotFit);
    let estimated_tokens_per_second = runs.then(|| tiers.tokens_per_second()).flatten();

    Plan {
        status,
        device_mode,
        gpu_layers,
        total_layers: layers,
        gpu_expert_layers: profile.is_moe().then_some(offload.gpu_expert_layers),
        context_size: context,
        max_context_size: profile.max_context,
        threads,
        threads_measured: budget.measured_threads.is_some(),
        estimated_tokens_per_second,
        usability: estimated_tokens_per_second.map(Usability::from_speed),
        bytes_per_token: profile.bytes_per_token,
        requires_closing_apps,
        weights_from_file_size: profile.weights_from_file_size,
        memory: MemoryBreakdown { ram, vram },
        tiers,
        reasons,
    }
}

fn threads_reason(budget: &MemoryBudget) -> Reason {
    if let Some(measured) = budget.measured_threads {
        return Reason::new(
            ReasonKey::ThreadsMeasured,
            &[
                ("threads", Count(measured.threads as u64)),
                ("speed", Speed(measured.tokens_per_second)),
            ],
        );
    }
    match budget.threads {
        Some(threads) => Reason::new(
            ReasonKey::ThreadsFromPhysicalCores,
            &[("threads", Count(threads as u64))],
        ),
        None => Reason::new(ReasonKey::ThreadsUnknown, &[]),
    }
}

fn within_percent(used: u64, budget: u64) -> bool {
    used.saturating_mul(100) <= budget.saturating_mul(COMFORTABLE_PERCENT)
}

fn disk_speed_reason(tiers: &Tiers) -> Option<Reason> {
    let disk = tiers.disk?;
    let per_token = ("perToken", Bytes(disk.bytes_per_token));
    let kind = ("disk", Disk(tiers.disk_type));
    Some(match disk.bytes_per_second {
        Some(speed) => Reason::new(
            ReasonKey::DiskSpeedMeasured,
            &[kind, per_token, ("diskSpeed", Bytes(speed as u64))],
        ),
        None => Reason::new(ReasonKey::DiskSpeedUnknown, &[kind, per_token]),
    })
}

fn offload_reason(
    profile: &ModelProfile,
    budget: &MemoryBudget,
    offload: Offload,
    kv_per_layer: u64,
) -> Reason {
    let gpu_layers = offload.gpu_layers;
    let vram_budget = match budget.gpu {
        GpuBudget::Dedicated { budget, .. } => budget,
        GpuBudget::NotUsable => return Reason::new(ReasonKey::NoDedicatedGpu, &[]),
        GpuBudget::BackendCpuOnly { suggested } => {
            return Reason::new(
                ReasonKey::BackendWithoutGpu,
                &[("variant", Text(suggested))],
            );
        }
    };
    let layers = profile.layer_count();
    let vram = ("vramBudget", Bytes(vram_budget));

    let split = profile.is_moe() && budget.expert_placement;

    if split && gpu_layers == layers && offload.gpu_expert_layers < layers {
        Reason::new(
            ReasonKey::ExpertsSplit,
            &[
                ("expertLayers", Count(offload.gpu_expert_layers)),
                ("totalLayers", Count(layers)),
                vram,
            ],
        )
    } else if split && gpu_layers > 0 && gpu_layers < layers {
        Reason::new(
            ReasonKey::SharedPartlyOnGpu,
            &[
                ("gpuLayers", Count(gpu_layers)),
                ("totalLayers", Count(layers)),
                vram,
            ],
        )
    } else if gpu_layers == layers {
        Reason::new(
            ReasonKey::FullOffload,
            &[("totalLayers", Count(layers)), vram],
        )
    } else if gpu_layers > 0 {
        Reason::new(
            ReasonKey::PartialOffload,
            &[
                ("gpuLayers", Count(gpu_layers)),
                ("totalLayers", Count(layers)),
                vram,
            ],
        )
    } else {
        let last = |sizes: &[u64]| sizes.last().copied().unwrap_or(0);
        let experts = if split {
            last(&profile.expert_layer_bytes)
        } else {
            0
        };
        let first_layer = last(&profile.layer_bytes) - experts;
        Reason::new(
            ReasonKey::GpuTooSmall,
            &[
                (
                    "needed",
                    Bytes(first_layer + kv_per_layer + RUNTIME_OVERHEAD),
                ),
                vram,
            ],
        )
    }
}

fn memory_reason(
    status: PlanStatus,
    requires_closing_apps: bool,
    ram: &RamUsage,
    tiers: &Tiers,
    budget: &MemoryBudget,
) -> Reason {
    let used = ram.used();
    let budget_param = ("ramBudget", Bytes(budget.ram_budget));
    let closed_param = ("ramBudgetIfClosed", Bytes(budget.ram_budget_if_closed));
    match status {
        PlanStatus::Comfortable => Reason::new(
            ReasonKey::FitsComfortably,
            &[
                ("used", Bytes(used)),
                ("free", Bytes(budget.ram_budget - used)),
                budget_param,
            ],
        ),
        PlanStatus::Tight if requires_closing_apps => Reason::new(
            ReasonKey::CloseAppsToFit,
            &[("used", Bytes(used)), budget_param, closed_param],
        ),
        PlanStatus::Tight => Reason::new(
            ReasonKey::TightFit,
            &[
                ("used", Bytes(used)),
                ("free", Bytes(budget.ram_budget - used)),
                budget_param,
            ],
        ),
        PlanStatus::RunsFromDisk => Reason::new(
            ReasonKey::RunsFromDisk,
            &[
                ("ramExperts", Bytes(tiers.ram.expert_bytes)),
                (
                    "diskExperts",
                    Bytes(tiers.disk.map_or(0, |d| d.weights_bytes)),
                ),
                ("disk", Disk(tiers.disk_type)),
            ],
        ),
        PlanStatus::ExceedsRam => Reason::new(
            ReasonKey::ExceedsRamMmap,
            &[("weights", Bytes(ram.weights_bytes)), closed_param],
        ),
        PlanStatus::DoesNotFit => Reason::new(
            ReasonKey::DoesNotFit,
            &[
                ("needed", Bytes(ram.kv_bytes + ram.overhead_bytes)),
                closed_param,
            ],
        ),
    }
}

pub fn recommend(profile: &ModelProfile, budget: &MemoryBudget) -> Plan {
    let mut candidates: Vec<u64> = Vec::new();
    if let Some(max) = profile.max_context.filter(|&m| m > 0) {
        candidates.push(max);
    }
    for candidate in CONTEXT_CANDIDATES {
        let below_max = profile.max_context.is_none_or(|max| candidate < max);
        if below_max {
            candidates.push(candidate);
        }
    }
    let smallest = candidates
        .last()
        .copied()
        .unwrap_or(MIN_RECOMMENDED_CONTEXT);

    let plans: Vec<Plan> = candidates
        .iter()
        .map(|&context| plan_for_context(profile, budget, context))
        .collect();
    // Context never costs GPU layers: offload matters more for speed than extra context
    let target_gpu_layers = plans.last().map_or(0, Plan::offloaded);
    // Reaching the preferred context may cost a few layers; larger contexts never do
    let preferred_context = profile
        .max_context
        .map_or(PREFERRED_CONTEXT, |max| max.min(PREFERRED_CONTEXT));
    let offloadable = if profile.is_moe() {
        profile.layer_count() * 2
    } else {
        profile.layer_count()
    };
    let tolerated_layers = offloadable * MAX_LAYERS_TRADED_PERCENT / 100;
    let min_gpu_layers = |context: u64| {
        if context == preferred_context {
            target_gpu_layers.saturating_sub(tolerated_layers)
        } else {
            target_gpu_layers
        }
    };

    let fits = |plan: &Plan, allowed: &[PlanStatus], closing_apps: bool| {
        allowed.contains(&plan.status)
            && plan.requires_closing_apps == closing_apps
            && plan.offloaded() >= min_gpu_layers(plan.context_size)
    };
    let chosen = plans
        .iter()
        .position(|p| fits(p, &[PlanStatus::Comfortable], false))
        .or_else(|| {
            plans
                .iter()
                .position(|p| fits(p, &[PlanStatus::Tight], false))
        })
        .or_else(|| {
            plans.iter().position(|p| {
                fits(p, &[PlanStatus::Tight], true)
                    && within_percent(p.memory.ram.used(), budget.ram_budget_if_closed)
            })
        })
        // Without any headroom left, the smallest context leaves the most room
        .or_else(|| {
            plans
                .iter()
                .rposition(|p| fits(p, &[PlanStatus::Tight], true))
        });

    let Some(index) = chosen else {
        let mut plan = plans
            .into_iter()
            .last()
            .unwrap_or_else(|| plan_for_context(profile, budget, smallest));
        if plan.status == PlanStatus::RunsFromDisk {
            plan.reasons.insert(
                0,
                Reason::new(
                    ReasonKey::ContextLeavesRamForExperts,
                    &[("contextSize", Count(plan.context_size))],
                ),
            );
        }
        return plan;
    };

    let mut plan = plans[index].clone();
    let larger_fit_with_fewer_layers = plans[..index].iter().any(|larger| {
        matches!(larger.status, PlanStatus::Comfortable | PlanStatus::Tight)
            && larger.offloaded() < plan.offloaded()
    });
    let context_reason = match profile.max_context {
        None => Reason::new(ReasonKey::ContextMaxUnknown, &[]),
        Some(max) if plan.context_size >= max => Reason::new(
            ReasonKey::ContextAtModelMax,
            &[("contextSize", Count(plan.context_size))],
        ),
        Some(max) if larger_fit_with_fewer_layers => Reason::new(
            ReasonKey::ContextLimitedToKeepGpuLayers,
            &[
                ("contextSize", Count(plan.context_size)),
                ("maxContext", Count(max)),
                ("gpuLayers", Count(plan.gpu_layers)),
            ],
        ),
        Some(max) => Reason::new(
            ReasonKey::KvCacheLimitsContext,
            &[
                ("contextSize", Count(plan.context_size)),
                ("maxContext", Count(max)),
            ],
        ),
    };
    plan.reasons.insert(0, context_reason);
    if plan.offloaded() < target_gpu_layers {
        plan.reasons.insert(
            1,
            Reason::new(
                ReasonKey::LayersTradedForContext,
                &[
                    ("tradedLayers", Count(target_gpu_layers - plan.offloaded())),
                    ("contextSize", Count(plan.context_size)),
                    ("maxTraded", Count(tolerated_layers)),
                ],
            ),
        );
    }
    plan
}

#[cfg(test)]
mod tests {
    use super::super::budget::{DiskBudget, GIB, MeasuredThreads, MemoryBudget};
    use super::*;
    use crate::hardware::{
        CpuInfo, GpuInfo, GpuMemoryType, GpuSource, GpuVendor, HardwareInfo, MemoryInfo, SwapInfo,
    };

    fn cpu(physical: usize) -> CpuInfo {
        CpuInfo {
            brand: None,
            vendor: None,
            architecture: "x86_64".into(),
            physical_cores: Some(physical),
            logical_cores: physical * 2,
            base_frequency_mhz: None,
            simd: vec![],
        }
    }

    fn memory(total: u64, available: u64) -> MemoryInfo {
        MemoryInfo {
            total_bytes: total,
            available_bytes: available,
            disk_swap: Some(SwapInfo::default()),
            zram_swap: Some(SwapInfo {
                total_bytes: total,
                free_bytes: total,
            }),
        }
    }

    fn gpu(vendor: GpuVendor, memory_type: GpuMemoryType, available: Option<u64>) -> GpuInfo {
        GpuInfo {
            vendor,
            name: None,
            memory_type,
            vram_total_bytes: available,
            vram_available_bytes: available,
            source: GpuSource::Sysfs,
            cuda: None,
        }
    }

    // 8 GB laptop with an integrated Intel GPU, 5 GB free
    fn laptop() -> MemoryBudget {
        MemoryBudget::from_hardware(&HardwareInfo {
            cpu: Some(cpu(2)),
            memory: Some(memory(8 * GIB, 5 * GIB)),
            gpus: vec![gpu(GpuVendor::Intel, GpuMemoryType::Shared, None)],
            disks: vec![],
            power: None,
            errors: vec![],
        })
        .expect("budget")
    }

    // 16 GB desktop with a 6 GB NVIDIA card, 12 GB RAM and 5.8 GB VRAM free
    fn desktop() -> MemoryBudget {
        MemoryBudget::from_hardware(&HardwareInfo {
            cpu: Some(cpu(8)),
            memory: Some(memory(16 * GIB, 12 * GIB)),
            gpus: vec![gpu(
                GpuVendor::Nvidia,
                GpuMemoryType::Dedicated,
                Some(5800 * MIB),
            )],
            disks: vec![],
            power: None,
            errors: vec![],
        })
        .expect("budget")
    }

    fn model(layers: usize, layer_mib: u64, kv_per_token_layer: u64, max_ctx: u64) -> ModelProfile {
        ModelProfile {
            layer_bytes: vec![layer_mib * MIB; layers],
            expert_layer_bytes: vec![0; layers],
            expert_count: 0,
            expert_used_count: 0,
            non_layer_bytes: 200 * MIB,
            output_bytes: 0,
            lookup_bytes: 0,
            kv_bytes_per_token_per_layer: kv_per_token_layer,
            max_context: Some(max_ctx),
            file_size_bytes: 0,
            bytes_per_token: 0,
            weights_from_file_size: false,
        }
    }

    // Roughly Qwen3-4B Q4_K_M: 36 layers, 8 KV heads of dim 128
    fn small_model() -> ModelProfile {
        model(36, 64, 4096, 32768)
    }

    fn has_reason(plan: &Plan, key: ReasonKey) -> bool {
        plan.reasons.iter().any(|r| r.key == key)
    }

    #[test]
    fn builds_budget_from_hardware() {
        let budget = desktop();
        assert_eq!(budget.ram_budget, 11 * GIB);
        assert_eq!(budget.ram_budget_if_closed, 14 * GIB);
        assert_eq!(budget.gpu.vram_budget(), Some(5200 * MIB));
        assert_eq!(budget.threads, Some(8));
        assert_eq!(laptop().gpu, GpuBudget::NotUsable);
    }

    #[test]
    fn laptop_runs_small_model_on_cpu() {
        let plan = recommend(&small_model(), &laptop());

        assert_eq!(plan.device_mode, DeviceMode::Cpu);
        assert_eq!(plan.gpu_layers, 0);
        assert_eq!(plan.context_size, 4096);
        assert_eq!(plan.status, PlanStatus::Comfortable);
        assert_eq!(plan.threads, Some(2));
        assert!(plan.memory.vram.is_none());
        assert!(has_reason(&plan, ReasonKey::NoDedicatedGpu));
        assert!(has_reason(&plan, ReasonKey::KvCacheLimitsContext));
        assert!(has_reason(&plan, ReasonKey::SwapNotCounted));
    }

    #[test]
    fn desktop_offloads_small_model_fully() {
        let plan = recommend(&small_model(), &desktop());

        assert_eq!(plan.device_mode, DeviceMode::Gpu);
        assert_eq!(plan.gpu_layers, 36);
        // 32768 would need 2.25 GB weights + 4.5 GB KV on a 5.08 GB VRAM budget
        assert_eq!(plan.context_size, 16384);
        assert_eq!(plan.status, PlanStatus::Comfortable);
        assert!(has_reason(&plan, ReasonKey::ContextLimitedToKeepGpuLayers));
        let vram = plan.memory.vram.expect("vram usage");
        assert_eq!(vram.weights_bytes, 36 * 64 * MIB);
        assert_eq!(vram.kv_bytes, 36 * 4096 * 16384);
        assert_eq!(plan.memory.ram.weights_bytes, 200 * MIB);
    }

    #[test]
    fn without_headroom_the_smallest_context_is_chosen() {
        let budget = laptop();
        // Weights take 93% of the RAM available after closing apps, more than the headroom allows
        let weights = budget.ram_budget_if_closed * 93 / 100 - 200 * MIB - RUNTIME_OVERHEAD;
        let profile = model(32, weights / 32 / MIB, 64, 32768);
        let plan = recommend(&profile, &budget);
        assert_eq!(
            (plan.status, plan.requires_closing_apps),
            (PlanStatus::Tight, true)
        );
        assert_eq!(plan.context_size, 2048);
        // A smaller file that leaves headroom never gets less context than a larger one
        let smaller = model(32, weights / 32 / MIB * 80 / 100, 64, 32768);
        assert!(recommend(&smaller, &budget).context_size >= plan.context_size);
    }

    #[test]
    fn measured_threads_replace_the_estimate() {
        let mut budget = laptop();
        let estimated = recommend(&small_model(), &budget);
        assert_eq!(estimated.threads, Some(2));
        assert!(!estimated.threads_measured);
        assert!(has_reason(&estimated, ReasonKey::ThreadsFromPhysicalCores));

        budget.measured_threads = Some(MeasuredThreads {
            threads: 4,
            tokens_per_second: 6.2,
        });
        let measured = recommend(&small_model(), &budget);
        assert_eq!(measured.threads, Some(4));
        assert!(measured.threads_measured);
        assert!(has_reason(&measured, ReasonKey::ThreadsMeasured));
        assert!(!has_reason(&measured, ReasonKey::ThreadsFromPhysicalCores));
    }

    #[test]
    fn explains_cpu_power_saving() {
        let mut budget = laptop();
        assert!(!has_reason(
            &recommend(&small_model(), &budget),
            ReasonKey::CpuPowerSaving
        ));
        budget.power_saving = Some("balance_power");
        let plan = recommend(&small_model(), &budget);
        let reason = plan
            .reasons
            .iter()
            .find(|r| r.key == ReasonKey::CpuPowerSaving)
            .expect("reason");
        assert_eq!(reason.params.get("setting"), Some(&Text("balance_power")));
    }

    #[test]
    fn cpu_only_backend_keeps_every_layer_on_the_cpu() {
        let budget = desktop().for_cpu_only_backend("CUDA");
        for plan in [
            recommend(&small_model(), &budget),
            plan_for_context(&small_model(), &budget, 4096),
        ] {
            assert_eq!(plan.device_mode, DeviceMode::Cpu);
            assert_eq!(plan.gpu_layers, 0);
            assert!(plan.memory.vram.is_none());
            // The weights must be counted in RAM instead
            assert_eq!(plan.memory.ram.weights_bytes, (36 * 64 + 200) * MIB);
            let reason = plan
                .reasons
                .iter()
                .find(|r| r.key == ReasonKey::BackendWithoutGpu)
                .expect("reason");
            assert_eq!(reason.params.get("variant"), Some(&Text("CUDA")));
            assert!(!has_reason(&plan, ReasonKey::NoDedicatedGpu));
        }
    }

    #[test]
    fn cpu_only_backend_changes_nothing_without_a_usable_gpu() {
        let budget = laptop().for_cpu_only_backend("Vulkan");
        assert_eq!(budget, laptop());
        assert!(has_reason(
            &recommend(&small_model(), &budget),
            ReasonKey::NoDedicatedGpu
        ));
    }

    #[test]
    fn desktop_partially_offloads_large_model() {
        let plan = recommend(&model(48, 200, 4096, 8192), &desktop());

        assert_eq!(plan.device_mode, DeviceMode::Hybrid);
        // 4900 MiB of usable VRAM: 23 layers at 2048 tokens (208 MiB each), 22 at 4096 (216 MiB);
        // giving up 1 layer is within the 10% tolerance (4 of 48) to reach 4096
        assert_eq!(plan.gpu_layers, 22);
        assert_eq!(plan.context_size, 4096);
        assert!(has_reason(&plan, ReasonKey::PartialOffload));
        assert!(has_reason(&plan, ReasonKey::LayersTradedForContext));
        let vram = plan.memory.vram.expect("vram usage");
        assert!(vram.weights_bytes + vram.kv_bytes + vram.overhead_bytes <= vram.budget_bytes);
    }

    #[test]
    fn keeps_gpu_layers_when_reaching_4096_costs_too_many() {
        // 500 MiB of KV per layer at 2048 tokens: 8 of 10 layers fit at 2048, only 4 at 4096,
        // which exceeds the tolerance of 1 layer
        let plan = recommend(&model(10, 100, 256_000, 8192), &desktop());

        assert_eq!(plan.gpu_layers, 8);
        assert_eq!(plan.context_size, 2048);
        assert!(!has_reason(&plan, ReasonKey::LayersTradedForContext));
    }

    #[test]
    fn counts_large_output_tensor_for_full_offload() {
        // 20 layers of 200 MiB fit in 5200 MiB VRAM with the 300 MiB overhead, but a
        // 1000 MiB output projection (large vocabulary) does not fit alongside them
        let without_output = model(20, 200, 16, 4096);
        let plan = recommend(&without_output, &desktop());
        assert_eq!(plan.device_mode, DeviceMode::Gpu);
        assert_eq!(plan.gpu_layers, 20);

        let mut large_vocab = model(20, 200, 16, 4096);
        large_vocab.non_layer_bytes += 1000 * MIB;
        large_vocab.output_bytes = 1000 * MIB;
        let plan = recommend(&large_vocab, &desktop());
        assert_eq!(plan.device_mode, DeviceMode::Hybrid);
        assert_eq!(plan.gpu_layers, 19);
        assert_eq!(plan.memory.ram.weights_bytes, 1200 * MIB + 200 * MIB);
    }

    #[test]
    fn moves_output_tensor_to_vram_on_full_offload() {
        let mut profile = small_model();
        profile.output_bytes = 150 * MIB;
        let plan = recommend(&profile, &desktop());

        assert_eq!(plan.device_mode, DeviceMode::Gpu);
        let vram = plan.memory.vram.expect("vram usage");
        assert_eq!(vram.weights_bytes, 36 * 64 * MIB + 150 * MIB);
        assert_eq!(plan.memory.ram.weights_bytes, 50 * MIB);
    }

    #[test]
    fn model_larger_than_ram_falls_back_to_mmap() {
        let plan = recommend(&model(40, 200, 4096, 8192), &laptop());

        assert_eq!(plan.status, PlanStatus::ExceedsRam);
        assert_eq!(plan.device_mode, DeviceMode::Cpu);
        assert_eq!(plan.context_size, 2048);
        assert!(has_reason(&plan, ReasonKey::ExceedsRamMmap));
    }

    #[test]
    fn model_whose_kv_cache_does_not_fit_at_minimum_context() {
        // 5 MiB of KV per token across 80 layers: 10 GiB at 2048 tokens
        let plan = recommend(&model(80, 10, 64 * 1024, 32768), &laptop());

        assert_eq!(plan.status, PlanStatus::DoesNotFit);
        assert_eq!(plan.context_size, 2048);
        assert!(has_reason(&plan, ReasonKey::DoesNotFit));
    }

    #[test]
    fn evaluates_user_chosen_context() {
        let profile = small_model();
        let plan = plan_for_context(&profile, &laptop(), 32768);

        assert_eq!(plan.context_size, 32768);
        assert_eq!(plan.memory.ram.kv_bytes, 36 * 4096 * 32768);
        assert_ne!(plan.status, PlanStatus::Comfortable);

        let small = plan_for_context(&profile, &laptop(), 512);
        assert_eq!(small.context_size, 512);
        assert_eq!(small.status, PlanStatus::Comfortable);
    }

    #[test]
    fn keeps_headroom_when_apps_must_be_closed() {
        // 3 GB free of 7 GB: only fits after closing apps; 16384 tokens would leave
        // under 15% of the 5 GB "apps closed" budget, so 8192 is chosen
        let budget = MemoryBudget::from_hardware(&HardwareInfo {
            cpu: Some(cpu(2)),
            memory: Some(memory(7 * GIB, 3 * GIB)),
            gpus: vec![],
            disks: vec![],
            power: None,
            errors: vec![],
        })
        .expect("budget");
        let plan = recommend(&small_model(), &budget);

        assert!(plan.requires_closing_apps);
        assert!(plan.memory.ram.used() * 100 <= budget.ram_budget_if_closed * 85);
        assert_eq!(plan.context_size, 8192);
        assert!(has_reason(&plan, ReasonKey::CloseAppsToFit));
    }

    #[test]
    fn uses_model_max_when_below_minimum() {
        let plan = recommend(&model(4, 10, 1024, 1024), &laptop());
        assert_eq!(plan.context_size, 1024);
        assert!(has_reason(&plan, ReasonKey::ContextAtModelMax));
    }

    // 8 layers of 64 MiB shared and 1 GiB of experts, 16 experts with 2 used per token, plus a
    // 64 MiB embedding table and a 64 MiB output projection
    fn moe() -> ModelProfile {
        from_gguf(true)
    }

    // The same sizes without experts
    fn dense() -> ModelProfile {
        from_gguf(false)
    }

    fn from_gguf(moe: bool) -> ModelProfile {
        let mut builder = crate::model::GgufBuilder::new(3)
            .string("general.architecture", "test")
            .u32("test.block_count", 8)
            .u32("test.context_length", 8192)
            .u32("test.embedding_length", 128)
            .u32("test.attention.head_count", 4)
            .u32("test.attention.head_count_kv", 4)
            .tensor("token_embd.weight", &[4096, 4096], 0)
            .tensor("output.weight", &[4096, 4096], 0);
        if moe {
            builder = builder
                .u32("test.expert_count", 16)
                .u32("test.expert_used_count", 2);
        }
        let ffn = if moe { "ffn_up_exps" } else { "ffn_up" };
        for layer in 0..8 {
            builder = builder
                .tensor(&format!("blk.{layer}.attn_q.weight"), &[4096, 4096], 0)
                .tensor(&format!("blk.{layer}.{ffn}.weight"), &[4096, 4096, 16], 0);
        }
        let header = std::io::Cursor::new(builder.build());
        let parsed = crate::model::parse_parts([(header, 0)], "m".into()).expect("parse");
        ModelProfile::from_parsed(&parsed).expect("profile")
    }

    // Free RAM and VRAM in MiB; every tier measured at a round speed
    fn machine(ram_mib: u64, vram_mib: Option<u64>) -> MemoryBudget {
        MemoryBudget {
            ram_total: 2 * ram_mib * MIB,
            ram_available: ram_mib * MIB,
            ram_budget: ram_mib * MIB,
            ram_budget_if_closed: ram_mib * MIB,
            swap_bytes: 0,
            gpu: vram_mib.map_or(GpuBudget::NotUsable, |mib| GpuBudget::Dedicated {
                available: mib * MIB,
                budget: mib * MIB,
            }),
            threads: Some(4),
            measured_threads: None,
            measured_bandwidth: Some(crate::benchmark::MeasuredBandwidth {
                bytes_per_second: (16 * GIB) as f64,
                bytes_per_token: GIB,
                tokens_per_second: 16.0,
            }),
            vram_bandwidth: Some((128 * GIB) as f64),
            disk: DiskBudget {
                kind: DiskType::Ssd,
                random_bytes_per_second: Some((GIB / 2) as f64),
            },
            expert_placement: true,
            power_saving: None,
        }
    }

    const CONTEXT: u64 = 1024;

    fn seconds_per_token(plan: &Plan) -> f64 {
        1.0 / plan.estimated_tokens_per_second.expect("estimate")
    }

    fn assert_conserves_weights(plan: &Plan, profile: &ModelProfile) {
        assert_eq!(plan.weights_bytes(), profile.total_weight_bytes());
        assert_eq!(plan.memory.ram.weights_bytes, plan.tiers.ram.weights_bytes);
        if let Some(vram) = &plan.memory.vram {
            assert!(vram.weights_bytes + vram.kv_bytes + vram.overhead_bytes <= vram.budget_bytes);
        }
    }

    #[test]
    fn moe_in_vram_only() {
        let profile = moe();
        let plan = plan_for_context(&profile, &machine(4096, Some(16 * 1024)), CONTEXT);
        assert_conserves_weights(&plan, &profile);
        assert_eq!(plan.device_mode, DeviceMode::Gpu);
        assert_eq!((plan.gpu_layers, plan.gpu_expert_layers), (8, Some(8)));
        assert_eq!(plan.status, PlanStatus::Comfortable);
        assert!(has_reason(&plan, ReasonKey::FullOffload));
        // The embedding table stays in RAM, where only one row is read
        assert_eq!(plan.tiers.ram.weights_bytes, 64 * MIB);
        assert_eq!(plan.tiers.ram.bytes_per_token, 0);
        // 576 MiB shared and an eighth of 8 GiB
        assert_eq!(
            plan.tiers.vram.map(|t| t.bytes_per_token),
            Some((576 + 1024) * MIB)
        );
        assert!((seconds_per_token(&plan) - 1600.0 / 1024.0 / 128.0).abs() < 1e-9);
    }

    #[test]
    fn moe_in_vram_and_ram() {
        let profile = moe();
        let budget = machine(12 * 1024, Some(3 * 1024));
        let plan = plan_for_context(&profile, &budget, CONTEXT);
        assert_conserves_weights(&plan, &profile);
        // Every layer's shared part, then the experts of the last 2 layers
        assert_eq!((plan.gpu_layers, plan.gpu_expert_layers), (8, Some(2)));
        assert_eq!(plan.device_mode, DeviceMode::Hybrid);
        assert_eq!(plan.status, PlanStatus::Comfortable);
        assert!(has_reason(&plan, ReasonKey::ExpertsSplit));
        assert!(plan.tiers.disk.is_none());
        assert_eq!(plan.memory.ram.kv_bytes, 0);
        // 576 + 256 MiB in VRAM and 768 MiB in RAM
        let expected = 832.0 / 1024.0 / 128.0 + 768.0 / 1024.0 / 16.0;
        assert!((seconds_per_token(&plan) - expected).abs() < 1e-9);

        // A tier without a measurement leaves the plan without an estimate
        let mut unmeasured = budget.clone();
        unmeasured.vram_bandwidth = None;
        let plan = plan_for_context(&profile, &unmeasured, CONTEXT);
        assert_eq!(plan.estimated_tokens_per_second, None);

        // Without the flags, layers move whole as in a dense model
        let mut old_backend = budget;
        old_backend.expert_placement = false;
        let plan = plan_for_context(&profile, &old_backend, CONTEXT);
        assert_conserves_weights(&plan, &profile);
        assert_eq!((plan.gpu_layers, plan.gpu_expert_layers), (2, Some(2)));
        assert!(has_reason(&plan, ReasonKey::BackendWithoutExpertPlacement));
    }

    #[test]
    fn moe_in_vram_ram_and_disk() {
        let profile = moe();
        let plan = plan_for_context(&profile, &machine(4 * 1024, Some(3 * 1024)), CONTEXT);
        assert_conserves_weights(&plan, &profile);
        assert_eq!(plan.status, PlanStatus::RunsFromDisk);
        assert_eq!((plan.gpu_layers, plan.gpu_expert_layers), (8, Some(2)));
        // RAM holds the embedding table and 4032 MiB of the 6 GiB of experts left
        assert_eq!(plan.tiers.ram.expert_bytes, 4032 * MIB);
        let disk = plan.tiers.disk.expect("disk");
        assert_eq!(disk.weights_bytes, (6144 - 4032) * MIB);
        let expected = 832.0 / 1024.0 / 128.0 + 504.0 / 1024.0 / 16.0 + 264.0 / 512.0;
        assert!((seconds_per_token(&plan) - expected).abs() < 1e-9);
    }

    #[test]
    fn moe_in_ram_only() {
        let profile = moe();
        let plan = plan_for_context(&profile, &machine(12 * 1024, None), CONTEXT);
        assert_conserves_weights(&plan, &profile);
        assert_eq!(plan.status, PlanStatus::Comfortable);
        assert_eq!((plan.gpu_layers, plan.gpu_expert_layers), (0, Some(0)));
        assert_eq!(plan.tiers.ram.bytes_per_token, profile.bytes_per_token);
        assert!(plan.tiers.vram.is_none() && plan.tiers.disk.is_none());
    }

    #[test]
    fn moe_in_ram_and_disk() {
        let profile = moe();
        let mut budget = machine(4 * 1024, None);
        let plan = recommend(&profile, &budget);
        assert_conserves_weights(&plan, &profile);
        assert_eq!(plan.status, PlanStatus::RunsFromDisk);
        assert_eq!(plan.device_mode, DeviceMode::Cpu);
        assert_eq!(plan.memory.ram.used(), budget.ram_budget);
        for key in [
            ReasonKey::RunsFromDisk,
            ReasonKey::DiskSpeedMeasured,
            ReasonKey::ContextLeavesRamForExperts,
        ] {
            assert!(has_reason(&plan, key), "{key:?}");
        }
        let reason = plan
            .reasons
            .iter()
            .find(|r| r.key == ReasonKey::RunsFromDisk);
        assert_eq!(
            reason.and_then(|r| r.params.get("disk")),
            Some(&Disk(DiskType::Ssd))
        );

        let speed = plan.estimated_tokens_per_second.expect("estimate");
        assert_eq!(plan.usability, Some(Usability::from_speed(speed)));

        budget.disk.random_bytes_per_second = None;
        let plan = recommend(&profile, &budget);
        assert_eq!(plan.estimated_tokens_per_second, None);
        assert_eq!(plan.usability, None);
        assert!(has_reason(&plan, ReasonKey::DiskSpeedUnknown));
    }

    #[test]
    fn moe_whose_shared_weights_do_not_fit_is_not_runnable() {
        let plan = plan_for_context(&moe(), &machine(700, None), CONTEXT);
        assert_eq!(plan.status, PlanStatus::ExceedsRam);
        assert!(plan.tiers.disk.is_none());
        assert_eq!(plan.estimated_tokens_per_second, None);
    }

    #[test]
    fn moe_uses_the_ram_of_other_apps_only_when_needed() {
        let mut budget = machine(500, None);
        budget.ram_budget_if_closed = 4 * GIB;
        let plan = plan_for_context(&moe(), &budget, CONTEXT);
        assert_eq!(plan.status, PlanStatus::RunsFromDisk);
        assert!(plan.requires_closing_apps);
        budget.ram_budget = 2 * GIB;
        let plan = plan_for_context(&moe(), &budget, CONTEXT);
        assert!(!plan.requires_closing_apps);
        assert_eq!(plan.memory.ram.used(), 2 * GIB);
    }

    #[test]
    fn shared_weights_come_before_experts_in_a_small_vram() {
        // 300 MiB of overhead leaves room for 3 layers' shared part, and no experts
        let plan = plan_for_context(&moe(), &machine(12 * 1024, Some(512)), CONTEXT);
        assert_eq!((plan.gpu_layers, plan.gpu_expert_layers), (3, Some(0)));
        assert!(has_reason(&plan, ReasonKey::SharedPartlyOnGpu));
        let plan = plan_for_context(&moe(), &machine(12 * 1024, Some(320)), CONTEXT);
        assert_eq!(plan.device_mode, DeviceMode::Cpu);
        assert!(has_reason(&plan, ReasonKey::GpuTooSmall));
    }

    #[test]
    fn dense_models_never_use_the_disk_tier() {
        let profile = dense();
        assert!(!profile.is_moe());
        for vram in [None, Some(3 * 1024)] {
            let plan = plan_for_context(&profile, &machine(4 * 1024, vram), CONTEXT);
            assert_eq!(plan.status, PlanStatus::ExceedsRam);
            assert!(plan.tiers.disk.is_none());
            assert_eq!(plan.gpu_expert_layers, None);
            assert_eq!(plan.estimated_tokens_per_second, None);
        }
    }

    #[test]
    fn dense_estimates_cover_gpu_and_hybrid_plans() {
        let profile = dense();
        let plan = plan_for_context(&profile, &machine(12 * 1024, Some(16 * 1024)), CONTEXT);
        assert_eq!(plan.device_mode, DeviceMode::Gpu);
        assert!((seconds_per_token(&plan) - (8.0 + 0.5625) / 128.0).abs() < 1e-9);
        let plan = plan_for_context(&profile, &machine(12 * 1024, Some(3 * 1024)), CONTEXT);
        assert_eq!((plan.device_mode, plan.gpu_layers), (DeviceMode::Hybrid, 2));
        // 2 layers in VRAM; 6 layers and the output projection in RAM
        let expected = 2.125 / 128.0 + (6.0 * 1.0625 + 0.0625) / 16.0;
        assert!((seconds_per_token(&plan) - expected).abs() < 1e-9);
    }
}
