use serde::Serialize;

use super::client::RepoFile;
use crate::model::split_part;

// Quantization names as llama.cpp writes them, longest first so "Q4_K_M" wins over "Q4_K"
const QUANTS: [&str; 44] = [
    "Q4_0_4_4", "Q4_0_4_8", "Q4_0_8_8", "IQ2_XXS", "IQ3_XXS", "Q2_K_XL", "Q3_K_XL", "Q4_K_XL",
    "Q5_K_XL", "Q6_K_XL", "Q8_K_XL", "IQ1_S", "IQ1_M", "IQ2_XS", "IQ2_S", "IQ2_M", "IQ3_XS",
    "IQ3_S", "IQ3_M", "IQ4_XS", "IQ4_NL", "Q2_K_L", "Q2_K_S", "Q3_K_L", "Q3_K_M", "Q3_K_S",
    "Q4_K_L", "Q4_K_M", "Q4_K_S", "Q5_K_L", "Q5_K_M", "Q5_K_S", "Q6_K_L", "MXFP4", "TQ1_0",
    "TQ2_0", "Q2_K", "Q4_0", "Q4_1", "Q5_0", "Q5_1", "Q6_K", "Q8_0", "BF16",
];
const FLOATS: [&str; 2] = ["F16", "F32"];

// A qualitative grouping that follows llama.cpp's own descriptions of its quantization
// types; it deliberately carries no quality numbers
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum QualityTier {
    // F32, F16, BF16: the original weights
    Original,
    // Q8_0, Q6_K: very close to the original
    NearOriginal,
    // Q5_*: high quality
    High,
    // Q4_K_M and other 4-bit types: the usual balance of size and quality
    Balanced,
    // 3-bit types: noticeably lower quality
    Low,
    // 1- and 2-bit types: only when nothing larger fits
    VeryLow,
    Unknown,
}

pub fn quality_tier(quant: &str) -> QualityTier {
    let q = quant.to_uppercase();
    let q = q.strip_prefix("UD-").unwrap_or(&q);
    if FLOATS.contains(&q) || q == "BF16" {
        QualityTier::Original
    } else if q.starts_with("Q8") || q.starts_with("Q6") {
        QualityTier::NearOriginal
    } else if q.starts_with("Q5") {
        QualityTier::High
    } else if q.starts_with("Q4") || q.starts_with("IQ4") || q == "MXFP4" {
        QualityTier::Balanced
    } else if q.starts_with("Q3") || q.starts_with("IQ3") {
        QualityTier::Low
    } else if q.starts_with("Q2")
        || q.starts_with("IQ2")
        || q.starts_with("IQ1")
        || q.starts_with("TQ")
    {
        QualityTier::VeryLow
    } else {
        QualityTier::Unknown
    }
}

// Quality order of llama.cpp's quantization types, best first, following the relative
// perplexity order llama.cpp documents for them. It is an order, not a measure: the gap
// between neighbours depends on the model. Unsloth's dynamic "UD-" variants and the "_L" /
// "_XL" variants (some tensors kept at higher precision) rank with the type they extend
const QUALITY_ORDER: [&[&str]; 23] = [
    &["F32"],
    &["F16", "BF16"],
    &["Q8_0", "Q8_K_XL"],
    &["Q6_K", "Q6_K_L", "Q6_K_XL"],
    &["Q5_K_M", "Q5_K_L", "Q5_K_XL"],
    &["Q5_K_S"],
    &["Q5_1"],
    &["Q5_0"],
    &["Q4_K_M", "Q4_K_L", "Q4_K_XL"],
    &["Q4_K_S"],
    &["IQ4_NL"],
    &["IQ4_XS"],
    &["Q4_1"],
    &["Q4_0", "Q4_0_4_4", "Q4_0_4_8", "Q4_0_8_8", "MXFP4"],
    &["Q3_K_L", "Q3_K_XL"],
    &["Q3_K_M", "IQ3_M"],
    &["IQ3_S", "Q3_K_S"],
    &["IQ3_XS", "IQ3_XXS"],
    &["Q2_K_L", "Q2_K_XL"],
    &["Q2_K", "IQ2_M"],
    &["Q2_K_S", "IQ2_S", "IQ2_XS"],
    &["IQ2_XXS"],
    &["IQ1_M", "IQ1_S", "TQ2_0", "TQ1_0"],
];

// Higher is better; 0 for names that are not a known type
pub fn quality_rank(quant: &str) -> u8 {
    let upper = quant.to_uppercase();
    let name = upper.strip_prefix("UD-").unwrap_or(&upper);
    QUALITY_ORDER
        .iter()
        .position(|group| group.contains(&name))
        .map_or(0, |index| (QUALITY_ORDER.len() - index) as u8)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuantFiles {
    // Unique within the repo: the quantization name, or the file name when that is unclear
    pub quant: String,
    pub quality: QualityTier,
    // In part order for split models
    pub files: Vec<RepoFile>,
    pub size_bytes: u64,
}

// The name used in downloads and on the command line
pub fn quant_name(file_name: &str) -> Option<String> {
    let stem = file_name
        .rsplit('/')
        .next()
        .unwrap_or(file_name)
        .trim_end_matches(".gguf");
    // Some repos write "fp16" for llama.cpp's F16
    let upper = stem
        .to_uppercase()
        .replace("FP16", "F16")
        .replace("FP32", "F32");
    let boundary = |c: Option<char>| c.is_none_or(|c| matches!(c, '-' | '.' | '_'));
    for quant in QUANTS.iter().chain(FLOATS.iter()) {
        for (at, _) in upper.match_indices(quant) {
            let before = upper[..at].chars().next_back();
            let after = upper[at + quant.len()..].chars().next();
            if boundary(before) && boundary(after) {
                // Keep Unsloth's dynamic quants apart from the plain ones
                let dynamic = upper[..at].ends_with("UD-");
                return Some(if dynamic {
                    format!("UD-{quant}")
                } else {
                    (*quant).to_owned()
                });
            }
        }
    }
    None
}

// Files that ship next to a model but cannot run alone: vision projectors and the small
// draft models used for speculative decoding (EAGLE heads)
const NOT_MODELS: [&str; 3] = ["mmproj", "eagle", "draft"];

// One entry per model: split parts count as one; incomplete splits and NOT_MODELS are left
// out. Sorted from smallest to largest
pub fn group_quants(files: &[RepoFile]) -> Vec<QuantFiles> {
    let ggufs = files.iter().filter(|f| {
        let lower = f.path.to_lowercase();
        let name = lower.rsplit('/').next().unwrap_or(&lower);
        lower.ends_with(".gguf") && !NOT_MODELS.iter().any(|marker| name.contains(marker))
    });

    let mut groups: Vec<(String, Vec<RepoFile>, u32)> = Vec::new();
    for file in ggufs {
        let name = file.path.rsplit('/').next().unwrap_or(&file.path);
        let (key, count) = match split_part(name) {
            Some(part) => {
                let dir = file.path.rsplit_once('/').map_or("", |(d, _)| d);
                (format!("{dir}/{}", part.prefix), part.count)
            }
            None => (file.path.clone(), 1),
        };
        match groups.iter_mut().find(|(k, _, _)| *k == key) {
            Some((_, parts, _)) => parts.push(file.clone()),
            None => groups.push((key, vec![file.clone()], count)),
        }
    }

    let mut quants: Vec<QuantFiles> = groups
        .into_iter()
        .filter(|(_, parts, count)| parts.len() == *count as usize)
        .map(|(key, mut parts, _)| {
            parts.sort_by(|a, b| a.path.cmp(&b.path));
            let label = quant_name(&key).unwrap_or_else(|| {
                key.rsplit('/')
                    .next()
                    .unwrap_or(&key)
                    .trim_end_matches(".gguf")
                    .to_owned()
            });
            QuantFiles {
                quality: quality_tier(&label),
                size_bytes: parts.iter().map(|p| p.size_bytes).sum(),
                quant: label,
                files: parts,
            }
        })
        .collect();
    quants.sort_by_key(|q| q.size_bytes);

    // Two files with the same quantization name get their file name instead
    let labels: Vec<String> = quants.iter().map(|q| q.quant.clone()).collect();
    for quant in &mut quants {
        if labels.iter().filter(|l| **l == quant.quant).count() > 1
            && let Some(first) = quant.files.first()
        {
            let name = first.path.rsplit('/').next().unwrap_or(&first.path);
            quant.quant = split_part(name)
                .map_or_else(|| name.trim_end_matches(".gguf").to_owned(), |p| p.prefix);
        }
    }
    quants
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hf::client::{HF_URL, parse_repo};

    #[test]
    fn finds_quantization_names() {
        assert_eq!(
            quant_name("Qwen3-4B-Q4_K_M.gguf").as_deref(),
            Some("Q4_K_M")
        );
        assert_eq!(
            quant_name("qwen2.5-0.5b-instruct-q4_k_m.gguf").as_deref(),
            Some("Q4_K_M")
        );
        assert_eq!(
            quant_name("Model-UD-Q4_K_XL.gguf").as_deref(),
            Some("UD-Q4_K_XL")
        );
        assert_eq!(quant_name("model.IQ4_XS.gguf").as_deref(), Some("IQ4_XS"));
        assert_eq!(quant_name("model-bf16.gguf").as_deref(), Some("BF16"));
        assert_eq!(quant_name("model-f16.gguf").as_deref(), Some("F16"));
        assert_eq!(
            quant_name("qwen2.5-0.5b-instruct-fp16.gguf").as_deref(),
            Some("F16")
        );
        assert_eq!(quant_name("model.gguf"), None);
        assert_eq!(quality_tier("Q8_0"), QualityTier::NearOriginal);
        assert_eq!(quality_tier("UD-Q4_K_XL"), QualityTier::Balanced);
        assert_eq!(quality_tier("IQ2_XXS"), QualityTier::VeryLow);
        assert_eq!(quality_tier("F16"), QualityTier::Original);
    }

    #[test]
    fn ranks_by_type_not_by_size() {
        let order = [
            "F16", "Q8_0", "Q6_K", "Q5_K_M", "Q5_0", "Q4_K_M", "Q4_0", "Q3_K_M", "Q2_K",
        ];
        let ranks: Vec<u8> = order.iter().map(|q| quality_rank(q)).collect();
        assert!(ranks.windows(2).all(|w| w[0] > w[1]), "{ranks:?}");
        // Q3_K_M files can be larger than Q4_0 ones, yet rank below them
        assert!(quality_rank("Q4_0") > quality_rank("Q3_K_M"));
        assert_eq!(quality_rank("UD-Q4_K_XL"), quality_rank("Q4_K_M"));
        assert_eq!(quality_rank("q4_k_m"), quality_rank("Q4_K_M"));
        assert_eq!(quality_rank("some-model"), 0);
        assert!(quality_rank("IQ1_S") > 0);
    }

    #[test]
    fn groups_a_real_repo() {
        let repo = parse_repo(include_str!("fixtures/repo-qwen3-4b.json"), HF_URL).expect("repo");
        let quants = group_quants(&repo.files);
        let names: Vec<&str> = quants.iter().map(|q| q.quant.as_str()).collect();
        assert_eq!(names, ["Q4_K_M", "Q5_0", "Q5_K_M", "Q6_K", "Q8_0"]);
    }

    #[test]
    fn treats_split_files_as_one_model() {
        let repo = parse_repo(include_str!("fixtures/repo-split.json"), HF_URL).expect("repo");
        let quants = group_quants(&repo.files);
        let bf16 = quants.iter().find(|q| q.quant == "BF16").expect("BF16");
        assert_eq!(bf16.files.len(), 10);
        assert!(bf16.files[0].path.ends_with("-00001-of-00010.gguf"));
        assert_eq!(
            bf16.size_bytes,
            bf16.files.iter().map(|f| f.size_bytes).sum::<u64>()
        );
        // Every quant name appears once
        let mut names: Vec<&str> = quants.iter().map(|q| q.quant.as_str()).collect();
        let total = names.len();
        names.dedup();
        assert_eq!(names.len(), total);
        assert!(
            quants
                .iter()
                .all(|q| !q.files.iter().any(|f| f.path.contains("mmproj")))
        );
    }

    #[test]
    fn leaves_out_incomplete_splits_and_projectors() {
        let file = |path: &str| RepoFile {
            path: path.into(),
            size_bytes: 10,
            sha256: None,
        };
        let quants = group_quants(&[
            file("m-Q8_0-00001-of-00002.gguf"),
            file("m-Q4_K_M.gguf"),
            file("mmproj-m-f16.gguf"),
            file("eagle3-m-Q8_0.gguf"),
            file("m-draft-Q8_0.gguf"),
            file("README.md"),
        ]);
        let names: Vec<&str> = quants.iter().map(|q| q.quant.as_str()).collect();
        assert_eq!(names, ["Q4_K_M"]);
    }
}
