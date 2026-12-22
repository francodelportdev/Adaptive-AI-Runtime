use std::fmt;
use std::time::Duration;

use reqwest::header::{AUTHORIZATION, HeaderMap, RANGE, RETRY_AFTER};
use reqwest::{RequestBuilder, Response, StatusCode};
use serde::{Deserialize, Deserializer, Serialize};

use super::curated::is_moe;
use super::error::HfError;

pub const HF_URL: &str = "https://huggingface.co";
// Filters that only the app applies need more results to choose from
const SEARCH_LIMIT: u32 = 50;
const MAX_ERROR_CHARS: usize = 300;
const USER_AGENT: &str = concat!("adaptive-ai-runtime/", env!("CARGO_PKG_VERSION"));

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Gate {
    #[default]
    Open,
    // Access is granted right after accepting the license
    Auto,
    // The authors review each request
    Manual,
}

impl<'de> Deserialize<'de> for Gate {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(match serde_json::Value::deserialize(deserializer)? {
            serde_json::Value::String(s) if s == "manual" => Self::Manual,
            serde_json::Value::String(_) | serde_json::Value::Bool(true) => Self::Auto,
            _ => Self::Open,
        })
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
struct CardData {
    #[serde(default, deserialize_with = "license")]
    license: Option<String>,
}

// Usually a string, sometimes a list
fn license<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    Ok(match serde_json::Value::deserialize(deserializer)? {
        serde_json::Value::String(s) => Some(s),
        serde_json::Value::Array(items) => items
            .iter()
            .filter_map(serde_json::Value::as_str)
            .next()
            .map(str::to_owned),
        _ => None,
    })
}

fn license_of(card: Option<&CardData>, tags: &[String]) -> Option<String> {
    card.and_then(|c| c.license.clone()).or_else(|| {
        tags.iter()
            .find_map(|t| t.strip_prefix("license:"))
            .map(str::to_owned)
    })
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawSummary {
    id: String,
    #[serde(default)]
    downloads: u64,
    #[serde(default)]
    likes: u64,
    #[serde(default)]
    gated: Gate,
    #[serde(default)]
    last_modified: Option<String>,
    #[serde(default)]
    tags: Vec<String>,
    card_data: Option<CardData>,
    #[serde(default)]
    gguf: Option<RawGguf>,
}

// What Hugging Face read from the repo's GGUF files
#[derive(Debug, Default, Deserialize)]
struct RawGguf {
    total: Option<u64>,
    architecture: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoSummary {
    pub id: String,
    pub downloads: u64,
    pub likes: u64,
    pub license: Option<String>,
    pub gated: Gate,
    pub last_modified: Option<String>,
    pub parameter_count: Option<u64>,
    pub architecture: Option<String>,
    // None when neither the architecture nor the name tells
    pub moe: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SearchSort {
    #[default]
    Downloads,
    Likes,
    LastModified,
}

impl SearchSort {
    fn api_name(self) -> &'static str {
        match self {
            Self::Downloads => "downloads",
            Self::Likes => "likes",
            Self::LastModified => "lastModified",
        }
    }
}

// Filters Hugging Face applies itself
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SearchFilters {
    pub sort: SearchSort,
    // A license id such as "apache-2.0"
    pub license: Option<String>,
    pub min_parameters: Option<u64>,
    pub max_parameters: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct RawSibling {
    rfilename: String,
    size: Option<u64>,
    lfs: Option<RawLfs>,
}

#[derive(Debug, Deserialize)]
struct RawLfs {
    sha256: String,
    size: u64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawRepo {
    id: String,
    sha: String,
    #[serde(default)]
    downloads: u64,
    #[serde(default)]
    likes: u64,
    #[serde(default)]
    gated: Gate,
    #[serde(default)]
    tags: Vec<String>,
    card_data: Option<CardData>,
    #[serde(default)]
    siblings: Vec<RawSibling>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoFile {
    // Path inside the repo, e.g. "Q4_K_M/model-00001-of-00002.gguf"
    pub path: String,
    pub size_bytes: u64,
    // From Git LFS; None for small files kept in Git
    pub sha256: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoInfo {
    pub id: String,
    // Commit the files belong to; downloads are pinned to it
    pub revision: String,
    pub downloads: u64,
    pub likes: u64,
    pub license: Option<String>,
    pub gated: Gate,
    pub url: String,
    pub files: Vec<RepoFile>,
}

// Hugging Face's own count, e.g. "min:1000000000,max:5000000000"
fn parameter_range(min: Option<u64>, max: Option<u64>) -> Option<String> {
    let parts: Vec<String> = [("min", min), ("max", max)]
        .into_iter()
        .filter_map(|(name, value)| Some(format!("{name}:{}", value?)))
        .collect();
    (!parts.is_empty()).then(|| parts.join(","))
}

pub fn parse_search(json: &str) -> Result<Vec<RepoSummary>, HfError> {
    let raw: Vec<RawSummary> =
        serde_json::from_str(json).map_err(|e| HfError::InvalidResponse(e.to_string()))?;
    Ok(raw
        .into_iter()
        .map(|r| RepoSummary {
            license: license_of(r.card_data.as_ref(), &r.tags),
            moe: is_moe(
                r.gguf.as_ref().and_then(|g| g.architecture.as_deref()),
                &r.id,
            ),
            id: r.id,
            downloads: r.downloads,
            likes: r.likes,
            gated: r.gated,
            last_modified: r.last_modified,
            parameter_count: r.gguf.as_ref().and_then(|g| g.total),
            architecture: r.gguf.and_then(|g| g.architecture),
        })
        .collect())
}

pub fn parse_repo(json: &str, base: &str) -> Result<RepoInfo, HfError> {
    let raw: RawRepo =
        serde_json::from_str(json).map_err(|e| HfError::InvalidResponse(e.to_string()))?;
    Ok(RepoInfo {
        license: license_of(raw.card_data.as_ref(), &raw.tags),
        url: format!("{base}/{}", raw.id),
        files: raw
            .siblings
            .into_iter()
            .map(|s| RepoFile {
                size_bytes: s.lfs.as_ref().map(|l| l.size).or(s.size).unwrap_or(0),
                sha256: s.lfs.map(|l| l.sha256.to_lowercase()),
                path: s.rfilename,
            })
            .collect(),
        id: raw.id,
        revision: raw.sha,
        downloads: raw.downloads,
        likes: raw.likes,
        gated: raw.gated,
    })
}

#[derive(Clone)]
pub struct HfClient {
    http: reqwest::Client,
    base: String,
    token: Option<String>,
}

// Never prints the token
impl fmt::Debug for HfClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HfClient")
            .field("base", &self.base)
            .field("token", &self.token.as_ref().map(|_| "<set>"))
            .finish()
    }
}

impl HfClient {
    // `base` is HF_URL except in tests
    pub fn new(base: &str, token: Option<String>) -> Result<Self, HfError> {
        let http = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(60))
            .build()?;
        Ok(Self {
            http,
            base: base.trim_end_matches('/').to_owned(),
            token: token.filter(|t| !t.trim().is_empty()),
        })
    }

    pub fn base(&self) -> &str {
        &self.base
    }

    // The token goes only to Hugging Face itself. reqwest drops the Authorization header when a
    // redirect leaves the host, so it never reaches the CDN that serves the files either
    fn get(&self, url: &str) -> RequestBuilder {
        let request = self.http.get(url);
        let own = url
            .strip_prefix(&self.base)
            .is_some_and(|rest| rest.starts_with('/'));
        match &self.token {
            Some(token) if own => request.header(AUTHORIZATION, format!("Bearer {token}")),
            _ => request,
        }
    }

    pub async fn search(
        &self,
        query: &str,
        filters: &SearchFilters,
    ) -> Result<Vec<RepoSummary>, HfError> {
        let limit = SEARCH_LIMIT.to_string();
        let mut params: Vec<(&str, &str)> = vec![
            ("filter", "gguf"),
            ("pipeline_tag", "text-generation"),
            ("sort", filters.sort.api_name()),
            ("direction", "-1"),
            ("limit", &limit),
        ];
        if !query.trim().is_empty() {
            params.push(("search", query.trim()));
        }
        let license = filters.license.as_ref().map(|l| format!("license:{l}"));
        if let Some(license) = &license {
            params.push(("filter", license));
        }
        let range = parameter_range(filters.min_parameters, filters.max_parameters);
        if let Some(range) = &range {
            params.push(("num_parameters", range));
        }
        for field in [
            "gguf",
            "downloads",
            "likes",
            "gated",
            "cardData",
            "lastModified",
            "tags",
        ] {
            params.push(("expand[]", field));
        }
        let response = self
            .get(&format!(
                "{}/api/models?{}",
                self.base,
                query_string(&params)
            ))
            .send()
            .await?;
        let response = self.check(response, None).await?;
        parse_search(&response.text().await?)
    }

    pub async fn repo(&self, repo: &str) -> Result<RepoInfo, HfError> {
        let mut params: Vec<(&str, &str)> = vec![("blobs", "true")];
        for field in [
            "siblings",
            "sha",
            "gated",
            "cardData",
            "downloads",
            "likes",
            "tags",
        ] {
            params.push(("expand[]", field));
        }
        let response = self
            .get(&format!(
                "{}/api/models/{}?{}",
                self.base,
                repo_path(repo)?,
                query_string(&params)
            ))
            .send()
            .await?;
        let response = self.check(response, Some(repo)).await?;
        parse_repo(&response.text().await?, &self.base)
    }

    pub fn file_url(&self, repo: &str, revision: &str, path: &str) -> Result<String, HfError> {
        let path: Vec<String> = path.split('/').map(encode_segment).collect();
        Ok(format!(
            "{}/{}/resolve/{}/{}",
            self.base,
            repo_path(repo)?,
            encode_segment(revision),
            path.join("/")
        ))
    }

    // Bytes from `start` to the end, or to `end` inclusive
    pub async fn get_range(
        &self,
        repo: &str,
        url: &str,
        start: u64,
        end: Option<u64>,
    ) -> Result<Response, HfError> {
        let range = match end {
            Some(end) => format!("bytes={start}-{end}"),
            None => format!("bytes={start}-"),
        };
        let response = self.get(url).header(RANGE, range).send().await?;
        self.check(response, Some(repo)).await
    }

    async fn check(&self, response: Response, repo: Option<&str>) -> Result<Response, HfError> {
        let status = response.status();
        if status.is_success() {
            return Ok(response);
        }
        let headers = response.headers().clone();
        let body = response.text().await.unwrap_or_default();
        Err(error_for(
            status,
            &headers,
            &body,
            repo,
            &self.base,
            self.token.is_some(),
        ))
    }
}

pub fn error_for(
    status: StatusCode,
    headers: &HeaderMap,
    body: &str,
    repo: Option<&str>,
    base: &str,
    has_token: bool,
) -> HfError {
    let header = |name: &str| headers.get(name).and_then(|v| v.to_str().ok());
    let code = header("x-error-code").unwrap_or_default();
    let repo_name = repo.unwrap_or_default().to_owned();
    if status == StatusCode::TOO_MANY_REQUESTS {
        return HfError::RateLimited {
            retry_after_secs: retry_after(headers),
        };
    }
    if code == "GatedRepo" {
        return HfError::Gated {
            url: format!("{base}/{repo_name}"),
            repo: repo_name,
        };
    }
    // Hugging Face answers 401 for missing repos, so a missing repo looks like a bad token
    match status {
        StatusCode::NOT_FOUND => return HfError::NotFound(repo_name),
        StatusCode::UNAUTHORIZED if code == "RepoNotFound" || !has_token => {
            return HfError::NotFound(repo_name);
        }
        StatusCode::UNAUTHORIZED => return HfError::InvalidToken,
        _ => {}
    }
    let message = header("x-error-message")
        .map(str::to_owned)
        .unwrap_or_else(|| body.trim().chars().take(MAX_ERROR_CHARS).collect());
    HfError::Http {
        status: status.as_u16(),
        message,
    }
}

// `RateLimit: "api";r=0;t=120` gives the seconds until the window resets
fn retry_after(headers: &HeaderMap) -> Option<u64> {
    let from_rate_limit = headers
        .get("ratelimit")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| {
            v.split(';')
                .find_map(|part| part.trim().strip_prefix("t="))
                .and_then(|t| t.parse().ok())
        });
    from_rate_limit.or_else(|| {
        headers
            .get(RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse().ok())
    })
}

// Repo ids are "owner/name" with a limited character set; anything else is refused
fn repo_path(repo: &str) -> Result<String, HfError> {
    let valid = |part: &str| {
        !part.is_empty()
            && part != "."
            && part != ".."
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    match repo.split_once('/') {
        Some((owner, name)) if valid(owner) && valid(name) => Ok(format!("{owner}/{name}")),
        _ => Err(HfError::NotFound(repo.to_owned())),
    }
}

fn query_string(params: &[(&str, &str)]) -> String {
    params
        .iter()
        .map(|(key, value)| format!("{}={}", encode_segment(key), encode_segment(value)))
        .collect::<Vec<_>>()
        .join("&")
}

fn encode_segment(segment: &str) -> String {
    let mut encoded = String::with_capacity(segment.len());
    for byte in segment.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

#[cfg(test)]
mod tests {
    use reqwest::header::HeaderValue;

    use super::*;

    #[test]
    fn parses_search_results() {
        let results = parse_search(include_str!("fixtures/search.json")).expect("search");
        assert_eq!(results.len(), 3);
        assert_eq!(results[0].id, "Qwen/Qwen3-4B-GGUF");
        assert_eq!(results[0].downloads, 1_234_559);
        assert_eq!(results[0].license.as_deref(), Some("apache-2.0"));
        assert_eq!(results[0].gated, Gate::Open);
    }

    #[test]
    fn builds_the_parameter_range() {
        assert_eq!(parameter_range(None, None), None);
        assert_eq!(
            parameter_range(Some(1), Some(5)).as_deref(),
            Some("min:1,max:5")
        );
        assert_eq!(parameter_range(None, Some(5)).as_deref(), Some("max:5"));
    }

    #[test]
    fn parses_repo_files_with_checksums() {
        let repo = parse_repo(include_str!("fixtures/repo-qwen3-4b.json"), HF_URL).expect("repo");
        assert_eq!(repo.revision, "bc640142c66e1fdd12af0bd68f40445458f3869b");
        assert_eq!(repo.url, "https://huggingface.co/Qwen/Qwen3-4B-GGUF");
        let q4 = repo
            .files
            .iter()
            .find(|f| f.path == "Qwen3-4B-Q4_K_M.gguf")
            .expect("Q4_K_M");
        assert_eq!(q4.size_bytes, 2_497_280_256);
        assert_eq!(
            q4.sha256.as_deref(),
            Some("7485fe6f11af29433bc51cab58009521f205840f5b4ae3a32fa7f92e8534fdf5")
        );
        let license = repo
            .files
            .iter()
            .find(|f| f.path == "LICENSE")
            .expect("LICENSE");
        assert_eq!(license.sha256, None);

        let gated = parse_repo(include_str!("fixtures/repo-gated.json"), HF_URL).expect("repo");
        assert_eq!(gated.gated, Gate::Manual);
        assert_eq!(gated.license.as_deref(), Some("gemma"));
    }

    fn headers(pairs: &[(&'static str, &str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for (name, value) in pairs {
            map.insert(*name, HeaderValue::from_str(value).expect("value"));
        }
        map
    }

    #[test]
    fn maps_hugging_face_errors() {
        let error = |status: u16, pairs: &[(&'static str, &str)], has_token: bool| {
            error_for(
                StatusCode::from_u16(status).expect("status"),
                &headers(pairs),
                "Invalid username or password.",
                Some("org/model"),
                HF_URL,
                has_token,
            )
        };
        assert!(matches!(
            error(429, &[("ratelimit", "\"api\";r=0;t=232")], false),
            HfError::RateLimited {
                retry_after_secs: Some(232)
            }
        ));
        assert!(matches!(
            error(429, &[("retry-after", "30")], false),
            HfError::RateLimited {
                retry_after_secs: Some(30)
            }
        ));
        assert!(matches!(
            error(401, &[("x-error-code", "GatedRepo")], false),
            HfError::Gated { url, .. } if url == "https://huggingface.co/org/model"
        ));
        assert!(matches!(error(401, &[], false), HfError::NotFound(_)));
        assert!(matches!(error(401, &[], true), HfError::InvalidToken));
        assert!(matches!(
            error(401, &[("x-error-code", "RepoNotFound")], true),
            HfError::NotFound(_)
        ));
        assert!(matches!(
            error(500, &[], false),
            HfError::Http { status: 500, .. }
        ));
    }

    #[test]
    fn builds_safe_urls() {
        let client = HfClient::new(HF_URL, Some("secret".into())).expect("client");
        assert_eq!(
            client
                .file_url("Qwen/Qwen3-4B-GGUF", "main", "Q4 K/a b.gguf")
                .expect("url"),
            "https://huggingface.co/Qwen/Qwen3-4B-GGUF/resolve/main/Q4%20K/a%20b.gguf"
        );
        assert!(client.file_url("../etc", "main", "x").is_err());
        assert!(client.file_url("a/b/c", "main", "x").is_err());
        assert!(!format!("{client:?}").contains("secret"));
    }

    // Answers every request with a redirect to `target`, keeping what it was sent
    async fn redirector(target: String) -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let base = format!("http://{}", listener.local_addr().expect("address"));
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let log = std::sync::Arc::clone(&seen);
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let mut stream = BufReader::new(stream);
                let mut request = String::new();
                let mut line = String::new();
                while stream.read_line(&mut line).await.is_ok_and(|n| n > 2) {
                    request.push_str(&line);
                    line.clear();
                }
                log.lock().expect("lock").push(request);
                let head = format!(
                    "HTTP/1.1 302 Found\r\nlocation: {target}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
                );
                let _ = stream.write_all(head.as_bytes()).await;
            }
        });
        (base, seen)
    }

    #[tokio::test]
    async fn the_token_never_follows_a_redirect_to_another_host() {
        let files = std::collections::HashMap::from([("/file.gguf".to_owned(), b"GGUF".to_vec())]);
        let cdn = super::super::test_server::serve(
            files,
            std::sync::Arc::new(std::sync::Mutex::new(
                super::super::test_server::Behavior::Normal,
            )),
        )
        .await;
        // Another port, and another name for the same machine
        for target in [cdn.base.clone(), cdn.base.replace("127.0.0.1", "localhost")] {
            let (hub, seen) = redirector(format!("{target}/file.gguf")).await;
            let client = HfClient::new(&hub, Some("hf_secret".into())).expect("client");
            let response = client
                .get(&format!("{hub}/org/model/resolve/main/file.gguf"))
                .send()
                .await
                .expect("send");
            assert_eq!(response.bytes().await.expect("body").as_ref(), b"GGUF");
            let sent_to_hub = seen.lock().expect("lock").join("\n").to_lowercase();
            assert!(sent_to_hub.contains("authorization: bearer hf_secret"));
        }
        let requests = cdn
            .served
            .requests
            .lock()
            .expect("lock")
            .join("\n")
            .to_lowercase();
        assert_eq!(requests.matches("get /file.gguf").count(), 2);
        assert!(!requests.contains("authorization"), "{requests}");

        // Never attached to other hosts, even when asked directly
        let client =
            HfClient::new("https://huggingface.co", Some("hf_secret".into())).expect("client");
        for url in [
            "https://huggingface.co.evil.example/x",
            "https://evil.example/https://huggingface.co/x",
        ] {
            let request = client.get(url).build().expect("request");
            assert!(request.headers().get(AUTHORIZATION).is_none(), "{url}");
        }
        let own = client
            .get("https://huggingface.co/api/models")
            .build()
            .expect("request");
        assert!(own.headers().get(AUTHORIZATION).is_some());
    }
}
