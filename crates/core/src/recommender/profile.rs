use crate::model::{ParsedModel, kv_cache_bytes_per_token_per_layer};

use super::RecommendError;
use super::ggml::tensor_bytes;

// Everything the planner needs to know about a model's memory use
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelProfile {
    pub layer_bytes: Vec<u64>,
    pub non_layer_bytes: u64,
    // Output projection, included in non_layer_bytes; moves to VRAM on full offload
    pub output_bytes: u64,
    pub kv_bytes_per_token_per_layer: u64,
    pub max_context: Option<u64>,
    pub file_size_bytes: u64,
    // True when sizes come from the file size because a tensor type is unknown
    pub weights_from_file_size: bool,
}

impl ModelProfile {
    pub fn layer_count(&self) -> u64 {
        self.layer_bytes.len() as u64
    }

    #[cfg(test)]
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

        let mut layer_bytes = vec![0u64; layers_usize];
        let mut non_layer_bytes = 0u64;
        let mut output_bytes = None;
        let mut token_embd_bytes = None;
        let mut weights_from_file_size = false;

        for tensor in &model.tensors {
            let Some(bytes) = tensor
                .element_count()
                .and_then(|elements| tensor_bytes(tensor.ggml_type, elements))
            else {
                weights_from_file_size = true;
                break;
            };
            match layer_index(&tensor.name).and_then(|i| layer_bytes.get_mut(i)) {
                Some(slot) => *slot = slot.saturating_add(bytes),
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
        let mut output_bytes = output_bytes.or(token_embd_bytes).unwrap_or(0);

        if weights_from_file_size {
            output_bytes = 0;
            // Without per-tensor sizes, spread the file evenly over the layers
            let per_layer = info.file_size_bytes / layers;
            layer_bytes = vec![per_layer; layers_usize];
            non_layer_bytes = info.file_size_bytes - per_layer * layers;
        }

        Ok(Self {
            layer_bytes,
            non_layer_bytes,
            output_bytes,
            kv_bytes_per_token_per_layer,
            max_context: info.context_length,
            file_size_bytes: info.file_size_bytes,
            weights_from_file_size,
        })
    }
}

const OUTPUT_TENSOR: &str = "output.weight";
const TOKEN_EMBD_TENSOR: &str = "token_embd.weight";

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
            tensor_count: 0,
        }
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
            tensors: vec![tensor("blk.0.weird", &[32], 4)],
        };
        let profile = ModelProfile::from_parsed(&model).expect("profile");

        assert!(profile.weights_from_file_size);
        assert_eq!(profile.layer_bytes, vec![333, 333, 333]);
        assert_eq!(profile.total_weight_bytes(), 1000);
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
