use serde::Serialize;

use super::analysis::RemoteModel;
use super::client::{Gate, RepoInfo};
use super::error::HfError;
use super::quants::{QualityTier, QuantFiles, quality_rank};
use crate::benchmark::MeasuredBandwidth;
use crate::recommender::{DeviceMode, MemoryBudget, Plan, PlanStatus, recommend};

// Generation on the CPU is bound by memory bandwidth, so its speed falls with the file size.
// A higher-quality quant is recommended only while it keeps this share of the speed of the
// fastest quant that runs as well
pub const MIN_SPEED_SHARE: f64 = 0.7;
// Without a measured speed, the recommendation stops at the usual size and quality balance
pub const BALANCED_CEILING: &str = "Q5_K_M";

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "kind"
)]
pub enum RecommendationReason {
    // The best quality that keeps MIN_SPEED_SHARE of the fastest quant's estimated speed
    KeepsSpeed {
        status: PlanStatus,
        fastest: String,
        speed_share_percent: u8,
        min_speed_share_percent: u8,
    },
    // No measured speed: the best quality up to BALANCED_CEILING
    Balanced {
        status: PlanStatus,
        ceiling: String,
    },
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuantPlan {
    pub quant: String,
    pub quality: QualityTier,
    pub size_bytes: u64,
    pub file_count: usize,
    // Higher is better; see `quality_rank`
    pub quality_rank: u8,
    // Only on the CPU and with a measured bandwidth
    pub estimated_tokens_per_second: Option<f64>,
    // None when the header could not be read
    pub plan: Option<Plan>,
    pub error: Option<HfError>,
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
    pub recommended: Option<String>,
    pub reason: Option<RecommendationReason>,
    // Measured on this machine and backend; speeds are estimated from it
    pub bandwidth: Option<MeasuredBandwidth>,
    // Set when no header could be read, e.g. a gated repo without access
    pub access_error: Option<HfError>,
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
    bandwidth: Option<MeasuredBandwidth>,
) -> RepoPlans {
    let mut access_error = None;
    let mut architecture = None;
    let mut parameter_count = None;
    let plans: Vec<QuantPlan> = quants
        .into_iter()
        .zip(models)
        .map(|(quant, model)| {
            let (plan, error) = match model {
                Ok(model) => {
                    architecture = architecture.take().or(model.architecture);
                    parameter_count = parameter_count.or(model.parameter_count);
                    (Some(recommend(&model.profile, budget)), None)
                }
                Err(error) if is_repo_wide(&error) => {
                    access_error.get_or_insert(error);
                    (None, None)
                }
                Err(error) => (None, Some(error)),
            };
            let estimated_tokens_per_second = plan
                .as_ref()
                .filter(|p| p.device_mode == DeviceMode::Cpu && quant.size_bytes > 0)
                .and(bandwidth)
                .map(|b| b.bytes_per_second / quant.size_bytes as f64);
            QuantPlan {
                quality_rank: quality_rank(&quant.quant),
                estimated_tokens_per_second,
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
    let choice = recommend_quant(&plans);
    RepoPlans {
        recommended: choice.as_ref().map(|(quant, _)| quant.clone()),
        reason: choice.map(|(_, reason)| reason),
        bandwidth,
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

fn best(candidates: Vec<&QuantPlan>) -> Option<&QuantPlan> {
    candidates.into_iter().max_by(|a, b| {
        a.quality_rank
            .cmp(&b.quality_rank)
            .then(b.size_bytes.cmp(&a.size_bytes))
    })
}

// The best quality type among the quants that run comfortably, or else tightly. With speed
// estimates it must keep MIN_SPEED_SHARE of the fastest one's speed; without them it stops at
// BALANCED_CEILING. Equal types prefer the smaller, faster file
pub fn recommend_quant(plans: &[QuantPlan]) -> Option<(String, RecommendationReason)> {
    for status in [PlanStatus::Comfortable, PlanStatus::Tight] {
        let runs: Vec<&QuantPlan> = plans
            .iter()
            .filter(|q| q.plan.as_ref().is_some_and(|p| p.status == status))
            .collect();
        if runs.is_empty() {
            continue;
        }
        let fastest = runs
            .iter()
            .filter_map(|q| q.estimated_tokens_per_second.map(|speed| (q, speed)))
            .max_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((fastest, top)) = fastest {
            let keeps = |q: &&QuantPlan| {
                q.estimated_tokens_per_second
                    .is_none_or(|speed| speed >= top * MIN_SPEED_SHARE)
            };
            let chosen = best(runs.iter().copied().filter(keeps).collect())?;
            let share = chosen.estimated_tokens_per_second.map_or(1.0, |s| s / top);
            return Some((
                chosen.quant.clone(),
                RecommendationReason::KeepsSpeed {
                    status,
                    fastest: fastest.quant.clone(),
                    speed_share_percent: percent(share),
                    min_speed_share_percent: percent(MIN_SPEED_SHARE),
                },
            ));
        }
        let ceiling = quality_rank(BALANCED_CEILING);
        let balanced: Vec<&QuantPlan> = runs
            .iter()
            .copied()
            .filter(|q| q.quality_rank <= ceiling)
            .collect();
        let chosen = best(if balanced.is_empty() { runs } else { balanced })?;
        return Some((
            chosen.quant.clone(),
            RecommendationReason::Balanced {
                status,
                ceiling: BALANCED_CEILING.to_owned(),
            },
        ));
    }
    None
}

fn percent(share: f64) -> u8 {
    (share * 100.0).round().clamp(0.0, 100.0) as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recommender::{GpuBudget, ModelProfile};

    fn model(file_size_bytes: u64) -> RemoteModel {
        RemoteModel {
            name: None,
            architecture: Some("llama".into()),
            parameter_count: Some(4_000_000_000),
            context_length: Some(4096),
            profile: ModelProfile {
                layer_bytes: vec![file_size_bytes / 4; 4],
                non_layer_bytes: 0,
                output_bytes: 0,
                kv_bytes_per_token_per_layer: 1024,
                max_context: Some(4096),
                file_size_bytes,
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
    fn budget() -> MemoryBudget {
        MemoryBudget {
            ram_total: 16 * GB,
            ram_available: 8 * GB,
            ram_budget: 6 * GB,
            ram_budget_if_closed: 12 * GB,
            swap_bytes: 0,
            gpu: GpuBudget::NotUsable,
            threads: Some(4),
            measured_threads: None,
            power_saving: None,
        }
    }

    fn plans_for(names: &[(&str, u64)], bandwidth: Option<MeasuredBandwidth>) -> RepoPlans {
        let quants = names.iter().map(|(n, size)| quant(n, *size)).collect();
        let models = names.iter().map(|(_, size)| Ok(model(*size))).collect();
        plan_quants(&repo(), quants, models, &budget(), bandwidth)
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
            model_bytes: 2_500 * MB,
            tokens_per_second: bytes_per_second / (2_500 * MB) as f64,
        }
    }

    #[test]
    fn stops_at_the_balanced_ceiling_without_a_measurement() {
        let plans = plans_for(&QWEN3_4B, None);
        assert!(plans.quants.iter().all(|q| {
            q.plan
                .as_ref()
                .is_some_and(|p| p.status == PlanStatus::Comfortable)
        }));
        assert!(
            plans
                .quants
                .iter()
                .all(|q| q.estimated_tokens_per_second.is_none())
        );
        assert_eq!(plans.recommended.as_deref(), Some("Q5_K_M"));
        assert!(matches!(
            plans.reason,
            Some(RecommendationReason::Balanced { .. })
        ));
    }

    #[test]
    fn keeps_most_of_the_fastest_speed_with_a_measurement() {
        let plans = plans_for(&QWEN3_4B, Some(bandwidth(20e9)));
        let q4 = &plans.quants[0];
        assert!(
            (q4.estimated_tokens_per_second.expect("speed") - 20e9 / (2_497 * MB) as f64).abs()
                < 1e-9
        );
        // Q6_K keeps 2497/3306 = 76% of Q4_K_M's speed, Q8_0 only 58%
        assert_eq!(plans.recommended.as_deref(), Some("Q6_K"));
        assert!(matches!(
            plans.reason,
            Some(RecommendationReason::KeepsSpeed { speed_share_percent: 76, min_speed_share_percent: 70, ref fastest, .. })
                if fastest == "Q4_K_M"
        ));
    }

    #[test]
    fn serializes_the_reason_in_camel_case() {
        let plans = plans_for(&QWEN3_4B, Some(bandwidth(20e9)));
        let json = serde_json::to_value(&plans.reason).expect("json");
        assert_eq!(json["kind"], "keepsSpeed");
        assert_eq!(json["speedSharePercent"], 76);
    }

    #[test]
    fn ranks_by_type_not_by_size() {
        // A Q3_K_M file larger than the Q4_0 one must not win over it
        let plans = plans_for(&[("Q4_0", 409 * MB), ("Q3_K_M", 412 * MB)], None);
        assert_eq!(plans.recommended.as_deref(), Some("Q4_0"));
        let plans = plans_for(
            &[("Q4_0", 409 * MB), ("Q3_K_M", 412 * MB)],
            Some(bandwidth(20e9)),
        );
        assert_eq!(plans.recommended.as_deref(), Some("Q4_0"));
    }

    #[test]
    fn falls_back_to_tight_and_skips_what_does_not_run() {
        // Q8_0 exceeds the 6 GB budget; nothing is comfortable at 30 GB
        let plans = plans_for(&[("F16", 30 * GB)], None);
        assert_eq!(plans.recommended, None);
        let plans = plans_for(&[("Q4_K_M", 2 * GB), ("F16", 30 * GB)], None);
        assert_eq!(plans.recommended.as_deref(), Some("Q4_K_M"));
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
            &budget(),
            None,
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
}
