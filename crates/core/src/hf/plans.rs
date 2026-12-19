use serde::Serialize;

use super::analysis::RemoteModel;
use super::client::{Gate, RepoInfo};
use super::error::HfError;
use super::quants::{QualityTier, QuantFiles};
use crate::recommender::{MemoryBudget, Plan, PlanStatus, recommend};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuantPlan {
    pub quant: String,
    pub quality: QualityTier,
    pub size_bytes: u64,
    pub file_count: usize,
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
            QuantPlan {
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
    RepoPlans {
        recommended: recommended(&plans),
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

// The largest file runs comfortably; when none does, the largest that fits tightly.
// Within one repo a larger file of the same model keeps more of its quality
pub fn recommended(plans: &[QuantPlan]) -> Option<String> {
    let largest_with = |status: PlanStatus| {
        plans
            .iter()
            .filter(|q| q.plan.as_ref().is_some_and(|p| p.status == status))
            .max_by_key(|q| q.size_bytes)
            .map(|q| q.quant.clone())
    };
    largest_with(PlanStatus::Comfortable).or_else(|| largest_with(PlanStatus::Tight))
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

    #[test]
    fn recommends_the_largest_comfortable_quant() {
        let quants = vec![
            quant("Q4_K_M", 2 * GB),
            quant("Q8_0", 4 * GB),
            quant("F16", 30 * GB),
        ];
        let models = vec![Ok(model(2 * GB)), Ok(model(4 * GB)), Ok(model(30 * GB))];
        let plans = plan_quants(&repo(), quants, models, &budget());
        let statuses: Vec<Option<PlanStatus>> = plans
            .quants
            .iter()
            .map(|q| q.plan.as_ref().map(|p| p.status))
            .collect();
        assert_eq!(statuses[0], Some(PlanStatus::Comfortable));
        assert_ne!(statuses[2], Some(PlanStatus::Comfortable));
        assert_eq!(plans.recommended.as_deref(), Some("Q8_0"));
        assert!(plans.access_error.is_none());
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
