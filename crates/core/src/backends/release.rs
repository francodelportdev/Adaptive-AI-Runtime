use serde::Deserialize;
use serde::de::DeserializeOwned;

use super::error::BackendError;
use super::variant::classify;

const API: &str = "https://api.github.com/repos/ggml-org/llama.cpp/releases";
// Stable releases carry no binaries, only this file naming the build tag that has them
const POINTER_ASSET: &str = "nightly-tag.txt";

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Asset {
    pub name: String,
    pub size: u64,
    pub digest: Option<String>,
    #[serde(rename = "browser_download_url")]
    pub url: String,
}

impl Asset {
    pub fn sha256(&self) -> Option<&str> {
        self.digest
            .as_deref()?
            .strip_prefix("sha256:")
            .filter(|hex| hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Release {
    #[serde(rename = "tag_name")]
    pub tag: String,
    pub published_at: Option<String>,
    #[serde(default)]
    pub assets: Vec<Asset>,
}

impl Release {
    pub fn build(&self) -> Option<u64> {
        parse_build_tag(&self.tag)
    }

    fn has_binaries(&self) -> bool {
        self.build().is_some() && self.assets.iter().any(|a| classify(&a.name).is_some())
    }

    fn pointer(&self) -> Option<&Asset> {
        self.assets.iter().find(|a| a.name == POINTER_ASSET)
    }
}

// "b12977" -> 12977
fn parse_build_tag(tag: &str) -> Option<u64> {
    tag.strip_prefix('b')?.parse().ok()
}

// Prefers the build behind the latest stable release; otherwise the newest build with binaries
pub async fn fetch_latest(client: &reqwest::Client) -> Result<Release, BackendError> {
    let latest: Release = get_json(client, &format!("{API}/latest")).await?;
    if latest.has_binaries() {
        return Ok(latest);
    }
    if let Some(pointer) = latest.pointer() {
        let text = get(client, &pointer.url).await?.text().await?;
        let tag = text.trim();
        if parse_build_tag(tag).is_some() {
            let release: Release = get_json(client, &format!("{API}/tags/{tag}")).await?;
            if release.has_binaries() {
                return Ok(release);
            }
        }
    }
    let recent: Vec<Release> = get_json(client, &format!("{API}?per_page=30")).await?;
    newest_with_binaries(recent).ok_or_else(|| BackendError::NoMatchingAsset("any release".into()))
}

fn newest_with_binaries(releases: Vec<Release>) -> Option<Release> {
    releases
        .into_iter()
        .filter(Release::has_binaries)
        .max_by_key(Release::build)
}

async fn get_json<T: DeserializeOwned>(
    client: &reqwest::Client,
    url: &str,
) -> Result<T, BackendError> {
    Ok(get(client, url).await?.json().await?)
}

pub async fn get(client: &reqwest::Client, url: &str) -> Result<reqwest::Response, BackendError> {
    let response = client.get(url).send().await?;
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    let header = |name: &str| response.headers().get(name).and_then(|v| v.to_str().ok());
    if is_rate_limited(
        status.as_u16(),
        header("x-ratelimit-remaining"),
        header("retry-after"),
    ) {
        return Err(BackendError::RateLimited);
    }
    Err(BackendError::Network(format!("{status} from {url}")))
}

fn is_rate_limited(status: u16, remaining: Option<&str>, retry_after: Option<&str>) -> bool {
    status == 429 || (status == 403 && (remaining == Some("0") || retry_after.is_some()))
}

#[cfg(test)]
pub mod fixtures {
    use super::Release;

    // Real GitHub API responses from 2026-12-06, trimmed to the fields the app reads
    pub fn stable_release() -> Release {
        serde_json::from_str(include_str!("fixtures/release-v1.1.1.json")).expect("fixture")
    }

    pub fn binaries_release() -> Release {
        serde_json::from_str(include_str!("fixtures/release-b12977.json")).expect("fixture")
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures::{binaries_release, stable_release};
    use super::*;

    #[test]
    fn stable_release_only_points_to_a_build() {
        let stable = stable_release();
        assert!(!stable.has_binaries());
        assert!(stable.pointer().is_some());
        assert_eq!(stable.build(), None);
    }

    #[test]
    fn picks_the_newest_release_with_binaries() {
        let mut older = binaries_release();
        older.tag = "b9999".into();
        let mut empty = binaries_release();
        empty.tag = "b99999".into();
        empty.assets.clear();
        let newest = newest_with_binaries(vec![older, empty, stable_release(), binaries_release()]);
        assert_eq!(newest.and_then(|r| r.build()), Some(12977));
    }

    #[test]
    fn reads_only_valid_sha256_digests() {
        let mut asset = binaries_release().assets.remove(0);
        assert!(asset.sha256().is_some());
        for digest in [None, Some("sha512:abc"), Some("sha256:abc")] {
            asset.digest = digest.map(str::to_owned);
            assert_eq!(asset.sha256(), None);
        }
    }

    #[test]
    fn recognizes_rate_limits() {
        assert!(is_rate_limited(403, Some("0"), None));
        assert!(is_rate_limited(403, Some("12"), Some("60")));
        assert!(is_rate_limited(429, None, None));
        assert!(!is_rate_limited(403, Some("12"), None));
        assert!(!is_rate_limited(404, Some("0"), None));
    }
}
