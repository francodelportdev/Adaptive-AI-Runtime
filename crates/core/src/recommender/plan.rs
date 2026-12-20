use std::collections::BTreeMap;

use serde::Serialize;

use super::budget::{GpuBudget, MIB, MemoryBudget};
use super::profile::ModelProfile;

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
    pub context_size: u64,
    pub max_context_size: Option<u64>,
    pub threads: Option<usize>,
    // False when the count is only a rule of thumb
    pub threads_measured: bool,
    // Generation speed on the CPU, from the measured bandwidth and the bytes read per token
    pub estimated_tokens_per_second: Option<f64>,
    pub bytes_per_token: u64,
    pub requires_closing_apps: bool,
    pub weights_from_file_size: bool,
    pub memory: MemoryBreakdown,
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
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(tag = "type", content = "value", rename_all = "camelCase")]
pub enum ReasonParam {
    Bytes(u64),
    Count(u64),
    Speed(f64),
    Text(&'static str),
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

use ReasonParam::{Bytes, Count, Speed, Text};

pub fn plan_for_context(profile: &ModelProfile, budget: &MemoryBudget, context: u64) -> Plan {
    let layers = profile.layer_count();
    let kv_per_layer = profile.kv_bytes_per_token_per_layer.saturating_mul(context);

    let gpu_layers = budget.gpu.vram_budget().map_or(0, |vram| {
        layers_fitting_in_vram(profile, kv_per_layer, vram)
    });
    let cpu_layers = layers - gpu_layers;
    let cpu_layer_count = usize::try_from(cpu_layers).unwrap_or(usize::MAX);

    let output_on_gpu = gpu_layers > 0 && gpu_layers == layers;
    let output_vram = if output_on_gpu {
        profile.output_bytes
    } else {
        0
    };

    let ram = RamUsage {
        budget_bytes: budget.ram_budget,
        budget_if_closed_bytes: budget.ram_budget_if_closed,
        weights_bytes: profile.layer_bytes[..cpu_layer_count]
            .iter()
            .fold(profile.non_layer_bytes - output_vram, |acc, &b| {
                acc.saturating_add(b)
            }),
        kv_bytes: kv_per_layer.saturating_mul(cpu_layers),
        overhead_bytes: if gpu_layers == 0 { RUNTIME_OVERHEAD } else { 0 },
    };
    let vram = budget.gpu.vram_budget().map(|vram_budget| VramUsage {
        budget_bytes: vram_budget,
        weights_bytes: profile.layer_bytes[cpu_layer_count..]
            .iter()
            .fold(output_vram, |acc, &b| acc.saturating_add(b)),
        kv_bytes: kv_per_layer.saturating_mul(gpu_layers),
        overhead_bytes: if gpu_layers > 0 { RUNTIME_OVERHEAD } else { 0 },
    });

    let ram_used = ram.used();
    let (status, requires_closing_apps) = if ram_used <= budget.ram_budget {
        let status = if within_percent(ram_used, budget.ram_budget) {
            PlanStatus::Comfortable
        } else {
            PlanStatus::Tight
        };
        (status, false)
    } else if ram_used <= budget.ram_budget_if_closed {
        (PlanStatus::Tight, true)
    } else if ram.kv_bytes + ram.overhead_bytes <= budget.ram_budget_if_closed {
        (PlanStatus::ExceedsRam, false)
    } else {
        (PlanStatus::DoesNotFit, false)
    };

    let device_mode = match gpu_layers {
        0 => DeviceMode::Cpu,
        g if g == layers => DeviceMode::Gpu,
        _ => DeviceMode::Hybrid,
    };

    let mut reasons = Vec::new();
    if profile.weights_from_file_size {
        reasons.push(Reason::new(
            ReasonKey::WeightsFromFileSize,
            &[("fileSize", Bytes(profile.file_size_bytes))],
        ));
    }
    reasons.push(offload_reason(profile, budget, gpu_layers, kv_per_layer));
    reasons.push(memory_reason(status, requires_closing_apps, &ram, budget));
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

    Plan {
        status,
        device_mode,
        gpu_layers,
        total_layers: layers,
        context_size: context,
        max_context_size: profile.max_context,
        threads,
        threads_measured: budget.measured_threads.is_some(),
        estimated_tokens_per_second: (device_mode == DeviceMode::Cpu
            && profile.bytes_per_token > 0)
            .then_some(budget.measured_bandwidth)
            .flatten()
            .map(|b| b.bytes_per_second / profile.bytes_per_token as f64),
        bytes_per_token: profile.bytes_per_token,
        requires_closing_apps,
        weights_from_file_size: profile.weights_from_file_size,
        memory: MemoryBreakdown { ram, vram },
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

// Offloads the last layers first, as llama.cpp does; each one brings its KV cache along
fn layers_fitting_in_vram(profile: &ModelProfile, kv_per_layer: u64, vram_budget: u64) -> u64 {
    let mut used = RUNTIME_OVERHEAD;
    let mut fitted = 0;
    for &layer in profile.layer_bytes.iter().rev() {
        used = used.saturating_add(layer).saturating_add(kv_per_layer);
        if used > vram_budget {
            break;
        }
        fitted += 1;
    }
    // Full offload also moves the output projection, as llama.cpp does
    if fitted == profile.layer_count() && used.saturating_add(profile.output_bytes) > vram_budget {
        fitted -= 1;
    }
    fitted
}

fn offload_reason(
    profile: &ModelProfile,
    budget: &MemoryBudget,
    gpu_layers: u64,
    kv_per_layer: u64,
) -> Reason {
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

    if gpu_layers == layers {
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
        let first_layer = profile.layer_bytes.last().copied().unwrap_or(0);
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
    let target_gpu_layers = plans.last().map_or(0, |plan| plan.gpu_layers);
    // Reaching the preferred context may cost a few layers; larger contexts never do
    let preferred_context = profile
        .max_context
        .map_or(PREFERRED_CONTEXT, |max| max.min(PREFERRED_CONTEXT));
    let tolerated_layers = profile.layer_count() * MAX_LAYERS_TRADED_PERCENT / 100;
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
            && plan.gpu_layers >= min_gpu_layers(plan.context_size)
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
        return plans
            .into_iter()
            .last()
            .unwrap_or_else(|| plan_for_context(profile, budget, smallest));
    };

    let mut plan = plans[index].clone();
    let larger_fit_with_fewer_layers = plans[..index].iter().any(|larger| {
        matches!(larger.status, PlanStatus::Comfortable | PlanStatus::Tight)
            && larger.gpu_layers < plan.gpu_layers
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
    if plan.gpu_layers < target_gpu_layers {
        plan.reasons.insert(
            1,
            Reason::new(
                ReasonKey::LayersTradedForContext,
                &[
                    ("tradedLayers", Count(target_gpu_layers - plan.gpu_layers)),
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
    use super::super::budget::{GIB, MeasuredThreads, MemoryBudget};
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
            non_layer_bytes: 200 * MIB,
            output_bytes: 0,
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
}
