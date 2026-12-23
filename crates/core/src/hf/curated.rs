use serde::{Deserialize, Serialize};

use super::error::HfError;
use super::plans::fits;
use super::quants::{QualityTier, QuantFiles, quality_rank};
use crate::recommender::{Plan, UsabilityLevel};

// Repos picked by hand, each one checked against the Hugging Face API (see the tests)
const CURATED: &str = include_str!("curated.json");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum UseCase {
    Chat,
    Coding,
    Reasoning,
    Lightweight,
}

impl UseCase {
    pub const ALL: [Self; 4] = [Self::Chat, Self::Coding, Self::Reasoning, Self::Lightweight];
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CuratedModel {
    pub repo: String,
    #[serde(rename = "use")]
    pub use_case: UseCase,
    // As Hugging Face reports it for the repo's GGUF files
    pub parameters: u64,
    pub moe: bool,
}

pub fn curated() -> Vec<CuratedModel> {
    // Checked by a test, so it only fails if the file is broken by hand
    serde_json::from_str(CURATED).unwrap_or_default()
}

// Architectures llama.cpp names for mixture-of-experts models; "qwen3moe", "lfm2moe" and the
// like are caught by their suffix
const MOE_ARCHITECTURES: [&str; 9] = [
    "gpt-oss",
    "mixtral",
    "dbrx",
    "deepseek2",
    "deepseek4",
    "qwen3next",
    "llama4",
    "glm-dsa",
    "glm5-next",
];

// From the architecture when it is known; otherwise from names such as "30B-A3B"
pub fn is_moe(architecture: Option<&str>, repo: &str) -> Option<bool> {
    if let Some(arch) = architecture {
        let arch = arch.to_lowercase();
        if arch.contains("moe") || MOE_ARCHITECTURES.contains(&arch.as_str()) {
            return Some(true);
        }
    }
    let name = repo.to_lowercase();
    let active_experts = name.split(['-', '_', '/', '.']).any(|part| {
        part.strip_prefix('a')
            .and_then(|rest| rest.strip_suffix('b'))
            .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
    });
    if active_experts {
        return Some(true);
    }
    architecture.map(|_| false)
}

// One quantization stands for the repo in quick checks: Q4_K_M, else the best 4-bit one,
// else the smallest file. Reading one header is much cheaper than planning them all
pub fn representative_quant(quants: &[QuantFiles]) -> Option<&QuantFiles> {
    quants
        .iter()
        .find(|q| q.quant.eq_ignore_ascii_case("Q4_K_M"))
        .or_else(|| {
            quants
                .iter()
                .filter(|q| q.quality == QualityTier::Balanced)
                .max_by_key(|q| (quality_rank(&q.quant), std::cmp::Reverse(q.size_bytes)))
        })
        .or_else(|| quants.iter().min_by_key(|q| q.size_bytes))
}

// How one quantization of a repo would run here
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickPlan {
    pub repo: String,
    pub quant: Option<String>,
    pub size_bytes: Option<u64>,
    pub plan: Option<Plan>,
    pub error: Option<HfError>,
    // Runs from memory with at least MIN_USEFUL_CONTEXT
    pub fits: bool,
    // No quantization could be read in a way llama.cpp loads
    pub incompatible: bool,
}

impl QuickPlan {
    // Runs from memory at a speed fit for conversation, or with no speed measured yet
    fn suits_chat(&self) -> bool {
        self.plan.as_ref().is_some_and(|plan| {
            fits(plan)
                && plan.usability.as_ref().is_none_or(|u| {
                    matches!(
                        u.level,
                        UsabilityLevel::Interactive | UsabilityLevel::Usable
                    )
                })
        })
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CuratedPick {
    pub model: CuratedModel,
    pub quick: QuickPlan,
}

// For each use, the largest curated model that suits this machine
pub fn pick_for_machine(checked: Vec<(CuratedModel, QuickPlan)>) -> Vec<CuratedPick> {
    let mut picks: Vec<CuratedPick> = Vec::new();
    let mut remaining: Vec<Option<(CuratedModel, QuickPlan)>> =
        checked.into_iter().map(Some).collect();
    for use_case in UseCase::ALL {
        let best = remaining
            .iter()
            .enumerate()
            .filter_map(|(i, entry)| entry.as_ref().map(|e| (i, e)))
            .filter(|(_, (model, quick))| model.use_case == use_case && quick.suits_chat())
            .max_by_key(|(_, (model, _))| model.parameters)
            .map(|(i, _)| i);
        if let Some((model, quick)) = best.and_then(|i| remaining[i].take()) {
            picks.push(CuratedPick { model, quick });
        }
    }
    picks
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use serde_json::Value;

    use super::*;
    use crate::hf::RepoFile;

    // Recorded from https://huggingface.co/api/models/<repo>; refresh it with the ignored test
    const API: &str = include_str!("fixtures/curated-api.json");

    fn check(models: &[CuratedModel], api: &[Value]) {
        assert!(
            UseCase::ALL
                .iter()
                .all(|u| models.iter().any(|m| m.use_case == *u))
        );
        let unique: HashSet<&str> = models.iter().map(|m| m.repo.as_str()).collect();
        assert_eq!(unique.len(), models.len(), "a repo is listed twice");
        for model in models {
            let repo = api
                .iter()
                .find(|r| r["id"] == model.repo.as_str())
                .unwrap_or_else(|| panic!("{} is not on Hugging Face", model.repo));
            assert_eq!(repo["gated"], false, "{} is gated", model.repo);
            assert_eq!(repo["gguf"]["total"], model.parameters, "{}", model.repo);
            let architecture = repo["gguf"]["architecture"].as_str();
            assert_eq!(
                is_moe(architecture, &model.repo),
                Some(model.moe),
                "{}",
                model.repo
            );
            let has_gguf = repo["siblings"].as_array().is_some_and(|files| {
                files.iter().any(|f| {
                    f["rfilename"]
                        .as_str()
                        .is_some_and(|n| n.ends_with(".gguf"))
                })
            });
            assert!(has_gguf, "{} has no GGUF files", model.repo);
        }
    }

    #[test]
    fn every_curated_repo_exists_on_hugging_face() {
        let api: Vec<Value> = serde_json::from_str(API).expect("fixture");
        let models = curated();
        assert_eq!(models.len(), 16);
        check(&models, &api);
    }

    #[tokio::test]
    #[ignore = "asks the Hugging Face API"]
    async fn every_curated_repo_still_exists() {
        let client = reqwest::Client::new();
        let mut api = Vec::new();
        for model in curated() {
            let url = format!(
                "https://huggingface.co/api/models/{}?expand[]=gguf&expand[]=gated&expand[]=siblings",
                model.repo
            );
            let response = client.get(url).send().await.expect("request");
            assert!(response.status().is_success(), "{}", model.repo);
            api.push(response.json::<Value>().await.expect("json"));
        }
        check(&curated(), &api);
    }

    #[test]
    fn detects_mixture_of_experts() {
        assert_eq!(
            is_moe(Some("qwen3moe"), "Qwen/Qwen3-30B-A3B-GGUF"),
            Some(true)
        );
        assert_eq!(
            is_moe(Some("gpt-oss"), "ggml-org/gpt-oss-20b-GGUF"),
            Some(true)
        );
        assert_eq!(is_moe(None, "someone/Model-35B-A3B-GGUF"), Some(true));
        assert_eq!(is_moe(Some("qwen3"), "Qwen/Qwen3-4B-GGUF"), Some(false));
        assert_eq!(is_moe(None, "someone/Llama-3B-GGUF"), None);
    }

    fn quant(name: &str, quality: QualityTier, size_bytes: u64) -> QuantFiles {
        QuantFiles {
            quant: name.into(),
            quality,
            files: vec![RepoFile {
                path: format!("m-{name}.gguf"),
                size_bytes,
                sha256: None,
            }],
            size_bytes,
        }
    }

    #[test]
    fn prefers_q4_k_m_then_another_4_bit_type() {
        let name = |quants: &[QuantFiles]| representative_quant(quants).map(|q| q.quant.clone());
        let all = [
            quant("Q3_K_M", QualityTier::Low, 3),
            quant("Q4_0", QualityTier::Balanced, 4),
            quant("Q4_K_M", QualityTier::Balanced, 5),
            quant("Q8_0", QualityTier::NearOriginal, 9),
        ];
        assert_eq!(name(&all).as_deref(), Some("Q4_K_M"));
        assert_eq!(
            name(&[all[0].clone(), all[1].clone(), all[3].clone()]).as_deref(),
            Some("Q4_0")
        );
        assert_eq!(
            name(&[
                quant("MXFP4", QualityTier::Balanced, 12),
                quant("F16", QualityTier::Original, 40)
            ])
            .as_deref(),
            Some("MXFP4")
        );
        assert_eq!(
            name(&[
                quant("F16", QualityTier::Original, 40),
                quant("Q8_0", QualityTier::NearOriginal, 20)
            ])
            .as_deref(),
            Some("Q8_0")
        );
        assert_eq!(name(&[]), None);
    }
}
