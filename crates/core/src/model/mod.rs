mod error;
mod gguf;

#[cfg(any(test, feature = "test-support"))]
pub use gguf::test_support::GgufBuilder;
mod info;

use std::fs::File;
use std::path::Path;

use serde::Serialize;

pub use error::ModelError;
pub use gguf::TensorInfo;
pub use info::{ModelInfo, estimate_kv_cache_bytes, kv_cache_bytes_per_token_per_layer};

// Header-derived info plus tensor layouts, without any tensor data
#[derive(Debug)]
pub struct ParsedModel {
    pub info: ModelInfo,
    pub tensors: Vec<TensorInfo>,
}

pub fn load(path: &Path) -> Result<ParsedModel, ModelError> {
    let file = File::open(path)?;
    let file_size = file.metadata()?.len();
    let header = gguf::read_header(file)?;
    let info = ModelInfo::from_header(&header, path.to_string_lossy().into_owned(), file_size);
    Ok(ParsedModel {
        info,
        tensors: header.tensors,
    })
}

pub fn analyze(path: &Path) -> Result<ModelAnalysis, ModelError> {
    load(path).map(|parsed| ModelAnalysis::new(parsed.info))
}

const DEFAULT_ESTIMATE_CONTEXT: u64 = 4096;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelAnalysis {
    pub info: ModelInfo,
    pub kv_cache: Vec<KvCacheEstimate>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KvCacheEstimate {
    pub context_size: u64,
    pub bytes: Option<u64>,
}

impl ModelAnalysis {
    fn new(info: ModelInfo) -> Self {
        let mut sizes = vec![];
        if let Some(native) = info.context_length {
            sizes.push(native);
        }
        if !sizes.contains(&DEFAULT_ESTIMATE_CONTEXT) {
            sizes.push(DEFAULT_ESTIMATE_CONTEXT);
        }
        let kv_cache = sizes
            .into_iter()
            .map(|context_size| KvCacheEstimate {
                context_size,
                bytes: estimate_kv_cache_bytes(&info, context_size),
            })
            .collect();
        Self { info, kv_cache }
    }
}
