mod error;
mod gguf;

#[cfg(any(test, feature = "test-support"))]
pub use gguf::test_support::GgufBuilder;
mod info;

use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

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

// A split model is loaded from its first part, which holds the metadata;
// every part holds some of the tensors, so all of them are read
pub fn load(path: &Path) -> Result<ParsedModel, ModelError> {
    let parts = split_paths(path).unwrap_or_else(|| vec![path.to_path_buf()]);
    let mut sources = Vec::with_capacity(parts.len());
    for part in &parts {
        let file = File::open(part)?;
        let size = file.metadata()?.len();
        sources.push((file, size));
    }
    parse_parts(sources, path.to_string_lossy().into_owned())
}

// Parses the headers of all parts of a model, in order, without reading any weights
pub fn parse_parts<R: Read>(
    parts: impl IntoIterator<Item = (R, u64)>,
    display_path: String,
) -> Result<ParsedModel, ModelError> {
    let mut first = None;
    let mut tensors = Vec::new();
    let mut total_size = 0u64;
    for (reader, size) in parts {
        let header = gguf::read_header(reader)?;
        total_size = total_size.saturating_add(size);
        tensors.extend(header.tensors.iter().cloned());
        first.get_or_insert(header);
    }
    let first = first.ok_or(ModelError::NotGguf)?;
    let info = ModelInfo::from_header(&first, display_path, total_size);
    Ok(ParsedModel { info, tensors })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SplitPart {
    // Everything before "-00001-of-00003.gguf"
    pub prefix: String,
    pub index: u32,
    pub count: u32,
}

// Recognizes llama.cpp's split naming: "name-00001-of-00003.gguf"
pub fn split_part(file_name: &str) -> Option<SplitPart> {
    let stem = file_name
        .strip_suffix(".gguf")
        .or_else(|| file_name.strip_suffix(".GGUF"))?;
    let (rest, count) = stem.rsplit_once("-of-")?;
    let (prefix, index) = rest.rsplit_once('-')?;
    let digits = |s: &str| s.len() == 5 && s.bytes().all(|b| b.is_ascii_digit());
    if !digits(index) || !digits(count) {
        return None;
    }
    let (index, count) = (index.parse().ok()?, count.parse().ok()?);
    (index >= 1 && index <= count).then(|| SplitPart {
        prefix: prefix.to_owned(),
        index,
        count,
    })
}

pub fn split_file_name(prefix: &str, index: u32, count: u32) -> String {
    format!("{prefix}-{index:05}-of-{count:05}.gguf")
}

// All parts of a split model, given its first part; None when it is not split
pub fn split_paths(first: &Path) -> Option<Vec<PathBuf>> {
    let part = split_part(&first.file_name()?.to_string_lossy())?;
    if part.index != 1 || part.count == 1 {
        return None;
    }
    let dir = first.parent()?;
    Some(
        (1..=part.count)
            .map(|i| dir.join(split_file_name(&part.prefix, i, part.count)))
            .collect(),
    )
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_split_file_names() {
        assert_eq!(
            split_part("Qwen3-235B-A22B-Q4_K_M-00002-of-00003.gguf"),
            Some(SplitPart {
                prefix: "Qwen3-235B-A22B-Q4_K_M".into(),
                index: 2,
                count: 3
            })
        );
        assert_eq!(split_part("model-Q4_K_M.gguf"), None);
        assert_eq!(split_part("model-00004-of-00003.gguf"), None);
        assert_eq!(split_part("model-1-of-3.gguf"), None);
        assert_eq!(split_file_name("m", 2, 10), "m-00002-of-00010.gguf");
        assert_eq!(
            split_paths(Path::new("/x/m-00001-of-00002.gguf")),
            Some(vec![
                PathBuf::from("/x/m-00001-of-00002.gguf"),
                PathBuf::from("/x/m-00002-of-00002.gguf")
            ])
        );
        assert_eq!(split_paths(Path::new("/x/m-00002-of-00002.gguf")), None);
    }

    #[test]
    fn loads_tensors_from_every_part() {
        let dir = std::env::temp_dir().join(format!("split-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        let first = GgufBuilder::new(3)
            .string("general.architecture", "llama")
            .u32("llama.block_count", 2)
            .tensor("blk.0.attn_q.weight", &[64, 64], 0)
            .build();
        let second = GgufBuilder::new(3)
            .tensor("blk.1.attn_q.weight", &[64, 64], 0)
            .build();
        std::fs::write(dir.join("m-00001-of-00002.gguf"), &first).expect("write");
        std::fs::write(dir.join("m-00002-of-00002.gguf"), &second).expect("write");

        let parsed = load(&dir.join("m-00001-of-00002.gguf")).expect("load");
        let names: Vec<&str> = parsed.tensors.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["blk.0.attn_q.weight", "blk.1.attn_q.weight"]);
        assert_eq!(
            parsed.info.file_size_bytes,
            (first.len() + second.len()) as u64
        );
        assert_eq!(parsed.info.block_count, Some(2));
        std::fs::remove_dir_all(dir).expect("clean");
    }
}
