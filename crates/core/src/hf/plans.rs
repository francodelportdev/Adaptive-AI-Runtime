use serde::{Deserialize, Serialize};

use super::analysis::RemoteModel;
use super::client::{Gate, RepoInfo};
use super::error::HfError;
use super::quants::{QualityTier, QuantFiles, quality_rank};
use crate::benchmark::MeasuredBandwidth;
use crate::recommender::{MemoryBudget, Plan, PlanStatus, UsabilityLevel, recommend};

// Generation on the CPU is bound by memory bandwidth, so its speed falls with the bytes read
// per token. The balanced choice moves to a higher-quality quant only while it keeps this
// share of the speed of the fastest quant that runs as well
pub const MIN_SPEED_SHARE: f64 = 0.7;
// Smaller contexts hold little more than a short question and answer, so no quant that only
// fits with less is recommended
pub const MIN_USEFUL_CONTEXT: u64 = 4096;

// Runs from memory with a context worth using
pub fn fits(plan: &Plan) -> bool {
    matches!(plan.status, PlanStatus::Comfortable | PlanStatus::Tight)
        && plan.context_size >= MIN_USEFUL_CONTEXT
}

// Below this size, models lose more from 3-bit quantization, so the balanced choice keeps
// to 4-bit types or better
pub const SMALL_MODEL_PARAMETERS: u64 = 8_000_000_000;

// Order of the tiers, best last; unknown names cannot be judged and are not ranked
fn tier_level(tier: QualityTier) -> Option<u8> {
    match tier {
        QualityTier::VeryLow => Some(1),
        QualityTier::Low => Some(2),
        QualityTier::Balanced => Some(3),
        QualityTier::High => Some(4),
        QualityTier::NearOriginal => Some(5),
        QualityTier::Original => Some(6),
        QualityTier::Unknown => None,
    }
}

fn at_least(tier: QualityTier, floor: QualityTier) -> bool {
    match (tier_level(tier), tier_level(floor)) {
        (Some(tier), Some(floor)) => tier >= floor,
        // A name that says nothing about quality is not ruled out
        _ => true,
    }
}

// The lowest tier the balanced choice accepts: never below 3-bit, and 4-bit for small models
pub fn balanced_floor(parameter_count: Option<u64>) -> QualityTier {
    match parameter_count {
        Some(count) if count < SMALL_MODEL_PARAMETERS => QualityTier::Balanced,
        _ => QualityTier::Low,
    }
}

// Without a measured speed, the balanced choice stops at the usual size and quality balance
pub const BALANCED_CEILING: &str = "Q5_K_M";

// What the user cares about most when picking a quant; saved in the settings
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum QuantPriority {
    // The fastest quant that runs comfortably
    Speed,
    // The best quality that keeps the largest comfortable context and most of the speed
    #[default]
    Balanced,
    // The best quality that runs comfortably
    Quality,
    // The quant that allows the largest context
    Context,
}

impl QuantPriority {
    pub const ALL: [Self; 4] = [Self::Speed, Self::Balanced, Self::Quality, Self::Context];
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuantPlan {
    pub quant: String,
    pub quality: QualityTier,
    // Higher is better; see `quality_rank`
    pub quality_rank: u8,
    pub size_bytes: u64,
    pub file_count: usize,
    // Weights read per generated token: less than the file for mixture-of-experts models
    pub bytes_per_token: Option<u64>,
    // None when a tier the plan uses was not measured
    pub estimated_tokens_per_second: Option<f64>,
    // None when the header could not be read
    pub plan: Option<Plan>,
    pub error: Option<HfError>,
}

impl QuantPlan {
    fn bytes_read(&self) -> u64 {
        self.bytes_per_token.unwrap_or(self.size_bytes).max(1)
    }

    fn context(&self) -> u64 {
        self.plan.as_ref().map_or(0, |p| p.context_size)
    }
}

// Which rule picked a recommendation
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "kind"
)]
pub enum Rule {
    Fastest,
    // Among the quants with the largest context: the best quality keeping MIN_SPEED_SHARE
    KeepsSpeed { min_speed_share_percent: u8 },
    // Among the quants with the largest context, without a measured speed: the best quality
    // up to BALANCED_CEILING
    Balanced { ceiling: String },
    // The best quality that is at least usable at its estimated speed
    BestQuality,
    // Nothing reaches a usable speed, so the best quality that runs, slowly
    BestQualitySlow,
    // The balanced choice among the quants that allow the largest context
    LargestContext,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Comparison {
    Higher,
    Same,
    Lower,
}

// What the recommendation gains and loses against another choice
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tradeoff {
    pub compared_to: String,
    pub quality: Comparison,
    // Estimated from the bytes read per token; negative is slower
    pub speed_change_percent: i32,
    pub context_size: u64,
    pub compared_context_size: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Recommendation {
    pub quant: String,
    // So a choice below the balanced tier can say what it costs
    pub quality: QualityTier,
    pub status: PlanStatus,
    pub rule: Rule,
    pub tradeoff: Option<Tradeoff>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Recommendations {
    pub speed: Option<Recommendation>,
    pub balanced: Option<Recommendation>,
    pub quality: Option<Recommendation>,
    pub context: Option<Recommendation>,
}

impl Recommendations {
    pub fn get(&self, priority: QuantPriority) -> Option<&Recommendation> {
        match priority {
            QuantPriority::Speed => self.speed.as_ref(),
            QuantPriority::Balanced => self.balanced.as_ref(),
            QuantPriority::Quality => self.quality.as_ref(),
            QuantPriority::Context => self.context.as_ref(),
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoPlans {
    pub id: String,
    pub revision: String,
    pub url: String,
    pub license: Option<String>,
    pub gated: Gate,
    pub downloads: u64,
    pub likes: u64,
    pub architecture: Option<String>,
    pub parameter_count: Option<u64>,
    // From smallest to largest
    pub quants: Vec<QuantPlan>,
    // One per priority, so changing it needs no new request
    pub recommendations: Recommendations,
    // The saved priority and its choice
    pub priority: QuantPriority,
    pub recommended: Option<String>,
    // Measured on this machine and backend; speeds are estimated from it
    pub bandwidth: Option<MeasuredBandwidth>,
    // Set when no header could be read, e.g. a gated repo without access
    pub access_error: Option<HfError>,
    // The largest context a quant fits with, when every one that fits stays below
    // MIN_USEFUL_CONTEXT and nothing is recommended for that reason
    pub small_context_only: Option<u64>,
    // Every file failed in a way llama.cpp cannot load: not GGUF, an unsupported version or
    // a removed quantization type
    pub incompatible: bool,
    // Set when only quants below this tier fit, so nothing is recommended as balanced
    pub balanced_floor: Option<QualityTier>,
}

// Errors that would repeat for every quantization of the repo
fn is_repo_wide(error: &HfError) -> bool {
    matches!(
        error,
        HfError::Gated { .. }
            | HfError::InvalidToken
            | HfError::RateLimited { .. }
            | HfError::NotFound(_)
            | HfError::Network(_)
    )
}

pub fn plan_quants(
    repo: &RepoInfo,
    quants: Vec<QuantFiles>,
    models: Vec<Result<RemoteModel, HfError>>,
    budget: &MemoryBudget,
    priority: QuantPriority,
) -> RepoPlans {
    let mut access_error = None;
    let mut architecture = None;
    let mut parameter_count = None;
    let plans: Vec<QuantPlan> = quants
        .into_iter()
        .zip(models)
        .map(|(quant, model)| {
            let (plan, error, bytes_per_token) = match model {
                Ok(model) => {
                    architecture = architecture.take().or(model.architecture);
                    parameter_count = parameter_count.or(model.parameter_count);
                    let bytes = model.profile.bytes_per_token;
                    (Some(recommend(&model.profile, budget)), None, Some(bytes))
                }
                Err(error) if is_repo_wide(&error) => {
                    access_error.get_or_insert(error);
                    (None, None, None)
                }
                Err(error) => (None, Some(error), None),
            };
            QuantPlan {
                quality_rank: quality_rank(&quant.quant),
                estimated_tokens_per_second: plan
                    .as_ref()
                    .and_then(|p| p.estimated_tokens_per_second),
                bytes_per_token,
                quality: quant.quality,
                size_bytes: quant.size_bytes,
                file_count: quant.files.len(),
                quant: quant.quant,
                plan,
                error,
            }
        })
        .collect();
    // A partial failure is still worth showing next to the plans that worked
    if plans.iter().any(|q| q.plan.is_some()) {
        access_error = access_error.filter(|e| matches!(e, HfError::Gated { .. }));
    }
    let recommendations = recommend_all(&plans, parameter_count);
    let balanced_floor = (recommendations.balanced.is_none()
        && plans.iter().any(|q| q.plan.as_ref().is_some_and(fits)))
    .then(|| balanced_floor(parameter_count));
    let small_context_only = recommendations
        .balanced
        .is_none()
        .then(|| {
            plans
                .iter()
                .filter_map(|q| q.plan.as_ref())
                .filter(|p| matches!(p.status, PlanStatus::Comfortable | PlanStatus::Tight))
                .map(|p| p.context_size)
                .max()
        })
        .flatten();
    let incompatible = !plans.is_empty()
        && plans
            .iter()
            .all(|q| q.error.as_ref().is_some_and(HfError::is_incompatible));
    RepoPlans {
        small_context_only,
        incompatible,
        balanced_floor,
        recommended: recommendations.get(priority).map(|r| r.quant.clone()),
        recommendations,
        priority,
        bandwidth: budget.measured_bandwidth,
        id: repo.id.clone(),
        revision: repo.revision.clone(),
        url: repo.url.clone(),
        license: repo.license.clone(),
        gated: repo.gated,
        downloads: repo.downloads,
        likes: repo.likes,
        architecture,
        parameter_count,
        quants: plans,
        access_error,
    }
}

// Higher quality first; equal types prefer the smaller, faster file
fn best<'a>(candidates: impl Iterator<Item = &'a QuantPlan>) -> Option<&'a QuantPlan> {
    candidates.max_by(|a, b| {
        a.quality_rank
            .cmp(&b.quality_rank)
            .then(b.bytes_read().cmp(&a.bytes_read()))
    })
}

// The balanced rule over some candidates: the floor, then the largest context among them, then
// the best quality that keeps most of the speed of the fastest 4-bit or better quant
fn balanced_pick<'a>(
    candidates: &[&'a QuantPlan],
    floor: QualityTier,
) -> Option<(&'a QuantPlan, Rule)> {
    let allowed: Vec<&QuantPlan> = candidates
        .iter()
        .copied()
        .filter(|q| at_least(q.quality, floor))
        .collect();
    // 1- and 2-bit files are fast because they drop so much, so the speed to keep is measured
    // against the fastest 4-bit or better quant
    let reference = allowed.iter().copied().min_by(|a, b| {
        let rank = |q: &QuantPlan| !at_least(q.quality, QualityTier::Balanced);
        rank(a)
            .cmp(&rank(b))
            .then(a.bytes_read().cmp(&b.bytes_read()))
            .then(b.quality_rank.cmp(&a.quality_rank))
    })?;
    let largest_context = allowed.iter().map(|q| q.context()).max().unwrap_or(0);
    let widest = allowed
        .iter()
        .copied()
        .filter(|q| q.context() == largest_context);
    if allowed
        .iter()
        .any(|q| q.estimated_tokens_per_second.is_some())
    {
        let limit = reference.bytes_read() as f64 / MIN_SPEED_SHARE;
        let quick = widest.filter(|q| q.bytes_read() as f64 <= limit);
        let rule = Rule::KeepsSpeed {
            min_speed_share_percent: percent(MIN_SPEED_SHARE),
        };
        Some((best(quick)?, rule))
    } else {
        let ceiling = quality_rank(BALANCED_CEILING);
        let widest: Vec<&QuantPlan> = widest.collect();
        let balanced = widest.iter().copied().filter(|q| q.quality_rank <= ceiling);
        let chosen = best(balanced).or_else(|| best(widest.iter().copied()))?;
        let rule = Rule::Balanced {
            ceiling: BALANCED_CEILING.to_owned(),
        };
        Some((chosen, rule))
    }
}

// Usable or better when a speed is estimated; the same rounded speed the label shows
fn usable(quant: &QuantPlan) -> bool {
    quant
        .plan
        .as_ref()
        .and_then(|p| p.usability.as_ref())
        .is_some_and(|u| {
            matches!(
                u.level,
                UsabilityLevel::Interactive | UsabilityLevel::Usable
            )
        })
}

// Applies a priority to the quants that run comfortably, or else to those that fit tightly.
// No priority picks what is fast but useless (below the quality floor) or best but impractical
fn choose(
    plans: &[QuantPlan],
    priority: QuantPriority,
    floor: QualityTier,
) -> Option<(&QuantPlan, PlanStatus, Rule)> {
    for status in [PlanStatus::Comfortable, PlanStatus::Tight] {
        let runs: Vec<&QuantPlan> = plans
            .iter()
            .filter(|q| {
                q.plan
                    .as_ref()
                    .is_some_and(|p| p.status == status && p.context_size >= MIN_USEFUL_CONTEXT)
            })
            .collect();
        let allowed: Vec<&QuantPlan> = runs
            .iter()
            .copied()
            .filter(|q| at_least(q.quality, floor))
            .collect();
        let chosen = match priority {
            QuantPriority::Speed => allowed
                .iter()
                .copied()
                .min_by(|a, b| {
                    a.bytes_read()
                        .cmp(&b.bytes_read())
                        .then(b.quality_rank.cmp(&a.quality_rank))
                })
                .map(|q| (q, Rule::Fastest)),
            QuantPriority::Quality => {
                let estimated = allowed
                    .iter()
                    .any(|q| q.estimated_tokens_per_second.is_some());
                if !estimated {
                    best(allowed.iter().copied()).map(|q| (q, Rule::BestQuality))
                } else {
                    best(allowed.iter().copied().filter(|q| usable(q)))
                        .map(|q| (q, Rule::BestQuality))
                        .or_else(|| {
                            best(allowed.iter().copied()).map(|q| (q, Rule::BestQualitySlow))
                        })
                }
            }
            QuantPriority::Context => {
                let largest = runs.iter().map(|q| q.context()).max().unwrap_or(0);
                let widest: Vec<&QuantPlan> = runs
                    .iter()
                    .copied()
                    .filter(|q| q.context() == largest)
                    .collect();
                balanced_pick(&widest, floor).map(|(q, _)| (q, Rule::LargestContext))
            }
            QuantPriority::Balanced => balanced_pick(&runs, floor),
        };
        if let Some((quant, rule)) = chosen {
            return Some((quant, status, rule));
        }
    }
    None
}

// Each recommendation is compared with the balanced one; the balanced one with the fastest
pub fn recommend_all(plans: &[QuantPlan], parameter_count: Option<u64>) -> Recommendations {
    let floor = balanced_floor(parameter_count);
    let balanced = choose(plans, QuantPriority::Balanced, floor).map(|(q, _, _)| q);
    // Balanced is compared with the fastest 4-bit or better quant, like its speed rule
    let reference = plans
        .iter()
        .filter(|q| at_least(q.quality, QualityTier::Balanced))
        .filter(|q| q.plan.as_ref().is_some_and(fits))
        .min_by(|a, b| {
            a.bytes_read()
                .cmp(&b.bytes_read())
                .then(b.quality_rank.cmp(&a.quality_rank))
        });
    let build = |priority: QuantPriority| {
        let (chosen, status, rule) = choose(plans, priority, floor)?;
        let baseline = if priority == QuantPriority::Balanced {
            reference
        } else {
            balanced
        };
        let tradeoff = baseline
            .filter(|b| b.quant != chosen.quant)
            .map(|b| tradeoff(chosen, b));
        Some(Recommendation {
            quant: chosen.quant.clone(),
            quality: chosen.quality,
            status,
            rule,
            tradeoff,
        })
    };
    Recommendations {
        speed: build(QuantPriority::Speed),
        balanced: build(QuantPriority::Balanced),
        quality: build(QuantPriority::Quality),
        context: build(QuantPriority::Context),
    }
}

fn tradeoff(chosen: &QuantPlan, other: &QuantPlan) -> Tradeoff {
    let speed = other.bytes_read() as f64 / chosen.bytes_read() as f64;
    Tradeoff {
        compared_to: other.quant.clone(),
        quality: match chosen.quality_rank.cmp(&other.quality_rank) {
            std::cmp::Ordering::Greater => Comparison::Higher,
            std::cmp::Ordering::Equal => Comparison::Same,
            std::cmp::Ordering::Less => Comparison::Lower,
        },
        speed_change_percent: ((speed - 1.0) * 100.0).round() as i32,
        context_size: chosen.context(),
        compared_context_size: other.context(),
    }
}

fn percent(share: f64) -> u8 {
    (share * 100.0).round().clamp(0.0, 100.0) as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recommender::{DiskBudget, GpuBudget, ModelProfile};

    fn model(file_size_bytes: u64) -> RemoteModel {
        RemoteModel {
            name: None,
            architecture: Some("llama".into()),
            parameter_count: Some(4_000_000_000),
            context_length: Some(4096),
            profile: ModelProfile {
                layer_bytes: vec![file_size_bytes / 4; 4],
                expert_layer_bytes: vec![0; 4],
                expert_count: 0,
                expert_used_count: 0,
                non_layer_bytes: 0,
                output_bytes: 0,
                lookup_bytes: 0,
                kv_bytes_per_token_per_layer: 1024,
                max_context: Some(4096),
                file_size_bytes,
                bytes_per_token: file_size_bytes,
                weights_from_file_size: false,
            },
        }
    }

    fn quant(name: &str, size_bytes: u64) -> QuantFiles {
        QuantFiles {
            quant: name.into(),
            quality: super::super::quality_tier(name),
            files: Vec::new(),
            size_bytes,
        }
    }

    fn repo() -> RepoInfo {
        RepoInfo {
            id: "org/model".into(),
            revision: "abc".into(),
            downloads: 0,
            likes: 0,
            license: None,
            gated: Gate::Open,
            url: "https://huggingface.co/org/model".into(),
            files: Vec::new(),
        }
    }

    const GB: u64 = 1_000_000_000;

    // 16 GB of RAM with 8 GB free, no usable GPU
    fn budget(measured_bandwidth: Option<MeasuredBandwidth>) -> MemoryBudget {
        MemoryBudget {
            ram_total: 16 * GB,
            ram_available: 8 * GB,
            ram_budget: 6 * GB,
            ram_budget_if_closed: 12 * GB,
            swap_bytes: 0,
            gpu: GpuBudget::NotUsable,
            threads: Some(4),
            measured_threads: None,
            measured_bandwidth,
            vram_bandwidth: None,
            disk: DiskBudget::UNKNOWN,
            expert_placement: false,
            power_saving: None,
        }
    }

    fn plans_for(names: &[(&str, u64)], bandwidth: Option<MeasuredBandwidth>) -> RepoPlans {
        let quants = names.iter().map(|(n, size)| quant(n, *size)).collect();
        let models = names.iter().map(|(_, size)| Ok(model(*size))).collect();
        plan_quants(
            &repo(),
            quants,
            models,
            &budget(bandwidth),
            QuantPriority::Balanced,
        )
    }

    const MB: u64 = 1_000_000;

    // Qwen3-4B's files: everything runs comfortably on the test budget
    const QWEN3_4B: [(&str, u64); 5] = [
        ("Q4_K_M", 2_497 * MB),
        ("Q5_0", 2_824 * MB),
        ("Q5_K_M", 2_890 * MB),
        ("Q6_K", 3_306 * MB),
        ("Q8_0", 4_280 * MB),
    ];

    fn bandwidth(bytes_per_second: f64) -> MeasuredBandwidth {
        MeasuredBandwidth {
            bytes_per_second,
            bytes_per_token: 2_500 * MB,
            tokens_per_second: bytes_per_second / (2_500 * MB) as f64,
        }
    }

    // As on a machine where the larger files leave room for only 16K of context
    fn with_contexts(plans: &mut RepoPlans, contexts: &[u64]) {
        for (quant, context) in plans.quants.iter_mut().zip(contexts) {
            if let Some(plan) = quant.plan.as_mut() {
                plan.context_size = *context;
            }
        }
        plans.recommendations = recommend_all(&plans.quants, plans.parameter_count);
    }

    fn pick(plans: &RepoPlans, priority: QuantPriority) -> &str {
        plans
            .recommendations
            .get(priority)
            .map_or("", |r| r.quant.as_str())
    }

    const K: u64 = 1024;

    #[test]
    fn speed_picks_the_fastest_comfortable_quant() {
        let plans = plans_for(&QWEN3_4B, Some(bandwidth(20e9)));
        assert_eq!(pick(&plans, QuantPriority::Speed), "Q4_K_M");
        let speed = plans.recommendations.speed.as_ref().expect("speed");
        assert_eq!(speed.rule, Rule::Fastest);
        // Compared with the balanced Q6_K: lower quality, 32% faster
        let tradeoff = speed.tradeoff.as_ref().expect("tradeoff");
        assert_eq!(tradeoff.compared_to, "Q6_K");
        assert_eq!(tradeoff.quality, Comparison::Lower);
        assert_eq!(tradeoff.speed_change_percent, 32);
    }

    #[test]
    fn balanced_keeps_most_of_the_speed_with_a_measurement() {
        let plans = plans_for(&QWEN3_4B, Some(bandwidth(20e9)));
        let q4 = &plans.quants[0];
        assert!(
            (q4.estimated_tokens_per_second.expect("speed") - 20e9 / (2_497 * MB) as f64).abs()
                < 1e-9
        );
        // Q6_K reads 2497/3306 = 76% as fast as Q4_K_M, Q8_0 only 58%
        assert_eq!(plans.recommended.as_deref(), Some("Q6_K"));
        let balanced = plans.recommendations.balanced.as_ref().expect("balanced");
        assert_eq!(
            balanced.rule,
            Rule::KeepsSpeed {
                min_speed_share_percent: 70
            }
        );
        let tradeoff = balanced.tradeoff.as_ref().expect("tradeoff");
        assert_eq!(
            (tradeoff.compared_to.as_str(), tradeoff.quality),
            ("Q4_K_M", Comparison::Higher)
        );
        assert_eq!(tradeoff.speed_change_percent, -24);
    }

    #[test]
    fn balanced_stops_at_the_ceiling_without_a_measurement() {
        let plans = plans_for(&QWEN3_4B, None);
        assert!(
            plans
                .quants
                .iter()
                .all(|q| q.estimated_tokens_per_second.is_none())
        );
        assert_eq!(plans.recommended.as_deref(), Some("Q5_K_M"));
        assert!(matches!(
            plans.recommendations.balanced.as_ref().map(|r| &r.rule),
            Some(Rule::Balanced { .. })
        ));
    }

    #[test]
    fn balanced_never_gives_up_context() {
        for bandwidth in [None, Some(bandwidth(20e9))] {
            let mut plans = plans_for(&QWEN3_4B, bandwidth);
            with_contexts(&mut plans, &[32 * K, 32 * K, 16 * K, 16 * K, 16 * K]);
            assert_eq!(pick(&plans, QuantPriority::Balanced), "Q5_0");
        }
    }

    #[test]
    fn quality_picks_the_best_comfortable_type() {
        let mut plans = plans_for(&QWEN3_4B, Some(bandwidth(20e9)));
        with_contexts(&mut plans, &[32 * K, 32 * K, 16 * K, 16 * K, 16 * K]);
        let quality = plans.recommendations.quality.as_ref().expect("quality");
        assert_eq!(
            (quality.quant.as_str(), &quality.rule),
            ("Q8_0", &Rule::BestQuality)
        );
        // Shows what it costs against the balanced Q5_0
        let tradeoff = quality.tradeoff.as_ref().expect("tradeoff");
        assert_eq!(tradeoff.compared_to, "Q5_0");
        assert_eq!(tradeoff.speed_change_percent, -34);
        assert_eq!(
            (tradeoff.context_size, tradeoff.compared_context_size),
            (16 * K, 32 * K)
        );
    }

    #[test]
    fn context_picks_the_largest_context_then_quality() {
        let mut plans = plans_for(&QWEN3_4B, None);
        with_contexts(&mut plans, &[32 * K, 16 * K, 16 * K, 16 * K, 8 * K]);
        assert_eq!(pick(&plans, QuantPriority::Context), "Q4_K_M");
        // When every quant allows the same context, the balanced rule decides
        with_contexts(&mut plans, &[32 * K; 5]);
        assert_eq!(pick(&plans, QuantPriority::Context), "Q5_K_M");
    }

    #[test]
    fn ranks_by_type_not_by_size() {
        // A Q3_K_M file larger than the Q4_0 one must not win over it
        for bandwidth in [None, Some(bandwidth(20e9))] {
            let plans = plans_for(&[("Q4_0", 409 * MB), ("Q3_K_M", 412 * MB)], bandwidth);
            assert_eq!(pick(&plans, QuantPriority::Balanced), "Q4_0");
            assert_eq!(pick(&plans, QuantPriority::Quality), "Q4_0");
            assert_eq!(pick(&plans, QuantPriority::Speed), "Q4_0");
        }
    }

    #[test]
    fn estimates_moe_speed_from_the_experts_used() {
        // All of the weights are experts, a quarter of them used
        let mut moe = model(4 * GB);
        moe.profile.expert_layer_bytes = moe.profile.layer_bytes.clone();
        moe.profile.expert_count = 8;
        moe.profile.expert_used_count = 2;
        moe.profile.bytes_per_token = GB;
        let plans = plan_quants(
            &repo(),
            vec![quant("Q4_K_M", 4 * GB)],
            vec![Ok(moe)],
            &budget(Some(bandwidth(20e9))),
            QuantPriority::Balanced,
        );
        let speed = plans.quants[0].estimated_tokens_per_second.expect("speed");
        assert!((speed - 20.0).abs() < 1e-9, "{speed}");
    }

    #[test]
    fn falls_back_to_tight_and_skips_what_does_not_run() {
        let plans = plans_for(&[("F16", 30 * GB)], None);
        assert_eq!(plans.recommended, None);
        let plans = plans_for(&[("Q4_K_M", 2 * GB), ("F16", 30 * GB)], None);
        assert_eq!(plans.recommended.as_deref(), Some("Q4_K_M"));
    }

    #[test]
    fn serializes_in_camel_case() {
        let plans = plans_for(&QWEN3_4B, Some(bandwidth(20e9)));
        let json = serde_json::to_value(&plans.recommendations).expect("json");
        assert_eq!(json["balanced"]["rule"]["kind"], "keepsSpeed");
        assert_eq!(json["balanced"]["rule"]["minSpeedSharePercent"], 70);
        assert_eq!(json["speed"]["tradeoff"]["speedChangePercent"], 32);
    }

    #[test]
    fn reports_a_gated_repo_once() {
        let gated = || HfError::Gated {
            repo: "org/model".into(),
            url: "https://huggingface.co/org/model".into(),
        };
        let plans = plan_quants(
            &repo(),
            vec![quant("Q4_K_M", GB), quant("Q8_0", 2 * GB)],
            vec![Err(gated()), Err(gated())],
            &budget(None),
            QuantPriority::Balanced,
        );
        assert!(matches!(plans.access_error, Some(HfError::Gated { .. })));
        assert!(
            plans
                .quants
                .iter()
                .all(|q| q.plan.is_none() && q.error.is_none())
        );
        assert_eq!(plans.recommended, None);
    }

    #[test]
    fn recommends_nothing_below_the_minimum_context() {
        let mut small = model(2_497 * MB);
        small.profile.max_context = Some(2048);
        let plans = plan_quants(
            &repo(),
            vec![quant("Q4_K_M", 2_497 * MB)],
            vec![Ok(small)],
            &budget(None),
            QuantPriority::Balanced,
        );
        assert_eq!(
            plans.quants[0].plan.as_ref().map(|p| p.context_size),
            Some(2048)
        );
        assert_eq!(plans.recommended, None);
        assert_eq!(plans.recommendations, Recommendations::default());
        assert_eq!(plans.small_context_only, Some(2048));
        assert!(!plans.incompatible);

        let roomy = plans_for(&QWEN3_4B, None);
        assert_eq!(roomy.small_context_only, None);
    }

    #[test]
    fn marks_repos_llama_cpp_cannot_load() {
        use crate::model::ModelError;
        let quants = vec![quant("Q4_0_4_4", GB), quant("Q4_0_4_8", GB)];
        let errors = || HfError::Model(ModelError::UnsupportedQuantization("Q4_0_4_4"));
        let plans = plan_quants(
            &repo(),
            quants,
            vec![Err(errors()), Err(errors())],
            &budget(None),
            QuantPriority::Balanced,
        );
        assert!(plans.incompatible);
        assert_eq!(
            plans.quants[0].error.as_ref().map(HfError::kind),
            Some("unsupportedQuantization")
        );

        let quants = vec![quant("Q4_K_M", GB), quant("Q5_0", GB)];
        let mixed = vec![Err(errors()), Err(HfError::HeaderTooLarge(1))];
        let plans = plan_quants(
            &repo(),
            quants,
            mixed,
            &budget(None),
            QuantPriority::Balanced,
        );
        assert!(!plans.incompatible);
    }

    // unsloth/Qwen3-4B-Instruct-2507-GGUF, with 1- and 2-bit files much faster than the rest
    fn qwen3_4b_2507(bandwidth: Option<MeasuredBandwidth>) -> RepoPlans {
        #[derive(serde::Deserialize)]
        struct File {
            path: String,
            size: u64,
        }
        let files: Vec<File> =
            serde_json::from_str(include_str!("fixtures/files-qwen3-4b-instruct-2507.json"))
                .expect("fixture");
        let files: Vec<crate::hf::RepoFile> = files
            .into_iter()
            .map(|f| crate::hf::RepoFile {
                path: f.path,
                size_bytes: f.size,
                sha256: None,
            })
            .collect();
        let quants = super::super::group_quants(&files);
        let models = quants.iter().map(|q| Ok(model(q.size_bytes))).collect();
        plan_quants(
            &repo(),
            quants,
            models,
            &budget(bandwidth),
            QuantPriority::Balanced,
        )
    }

    #[test]
    fn balanced_ignores_extreme_low_bit_files() {
        for bandwidth in [None, Some(bandwidth(20e9)), Some(bandwidth(8e9))] {
            let plans = qwen3_4b_2507(bandwidth);
            assert_eq!(plans.quants.len(), 26);
            let balanced = plans.recommendations.balanced.as_ref().expect("balanced");
            assert_ne!(balanced.quant, "UD-IQ2_M");
            // A 4B model stays at 4-bit or better
            assert!(
                at_least(balanced.quality, QualityTier::Balanced),
                "{}",
                balanced.quant
            );
            assert_eq!(plans.balanced_floor, None);
        }
        // Measured against IQ4_XS (2.27 GB), not UD-IQ1_S: Q6_K reads 3.31 GB, just under
        // 70% of its speed, so Q5_K_M is the best that keeps it
        let plans = qwen3_4b_2507(Some(bandwidth(20e9)));
        assert_eq!(pick(&plans, QuantPriority::Balanced), "Q5_K_M");
    }

    #[test]
    fn balanced_recommends_nothing_below_the_floor() {
        // Only 2- and 3-bit files fit
        let names = [
            ("Q2_K", 1_669 * MB),
            ("Q3_K_M", 2_075 * MB),
            ("F16", 30 * GB),
        ];
        let plans = plans_for(&names, Some(bandwidth(20e9)));
        assert_eq!(plans.recommended, None);
        assert_eq!(plans.balanced_floor, Some(QualityTier::Balanced));
        // Speed keeps the same floor, so nothing is picked
        assert_eq!(pick(&plans, QuantPriority::Speed), "");

        // Larger models accept 3-bit, never 2-bit
        let mut large = plans_for(&names, Some(bandwidth(20e9)));
        large.parameter_count = Some(14_000_000_000);
        large.recommendations = recommend_all(&large.quants, large.parameter_count);
        assert_eq!(pick(&large, QuantPriority::Balanced), "Q3_K_M");
        let two_bit = plans_for(&[("Q2_K", 1_669 * MB)], None);
        assert_eq!(
            recommend_all(&two_bit.quants, Some(14_000_000_000)).balanced,
            None
        );
    }

    #[test]
    fn no_priority_picks_useless_or_impractical_files() {
        // 15 GB/s: F16 reads 8.05 GB per token, 1.9 tok/s, below the usable 2 tok/s
        let plans = qwen3_4b_2507(Some(bandwidth(15e9)));
        let picks: Vec<&str> = QuantPriority::ALL
            .iter()
            .map(|p| pick(&plans, *p))
            .collect();
        assert_eq!(picks, ["IQ4_XS", "Q5_K_M", "Q8_0", "Q5_K_M"]);
        let quality = plans.recommendations.quality.as_ref().expect("quality");
        assert_eq!(quality.rule, Rule::BestQuality);
        // The 1- and 2-bit files stay in the table, never as a pick
        assert!(
            plans
                .quants
                .iter()
                .any(|q| q.quant == "UD-IQ1_S" && q.plan.is_some())
        );
    }

    #[test]
    fn quality_falls_back_to_the_best_and_says_it_is_slow() {
        // 2 GB/s: even IQ4_XS stays below 1 tok/s
        let plans = qwen3_4b_2507(Some(bandwidth(2e9)));
        let quality = plans.recommendations.quality.as_ref().expect("quality");
        // F16 does not fit comfortably in the test budget, so Q8_0 is the best that does
        assert_eq!(
            (quality.quant.as_str(), &quality.rule),
            ("Q8_0", &Rule::BestQualitySlow)
        );
        // Without a speed estimate, quality alone decides
        let unmeasured = qwen3_4b_2507(None);
        assert_eq!(pick(&unmeasured, QuantPriority::Quality), "Q8_0");
    }

    #[test]
    fn speed_keeps_the_quality_floor() {
        let names = [
            ("Q2_K", 1_669 * MB),
            ("Q3_K_M", 2_075 * MB),
            ("Q4_0", 2_375 * MB),
        ];
        let plans = plans_for(&names, Some(bandwidth(20e9)));
        assert_eq!(pick(&plans, QuantPriority::Speed), "Q4_0");
        let large = recommend_all(&plans.quants, Some(14_000_000_000));
        assert_eq!(large.speed.map(|r| r.quant).as_deref(), Some("Q3_K_M"));
    }
}
