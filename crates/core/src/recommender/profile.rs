use crate::model::{ModelError, ParsedModel, kv_cache_bytes_per_token_per_layer};

use super::RecommendError;
use super::ggml::{removed_type_name, tensor_bytes};

// Everything the planner needs to know about a model's memory use
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelProfile {
    pub layer_bytes: Vec<u64>,
    // Routed experts of each layer, included in layer_bytes; the rest of the layer is shared
    pub expert_layer_bytes: Vec<u64>,
    pub expert_count: u64,
    // Experts each token is routed to
    pub expert_used_count: u64,
    pub non_layer_bytes: u64,
    // Output projection, included in non_layer_bytes; moves to VRAM on full offload
    pub output_bytes: u64,
    // Embedding table read one row at a time, included in non_layer_bytes; 0 when it doubles as
    // the output projection, which is read whole
    pub lookup_bytes: u64,
    pub kv_bytes_per_token_per_layer: u64,
    pub max_context: Option<u64>,
    pub file_size_bytes: u64,
    // Weights read to generate one token: all of them, except for the embedding table and for
    // the experts a token is not routed to
    pub bytes_per_token: u64,
    // True when sizes come from the file size because a tensor type is unknown
    pub weights_from_file_size: bool,
}

impl ModelProfile {
    pub fn layer_count(&self) -> u64 {
        self.layer_bytes.len() as u64
    }

    pub fn is_moe(&self) -> bool {
        self.expert_layer_bytes.iter().any(|&b| b > 0)
    }

    // Part of these expert weights that one token is expected to read
    pub fn active_experts(&self, expert_bytes: u64) -> u64 {
        if self.expert_count == 0 {
            return expert_bytes;
        }
        let active = u128::from(expert_bytes) * u128::from(self.expert_used_count)
            / u128::from(self.expert_count);
        u64::try_from(active).unwrap_or(u64::MAX)
    }

    pub fn total_weight_bytes(&self) -> u64 {
        self.layer_bytes
            .iter()
            .fold(self.non_layer_bytes, |acc, &b| acc.saturating_add(b))
    }

    pub fn from_parsed(model: &ParsedModel) -> Result<Self, RecommendError> {
        let info = &model.info;
        let layers = info
            .block_count
            .filter(|&n| n > 0)
            .ok_or(RecommendError::MissingMetadata("blockCount"))?;
        let layers_usize =
            usize::try_from(layers).map_err(|_| RecommendError::MissingMetadata("blockCount"))?;
        let kv_bytes_per_token_per_layer = kv_cache_bytes_per_token_per_layer(info)
            .ok_or(RecommendError::MissingMetadata("attention"))?;

        if let Some(name) = model
            .tensors
            .iter()
            .find_map(|t| removed_type_name(t.ggml_type))
        {
            return Err(ModelError::UnsupportedQuantization(name).into());
        }

        let mut layer_bytes = vec![0u64; layers_usize];
        let mut non_layer_bytes = 0u64;
        let mut output_bytes = None;
        let mut token_embd_bytes = None;
        let mut weights_from_file_size = false;
        let mut expert_layer_bytes = vec![0u64; layers_usize];

        for tensor in &model.tensors {
            let Some(bytes) = tensor
                .element_count()
                .and_then(|elements| tensor_bytes(tensor.ggml_type, elements))
            else {
                weights_from_file_size = true;
                break;
            };
            match layer_index(&tensor.name).and_then(|i| layer_bytes.get_mut(i)) {
                Some(slot) => {
                    *slot = slot.saturating_add(bytes);
                    if is_expert_tensor(&tensor.name)
                        && let Some(experts) =
                            layer_index(&tensor.name).and_then(|i| expert_layer_bytes.get_mut(i))
                    {
                        *experts = experts.saturating_add(bytes);
                    }
                }
                None => {
                    non_layer_bytes = non_layer_bytes.saturating_add(bytes);
                    match tensor.name.as_str() {
                        OUTPUT_TENSOR => output_bytes = Some(bytes),
                        TOKEN_EMBD_TENSOR => token_embd_bytes = Some(bytes),
                        _ => {}
                    }
                }
            }
        }

        // Tied embeddings: without an output tensor, token_embd doubles as the output
        let mut lookup_bytes = output_bytes.and(token_embd_bytes).unwrap_or(0);
        let mut output_bytes = output_bytes.or(token_embd_bytes).unwrap_or(0);

        if weights_from_file_size {
            output_bytes = 0;
            lookup_bytes = 0;
            // Without per-tensor sizes, spread the file evenly over the layers
            let per_layer = info.file_size_bytes / layers;
            layer_bytes = vec![per_layer; layers_usize];
            non_layer_bytes = info.file_size_bytes - per_layer * layers;
        }

        let (expert_count, expert_used_count) = match (info.expert_count, info.expert_used_count) {
            (Some(experts), Some(used))
                if used > 0 && used <= experts && !weights_from_file_size =>
            {
                (experts, used)
            }
            // Without the routing, every expert counts as read, as in a dense model
            _ => {
                expert_layer_bytes = vec![0; layers_usize];
                (0, 0)
            }
        };

        let mut profile = Self {
            layer_bytes,
            expert_layer_bytes,
            expert_count,
            expert_used_count,
            non_layer_bytes,
            output_bytes,
            lookup_bytes,
            kv_bytes_per_token_per_layer,
            max_context: info.context_length,
            file_size_bytes: info.file_size_bytes,
            bytes_per_token: 0,
            weights_from_file_size,
        };
        let experts = profile
            .expert_layer_bytes
            .iter()
            .fold(0u64, |acc, &b| acc.saturating_add(b));
        profile.bytes_per_token = profile
            .total_weight_bytes()
            .saturating_sub(profile.lookup_bytes)
            .saturating_sub(experts - profile.active_experts(experts));
        Ok(profile)
    }
}

const OUTPUT_TENSOR: &str = "output.weight";
const TOKEN_EMBD_TENSOR: &str = "token_embd.weight";

// Routed experts are stacked in tensors such as "blk.0.ffn_up_exps.weight"; shared experts
// ("_shexp") run for every token
fn is_expert_tensor(name: &str) -> bool {
    name.contains("_exps.")
}

// "blk.12.attn_q.weight" -> 12
fn layer_index(name: &str) -> Option<usize> {
    let rest = name.strip_prefix("blk.")?;
    let (index, _) = rest.split_once('.')?;
    index.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ModelInfo, TensorInfo};

    fn tensor(name: &str, shape: &[u64], ggml_type: u32) -> TensorInfo {
        TensorInfo {
            name: name.into(),
            shape: shape.to_vec(),
            ggml_type,
        }
    }

    fn info(blocks: Option<u64>, file_size: u64) -> ModelInfo {
        ModelInfo {
            file_path: "m.gguf".into(),
            file_size_bytes: file_size,
            gguf_version: 3,
            name: None,
            architecture: Some("llama".into()),
            parameter_count: None,
            quantization: None,
            context_length: Some(4096),
            block_count: blocks,
            embedding_length: Some(256),
            head_count: Some(4),
            head_count_kv: Some(2),
            key_length: None,
            value_length: None,
            vocab_size: None,
            expert_count: None,
            expert_used_count: None,
            tensor_count: 0,
        }
    }

    #[test]
    fn counts_only_the_used_experts_per_token() {
        let path = std::env::temp_dir().join(format!("moe-{}.gguf", std::process::id()));
        std::fs::write(&path, crate::model::GgufBuilder::moe().build()).expect("write");
        let model = crate::model::load(&path).expect("load");
        std::fs::remove_file(&path).expect("clean");
        let profile = ModelProfile::from_parsed(&model).expect("profile");

        const KIB: u64 = 1024;
        let embd = 128 * 256 * 4;
        let attention = 2 * 64 * KIB;
        let experts = 2 * 3 * 512 * KIB;
        assert_eq!(profile.total_weight_bytes(), embd + attention + experts);
        // 2 of 8 experts per token
        assert_eq!(profile.bytes_per_token, embd + attention + experts / 4);
    }

    #[test]
    fn reads_every_weight_of_a_dense_model() {
        let model = ParsedModel {
            info: info(Some(1), 0),
            tensors: vec![
                tensor("blk.0.attn_q.weight", &[256, 256], 0),
                tensor("blk.0.ffn_up_shexp.weight", &[256, 256], 0),
            ],
        };
        let profile = ModelProfile::from_parsed(&model).expect("profile");
        assert_eq!(profile.bytes_per_token, profile.total_weight_bytes());
    }

    #[test]
    fn refuses_quantizations_llama_cpp_removed() {
        let model = ParsedModel {
            info: info(Some(1), 0),
            tensors: vec![tensor("blk.0.attn_q.weight", &[256, 256], 31)],
        };
        let error = ModelProfile::from_parsed(&model).expect_err("removed type");
        assert!(matches!(
            error,
            RecommendError::Model(ModelError::UnsupportedQuantization("Q4_0_4_4"))
        ));
    }

    #[test]
    fn splits_layer_and_non_layer_weights() {
        let model = ParsedModel {
            info: info(Some(2), 0),
            tensors: vec![
                tensor("token_embd.weight", &[256, 100], 1),
                tensor("blk.0.attn_q.weight", &[256, 256], 0),
                tensor("blk.1.attn_q.weight", &[256, 256], 12),
                tensor("blk.1.attn_norm.weight", &[256], 0),
                tensor("output_norm.weight", &[256], 0),
            ],
        };
        let profile = ModelProfile::from_parsed(&model).expect("profile");

        assert_eq!(
            profile.layer_bytes,
            vec![256 * 256 * 4, 256 * 144 + 256 * 4]
        );
        assert_eq!(profile.non_layer_bytes, 256 * 100 * 2 + 256 * 4);
        // 2 kv heads * (64 + 64) * 2 bytes
        assert_eq!(profile.kv_bytes_per_token_per_layer, 512);
        assert!(!profile.weights_from_file_size);
        // No output tensor: tied to token_embd
        assert_eq!(profile.output_bytes, 256 * 100 * 2);
    }

    #[test]
    fn uses_output_tensor_when_present() {
        let model = ParsedModel {
            info: info(Some(1), 0),
            tensors: vec![
                tensor("token_embd.weight", &[256, 1000], 1),
                tensor("output.weight", &[256, 1000], 14),
                tensor("blk.0.attn_q.weight", &[256, 256], 0),
            ],
        };
        let profile = ModelProfile::from_parsed(&model).expect("profile");

        assert_eq!(profile.output_bytes, 1000 * 210);
        assert_eq!(profile.non_layer_bytes, 256 * 1000 * 2 + 1000 * 210);
    }

    #[test]
    fn falls_back_to_file_size_for_unknown_types() {
        let model = ParsedModel {
            info: info(Some(3), 1000),
            tensors: vec![tensor("blk.0.weird", &[32], 999)],
        };
        let profile = ModelProfile::from_parsed(&model).expect("profile");

        assert!(profile.weights_from_file_size);
        assert_eq!(profile.layer_bytes, vec![333, 333, 333]);
        assert_eq!(profile.total_weight_bytes(), 1000);
    }

    #[test]
    fn classifies_shared_and_expert_tensors() {
        let mut info = info(Some(2), 0);
        info.expert_count = Some(8);
        info.expert_used_count = Some(2);
        let mut model = ParsedModel {
            info,
            tensors: vec![
                tensor("token_embd.weight", &[256, 100], 0),
                tensor("output.weight", &[256, 100], 0),
                // The first layer is dense, as in DeepSeek models
                tensor("blk.0.ffn_up.weight", &[256, 256], 0),
                tensor("blk.1.attn_q.weight", &[256, 256], 0),
                tensor("blk.1.ffn_gate_inp.weight", &[256, 8], 0),
                tensor("blk.1.ffn_up_shexp.weight", &[256, 256], 0),
                tensor("blk.1.ffn_up_exps.weight", &[256, 256, 8], 0),
            ],
        };
        let profile = ModelProfile::from_parsed(&model).expect("profile");
        const MATRIX: u64 = 256 * 256 * 4;
        const ROUTER: u64 = 256 * 8 * 4;
        assert!(profile.is_moe());
        assert_eq!(profile.expert_layer_bytes, [0, 8 * MATRIX]);
        assert_eq!(profile.layer_bytes, [MATRIX, 10 * MATRIX + ROUTER]);
        // The embedding table is only looked up, since the output has its own tensor
        assert_eq!(profile.lookup_bytes, 256 * 100 * 4);
        assert_eq!(
            profile.bytes_per_token,
            256 * 100 * 4 + 3 * MATRIX + ROUTER + 2 * MATRIX
        );

        // Without the routing, experts cannot be told from weights read every time
        model.info.expert_used_count = None;
        let dense = ModelProfile::from_parsed(&model).expect("profile");
        assert!(!dense.is_moe());
    }

    #[test]
    fn requires_layer_count() {
        let model = ParsedModel {
            info: info(None, 0),
            tensors: vec![],
        };
        assert!(matches!(
            ModelProfile::from_parsed(&model),
            Err(RecommendError::MissingMetadata("blockCount"))
        ));
    }

    #[test]
    fn parses_layer_indices() {
        assert_eq!(layer_index("blk.0.ffn_up.weight"), Some(0));
        assert_eq!(layer_index("blk.35.attn_k.weight"), Some(35));
        assert_eq!(layer_index("output.weight"), None);
        assert_eq!(layer_index("blk.x.weight"), None);
    }
}
