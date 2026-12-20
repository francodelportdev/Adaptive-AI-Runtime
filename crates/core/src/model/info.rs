use std::collections::HashMap;

use serde::Serialize;

use super::gguf::{GgufHeader, MetadataValue, TensorInfo};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelInfo {
    pub file_path: String,
    pub file_size_bytes: u64,
    pub gguf_version: u32,
    pub name: Option<String>,
    pub architecture: Option<String>,
    pub parameter_count: Option<u64>,
    pub quantization: Option<Quantization>,
    pub context_length: Option<u64>,
    pub block_count: Option<u64>,
    pub embedding_length: Option<u64>,
    pub head_count: Option<u64>,
    pub head_count_kv: Option<u64>,
    pub key_length: Option<u64>,
    pub value_length: Option<u64>,
    pub vocab_size: Option<u64>,
    // Mixture-of-experts models: experts per layer, and how many each token uses
    pub expert_count: Option<u64>,
    pub expert_used_count: Option<u64>,
    pub tensor_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Quantization {
    pub name: String,
    pub source: QuantizationSource,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum QuantizationSource {
    FileType,
    TensorTypes,
}

impl ModelInfo {
    pub fn from_header(header: &GgufHeader, file_path: String, file_size_bytes: u64) -> Self {
        let architecture = header
            .get("general.architecture")
            .and_then(MetadataValue::as_str)
            .map(str::to_owned);
        let arch_u64 = |suffix: &str| {
            let arch = architecture.as_deref()?;
            header
                .get(&format!("{arch}.{suffix}"))
                .and_then(MetadataValue::as_u64)
        };

        Self {
            file_path,
            file_size_bytes,
            gguf_version: header.version,
            name: header
                .get("general.name")
                .and_then(MetadataValue::as_str)
                .map(str::to_owned),
            parameter_count: parameter_count(&header.tensors),
            quantization: quantization(header),
            context_length: arch_u64("context_length"),
            block_count: arch_u64("block_count"),
            embedding_length: arch_u64("embedding_length"),
            head_count: arch_u64("attention.head_count"),
            head_count_kv: arch_u64("attention.head_count_kv"),
            key_length: arch_u64("attention.key_length"),
            value_length: arch_u64("attention.value_length"),
            vocab_size: arch_u64("vocab_size").or_else(|| {
                header
                    .get("tokenizer.ggml.tokens")
                    .and_then(MetadataValue::array_len)
            }),
            expert_count: arch_u64("expert_count"),
            expert_used_count: arch_u64("expert_used_count"),
            tensor_count: header.tensors.len(),
            architecture,
        }
    }
}

fn parameter_count(tensors: &[TensorInfo]) -> Option<u64> {
    if tensors.is_empty() {
        return None;
    }
    tensors
        .iter()
        .try_fold(0u64, |acc, t| acc.checked_add(t.element_count()?))
}

fn quantization(header: &GgufHeader) -> Option<Quantization> {
    let from_file_type = header
        .get("general.file_type")
        .and_then(MetadataValue::as_u64)
        .and_then(file_type_name);
    if let Some(name) = from_file_type {
        return Some(Quantization {
            name: name.to_owned(),
            source: QuantizationSource::FileType,
        });
    }

    dominant_tensor_type(&header.tensors).map(|name| Quantization {
        name: name.to_owned(),
        source: QuantizationSource::TensorTypes,
    })
}

// Weighted by element count, so small F32 norm tensors do not win over the weights
fn dominant_tensor_type(tensors: &[TensorInfo]) -> Option<&'static str> {
    let mut totals: HashMap<u32, u64> = HashMap::new();
    for tensor in tensors {
        let count = tensor.element_count().unwrap_or(0);
        let total = totals.entry(tensor.ggml_type).or_default();
        *total = total.saturating_add(count);
    }
    totals
        .into_iter()
        .max_by_key(|&(ggml_type, count)| (count, std::cmp::Reverse(ggml_type)))
        .and_then(|(ggml_type, _)| ggml_type_name(ggml_type))
}

// llama.cpp `llama_ftype` values
fn file_type_name(file_type: u64) -> Option<&'static str> {
    Some(match file_type {
        0 => "F32",
        1 => "F16",
        2 => "Q4_0",
        3 => "Q4_1",
        7 => "Q8_0",
        8 => "Q5_0",
        9 => "Q5_1",
        10 => "Q2_K",
        11 => "Q3_K_S",
        12 => "Q3_K_M",
        13 => "Q3_K_L",
        14 => "Q4_K_S",
        15 => "Q4_K_M",
        16 => "Q5_K_S",
        17 => "Q5_K_M",
        18 => "Q6_K",
        19 => "IQ2_XXS",
        20 => "IQ2_XS",
        21 => "Q2_K_S",
        22 => "IQ3_XS",
        23 => "IQ3_XXS",
        24 => "IQ1_S",
        25 => "IQ4_NL",
        26 => "IQ3_S",
        27 => "IQ3_M",
        28 => "IQ2_S",
        29 => "IQ2_M",
        30 => "IQ4_XS",
        31 => "IQ1_M",
        32 => "BF16",
        36 => "TQ1_0",
        37 => "TQ2_0",
        38 => "MXFP4",
        _ => return None,
    })
}

// ggml `ggml_type` values
fn ggml_type_name(ggml_type: u32) -> Option<&'static str> {
    Some(match ggml_type {
        0 => "F32",
        1 => "F16",
        2 => "Q4_0",
        3 => "Q4_1",
        6 => "Q5_0",
        7 => "Q5_1",
        8 => "Q8_0",
        9 => "Q8_1",
        10 => "Q2_K",
        11 => "Q3_K",
        12 => "Q4_K",
        13 => "Q5_K",
        14 => "Q6_K",
        15 => "Q8_K",
        16 => "IQ2_XXS",
        17 => "IQ2_XS",
        18 => "IQ3_XXS",
        19 => "IQ1_S",
        20 => "IQ4_NL",
        21 => "IQ3_S",
        22 => "IQ2_S",
        23 => "IQ4_XS",
        24 => "I8",
        25 => "I16",
        26 => "I32",
        27 => "I64",
        28 => "F64",
        29 => "IQ1_M",
        30 => "BF16",
        34 => "TQ1_0",
        35 => "TQ2_0",
        39 => "MXFP4",
        _ => return None,
    })
}

const F16_BYTES: u64 = 2;

// F16 K and V cache for one token in one layer. Per llama.cpp, a missing KV head count
// means no grouped-query attention, and a missing key/value length means
// embedding_length / head_count.
pub fn kv_cache_bytes_per_token_per_layer(info: &ModelInfo) -> Option<u64> {
    let heads = info.head_count.filter(|&h| h > 0)?;
    let kv_heads = info.head_count_kv.unwrap_or(heads);
    let head_dim = || info.embedding_length.map(|e| e / heads);
    let key_len = info.key_length.or_else(head_dim)?;
    let value_len = info.value_length.or_else(head_dim)?;

    kv_heads
        .checked_mul(key_len.checked_add(value_len)?)?
        .checked_mul(F16_BYTES)
}

pub fn estimate_kv_cache_bytes(info: &ModelInfo, context_size: u64) -> Option<u64> {
    kv_cache_bytes_per_token_per_layer(info)?
        .checked_mul(info.block_count?)?
        .checked_mul(context_size)
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::super::gguf::read_header;
    use super::super::gguf::test_support::GgufBuilder;
    use super::*;

    fn info_from(bytes: Vec<u8>) -> ModelInfo {
        let header = read_header(Cursor::new(bytes)).expect("valid file");
        ModelInfo::from_header(&header, "model.gguf".into(), 123)
    }

    fn llama_like() -> GgufBuilder {
        GgufBuilder::new(3)
            .string("general.architecture", "llama")
            .string("general.name", "Tiny Llama")
            .u32("general.file_type", 15)
            .u32("llama.context_length", 8192)
            .u32("llama.block_count", 32)
            .u32("llama.embedding_length", 4096)
            .u32("llama.attention.head_count", 32)
            .u32("llama.attention.head_count_kv", 8)
            .string_array("tokenizer.ggml.tokens", &["t"; 128])
    }

    #[test]
    fn extracts_model_info() {
        let info = info_from(
            llama_like()
                .tensor("token_embd.weight", &[4096, 128], 12)
                .tensor("output_norm.weight", &[4096], 0)
                .build(),
        );

        assert_eq!(info.name.as_deref(), Some("Tiny Llama"));
        assert_eq!(info.architecture.as_deref(), Some("llama"));
        assert_eq!(info.context_length, Some(8192));
        assert_eq!(info.block_count, Some(32));
        assert_eq!(info.head_count_kv, Some(8));
        assert_eq!(info.vocab_size, Some(128));
        assert_eq!(info.parameter_count, Some(4096 * 128 + 4096));
        assert_eq!(
            info.quantization,
            Some(Quantization {
                name: "Q4_K_M".into(),
                source: QuantizationSource::FileType
            })
        );
        assert_eq!(info.file_size_bytes, 123);
    }

    #[test]
    fn leaves_missing_values_empty() {
        let info = info_from(GgufBuilder::new(3).build());

        assert_eq!(info.architecture, None);
        assert_eq!(info.context_length, None);
        assert_eq!(info.parameter_count, None);
        assert_eq!(info.quantization, None);
        assert_eq!(info.vocab_size, None);
        assert_eq!(estimate_kv_cache_bytes(&info, 4096), None);
    }

    #[test]
    fn falls_back_to_dominant_tensor_type() {
        let info = info_from(
            GgufBuilder::new(3)
                .u32("general.file_type", 999)
                .tensor("a.weight", &[1024, 1024], 14)
                .tensor("b.norm", &[1024], 0)
                .tensor("c.norm", &[1024], 0)
                .build(),
        );

        assert_eq!(
            info.quantization,
            Some(Quantization {
                name: "Q6_K".into(),
                source: QuantizationSource::TensorTypes
            })
        );
    }

    #[test]
    fn estimates_kv_cache_with_grouped_query_attention() {
        let info = info_from(llama_like().build());
        // 2 (K+V) * 8 kv heads * 128 head dim * 2 bytes * 32 layers * 4096 tokens
        assert_eq!(
            estimate_kv_cache_bytes(&info, 4096),
            Some(512 * 1024 * 1024)
        );
        assert_eq!(estimate_kv_cache_bytes(&info, 0), Some(0));
    }

    #[test]
    fn estimates_kv_cache_with_explicit_key_and_value_lengths() {
        let info = info_from(
            GgufBuilder::new(3)
                .string("general.architecture", "gemma")
                .u32("gemma.block_count", 10)
                .u32("gemma.embedding_length", 2048)
                .u32("gemma.attention.head_count", 8)
                .u32("gemma.attention.key_length", 256)
                .u32("gemma.attention.value_length", 128)
                .build(),
        );
        // No head_count_kv: all 8 heads are cached
        assert_eq!(
            estimate_kv_cache_bytes(&info, 100),
            Some(8 * (256 + 128) * 2 * 10 * 100)
        );
    }
}
