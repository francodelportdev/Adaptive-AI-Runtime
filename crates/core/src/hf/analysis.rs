use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tokio::runtime::Handle;

use super::client::{HfClient, RepoFile};
use super::error::HfError;
use super::range::{MAX_HEADER_BYTES, RangeReader};
use crate::model::parse_parts;
use crate::recommender::{ModelProfile, RecommendError};

const CACHE_FILE: &str = "hf-models.json";

// What a remote model's headers say, enough to plan it without downloading it
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteModel {
    pub name: Option<String>,
    pub architecture: Option<String>,
    pub parameter_count: Option<u64>,
    pub context_length: Option<u64>,
    pub profile: ModelProfile,
}

// Reads every part's header over Range requests; never the weights
pub fn analyze_remote(
    client: &HfClient,
    handle: &Handle,
    repo: &str,
    revision: &str,
    files: &[RepoFile],
) -> Result<RemoteModel, HfError> {
    let mut readers = Vec::with_capacity(files.len());
    for file in files {
        let url = client.file_url(repo, revision, &file.path)?;
        let reader = RangeReader::new(
            client.clone(),
            handle.clone(),
            repo,
            url,
            file.size_bytes,
            MAX_HEADER_BYTES,
        );
        readers.push((reader, file.size_bytes));
    }
    let display = files
        .first()
        .map_or_else(String::new, |f| format!("{repo}/{}", f.path));
    let parsed = parse_parts(readers, display).map_err(HfError::from_model)?;
    Ok(RemoteModel {
        profile: ModelProfile::from_parsed(&parsed).map_err(|error| match error {
            RecommendError::Model(model) => HfError::Model(model),
            other => HfError::Plan(other),
        })?,
        name: parsed.info.name,
        architecture: parsed.info.architecture,
        parameter_count: parsed.info.parameter_count,
        context_length: parsed.info.context_length,
    })
}

// Results by repo, commit and file. A commit never changes, so entries never go stale
pub struct AnalysisCache {
    path: PathBuf,
    entries: Mutex<Option<HashMap<String, RemoteModel>>>,
}

impl AnalysisCache {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            path: data_dir.join(CACHE_FILE),
            entries: Mutex::new(None),
        }
    }

    pub fn key(repo: &str, revision: &str, file: &RepoFile) -> String {
        format!("{repo}@{revision}/{}", file.path)
    }

    fn with<T>(&self, f: impl FnOnce(&mut HashMap<String, RemoteModel>) -> T) -> Option<T> {
        let mut entries = self.entries.lock().ok()?;
        let entries = entries.get_or_insert_with(|| {
            fs::read_to_string(&self.path)
                .ok()
                .and_then(|content| serde_json::from_str(&content).ok())
                .unwrap_or_default()
        });
        Some(f(entries))
    }

    pub fn get(&self, key: &str) -> Option<RemoteModel> {
        self.with(|entries| entries.get(key).cloned()).flatten()
    }

    // A failed write only means analyzing again next time
    pub fn insert(&self, key: String, model: RemoteModel) {
        let json = self.with(|entries| {
            entries.insert(key, model);
            serde_json::to_string(entries).ok()
        });
        if let Some(Some(json)) = json {
            let temporary = self
                .path
                .with_extension(format!("{}.tmp", std::process::id()));
            if fs::write(&temporary, json).is_ok() {
                let _ = fs::rename(temporary, &self.path);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::atomic::Ordering;
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::hf::test_server::{Behavior, serve};
    use crate::model::GgufBuilder;

    // A model whose header is followed by 64 MB of "weights" that must never be fetched
    fn model_file(layers: u32) -> Vec<u8> {
        let mut builder = GgufBuilder::new(3)
            .string("general.architecture", "llama")
            .string("general.name", "Remote Test")
            .u32("llama.block_count", layers)
            .u32("llama.context_length", 8192)
            .u32("llama.embedding_length", 256)
            .u32("llama.attention.head_count", 4)
            .u32("llama.attention.head_count_kv", 4);
        for layer in 0..layers {
            builder = builder.tensor(&format!("blk.{layer}.attn_q.weight"), &[256, 256], 0);
        }
        let mut bytes = builder.build();
        bytes.resize(bytes.len() + 64 * 1024 * 1024, 0);
        bytes
    }

    fn file(path: &str, size: usize) -> RepoFile {
        RepoFile {
            path: path.into(),
            size_bytes: size as u64,
            sha256: None,
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn reads_only_the_header_over_ranges() {
        let body = model_file(4);
        let size = body.len();
        let files = HashMap::from([("/org/model/resolve/abc/m-Q4_K_M.gguf".to_owned(), body)]);
        let server = serve(files, Arc::new(Mutex::new(Behavior::Normal))).await;
        let client = HfClient::new(&server.base, None).expect("client");
        let handle = Handle::current();

        let model = tokio::task::spawn_blocking(move || {
            analyze_remote(
                &client,
                &handle,
                "org/model",
                "abc",
                &[file("m-Q4_K_M.gguf", size)],
            )
        })
        .await
        .expect("task")
        .expect("analysis");

        assert_eq!(model.architecture.as_deref(), Some("llama"));
        assert_eq!(model.context_length, Some(8192));
        assert_eq!(model.profile.layer_bytes.len(), 4);
        assert_eq!(model.profile.file_size_bytes, size as u64);
        // One first chunk of 1 MB out of 64 MB
        let fetched = server.served.bytes.load(Ordering::SeqCst);
        assert!(fetched <= 1024 * 1024, "fetched {fetched} bytes");
        let requests = server.served.requests.lock().expect("lock");
        assert!(
            requests
                .iter()
                .all(|r| r.to_lowercase().contains("range: bytes="))
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn refuses_to_fetch_past_the_cap() {
        let body = model_file(1);
        let size = body.len() as u64;
        // A header claiming a huge string forces the reader to keep fetching
        let mut huge = b"GGUF".to_vec();
        huge.extend(3u32.to_le_bytes());
        huge.extend(0u64.to_le_bytes());
        huge.extend(1u64.to_le_bytes());
        huge.extend((60u64 * 1024 * 1024).to_le_bytes());
        huge.resize(body.len(), b'a');
        let files = HashMap::from([("/org/model/resolve/abc/m.gguf".to_owned(), huge)]);
        let server = serve(files, Arc::new(Mutex::new(Behavior::Normal))).await;
        let client = HfClient::new(&server.base, None).expect("client");
        let url = client.file_url("org/model", "abc", "m.gguf").expect("url");
        let handle = Handle::current();

        let result = tokio::task::spawn_blocking(move || {
            let reader = RangeReader::new(client, handle, "org/model", url, size, 4 * 1024 * 1024);
            crate::model::parse_parts([(reader, size)], "m".into())
        })
        .await
        .expect("task");
        let error = HfError::from_model(result.expect_err("capped"));
        assert!(matches!(error, HfError::HeaderTooLarge(_)), "{error}");
        assert!(server.served.bytes.load(Ordering::SeqCst) <= 4 * 1024 * 1024);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn reports_gated_repos() {
        let files = HashMap::from([("/org/model/resolve/abc/m.gguf".to_owned(), model_file(1))]);
        let server = serve(files, Arc::new(Mutex::new(Behavior::Gated))).await;
        let client = HfClient::new(&server.base, None).expect("client");
        let handle = Handle::current();
        let result = tokio::task::spawn_blocking(move || {
            analyze_remote(
                &client,
                &handle,
                "org/model",
                "abc",
                &[file("m.gguf", 1000)],
            )
        })
        .await
        .expect("task");
        assert!(matches!(result, Err(HfError::Gated { .. })), "{result:?}");
    }

    #[test]
    fn caches_results_on_disk() {
        let dir = std::env::temp_dir().join(format!("hf-cache-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("dir");
        let model = RemoteModel {
            name: None,
            architecture: Some("llama".into()),
            parameter_count: None,
            context_length: Some(4096),
            profile: ModelProfile {
                layer_bytes: vec![1, 2],
                expert_layer_bytes: vec![0, 0],
                expert_count: 0,
                expert_used_count: 0,
                non_layer_bytes: 3,
                output_bytes: 0,
                lookup_bytes: 0,
                kv_bytes_per_token_per_layer: 4,
                max_context: Some(4096),
                file_size_bytes: 10,
                bytes_per_token: 10,
                weights_from_file_size: false,
            },
        };
        let key = AnalysisCache::key("org/model", "abc", &file("m.gguf", 10));
        AnalysisCache::new(&dir).insert(key.clone(), model.clone());
        assert_eq!(AnalysisCache::new(&dir).get(&key), Some(model));
        fs::remove_dir_all(dir).expect("clean");
    }
}
