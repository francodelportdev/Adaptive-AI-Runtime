use std::collections::HashMap;
use std::env;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use serde::Serialize;
use tokio::process::Command;

use super::error::RuntimeError;
use super::placement::Flags;
use super::spawn::{BUSY_DELAY, BUSY_RETRIES, is_busy};

// Generous because antivirus scans and slow disks delay the first run
const PROBE_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_ERROR_CHARS: usize = 300;

#[cfg(windows)]
pub const BINARY_NAME: &str = "llama-server.exe";
#[cfg(not(windows))]
pub const BINARY_NAME: &str = "llama-server";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum BackendSource {
    Settings,
    Managed,
    SystemPath,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackendInfo {
    pub path: String,
    pub source: BackendSource,
    pub build: Option<u64>,
    pub commit: Option<String>,
}

// Custom path, then managed backend, then system PATH. The first one set is used as-is:
// if it is broken the user should see why
pub async fn locate(
    configured: Option<&Path>,
    managed: Option<&Path>,
) -> Result<BackendInfo, RuntimeError> {
    let (path, source) =
        select(configured, managed, find_in_path).ok_or(RuntimeError::BackendNotFound)?;
    let (build, commit) = probe_version(&path).await?;
    Ok(BackendInfo {
        path: path.to_string_lossy().into_owned(),
        source,
        build,
        commit,
    })
}

fn select(
    configured: Option<&Path>,
    managed: Option<&Path>,
    system: impl FnOnce() -> Option<PathBuf>,
) -> Option<(PathBuf, BackendSource)> {
    configured
        .map(|path| (path.to_path_buf(), BackendSource::Settings))
        .or_else(|| managed.map(|path| (path.to_path_buf(), BackendSource::Managed)))
        .or_else(|| system().map(|path| (path, BackendSource::SystemPath)))
}

// The server used when no managed backend applies
pub fn unmanaged_path(configured: Option<PathBuf>) -> Option<PathBuf> {
    configured.or_else(find_in_path)
}

// What running a server told about it, asked once per version of the file, since every slider
// step needs a new plan
struct ProbeCache<T>(Mutex<HashMap<(PathBuf, Option<SystemTime>), T>>);

impl<T> Default for ProbeCache<T> {
    fn default() -> Self {
        Self(Mutex::default())
    }
}

impl<T: Clone> ProbeCache<T> {
    async fn get_or_probe(&self, path: &Path, probe: impl Future<Output = T>) -> T {
        let modified = std::fs::metadata(path).and_then(|m| m.modified()).ok();
        let key = (path.to_path_buf(), modified);
        let known = self.0.lock().ok().and_then(|c| c.get(&key).cloned());
        if let Some(known) = known {
            return known;
        }
        let found = probe.await;
        if let Ok(mut cache) = self.0.lock() {
            cache.insert(key, found.clone());
        }
        found
    }
}

#[derive(Default)]
pub struct DeviceCache(ProbeCache<bool>);

impl DeviceCache {
    // Builds that cannot list devices are assumed to have one
    pub async fn has_devices(&self, path: &Path) -> bool {
        let probe = async { list_devices(path).await.is_none_or(|d| !d.is_empty()) };
        self.0.get_or_probe(path, probe).await
    }
}

#[derive(Default)]
pub struct FlagCache(ProbeCache<Arc<Flags>>);

impl FlagCache {
    pub async fn get(&self, path: &Path) -> Arc<Flags> {
        let probe = async { Arc::new(probe_flags(path).await) };
        self.0.get_or_probe(path, probe).await
    }
}

// No flags when the tool cannot print its help, so plans only use what every build accepts
pub async fn probe_flags(path: &Path) -> Flags {
    run(path, "--help")
        .await
        .map_or_else(|_| Flags::default(), |(_, text)| Flags::parse(&text))
}

fn find_in_path() -> Option<PathBuf> {
    let paths = env::var_os("PATH")?;
    env::split_paths(&paths)
        .map(|dir| dir.join(BINARY_NAME))
        .find(|candidate| candidate.is_file())
}

pub async fn probe_version(path: &Path) -> Result<(Option<u64>, Option<String>), RuntimeError> {
    let invalid = |reason: String| RuntimeError::BackendInvalid {
        path: path.to_string_lossy().into_owned(),
        reason,
    };
    let (_, text) = run(path, "--version").await.map_err(invalid)?;
    parse_version(&text).ok_or_else(|| {
        // Usually the loader error, e.g. a missing library
        let detail: String = text.trim().chars().take(MAX_ERROR_CHARS).collect();
        invalid(format!("unrecognized --version output: {detail}"))
    })
}

// None when the build does not support --list-devices
pub async fn list_devices(path: &Path) -> Option<Vec<String>> {
    let (success, text) = run(path, "--list-devices").await.ok()?;
    success.then(|| parse_devices(&text)).flatten()
}

// llama.cpp has moved this output between stdout and stderr, so both are returned
async fn run(path: &Path, arg: &str) -> Result<(bool, String), String> {
    let mut command = Command::new(path);
    command.arg(arg).stdin(Stdio::null()).kill_on_drop(true);
    let probe = async {
        let mut attempt = 0;
        loop {
            match command.output().await {
                Err(error) if is_busy(&error) && attempt < BUSY_RETRIES => {
                    attempt += 1;
                    tokio::time::sleep(BUSY_DELAY).await;
                }
                result => return result,
            }
        }
    };
    let output = tokio::time::timeout(PROBE_TIMEOUT, probe)
        .await
        .map_err(|_| format!("{arg} timed out"))?
        .map_err(|e| e.to_string())?;
    let text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
    );
    Ok((output.status.success(), text))
}

fn parse_devices(text: &str) -> Option<Vec<String>> {
    let mut lines = text.lines().map(str::trim);
    lines.find(|line| *line == "Available devices:")?;
    Some(
        lines
            .filter(|line| !line.is_empty() && *line != "(none)")
            .map(str::to_owned)
            .collect(),
    )
}

// Parses "5432 (1a2b3c4d)" and the newer "1.1.1-dev (build 12977, commit 1579b0254)";
// a missing build number is allowed for custom builds
pub fn parse_version(text: &str) -> Option<(Option<u64>, Option<String>)> {
    let rest = text
        .lines()
        .find_map(|line| line.trim().strip_prefix("version:"))?
        .trim();
    if let Some((_, details)) = rest.split_once("(build ") {
        let (build, commit) = details.trim_end_matches(')').split_once(", commit ")?;
        return Some((build.parse().ok(), Some(commit.to_owned())));
    }
    let mut parts = rest.split_whitespace();
    let build = parts.next().and_then(|n| n.parse().ok());
    let commit = parts
        .next()
        .and_then(|c| c.strip_prefix('(')?.strip_suffix(')'))
        .map(str::to_owned);
    Some((build, commit))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_llama_cpp_version_output() {
        let output = "ggml_cuda_init: found 1 CUDA devices\nversion: 5432 (1a2b3c4d)\nbuilt with cc (GCC) 14.2 for x86_64-linux\n";
        assert_eq!(
            parse_version(output),
            Some((Some(5432), Some("1a2b3c4d".into())))
        );
    }

    #[test]
    fn parses_semantic_version_output() {
        let output = "version: 1.1.1-dev (build 12977, commit 1579b0254)\nbuilt with GNU 11.4.0 for Linux x86_64\n";
        assert_eq!(
            parse_version(output),
            Some((Some(12977), Some("1579b0254".into())))
        );
    }

    #[test]
    fn parses_device_list() {
        assert_eq!(
            parse_devices("Available devices:\n  (none)\n"),
            Some(vec![])
        );
        assert_eq!(
            parse_devices("log\nAvailable devices:\n  CUDA0: RTX 3060 (12288 MiB)\n"),
            Some(vec!["CUDA0: RTX 3060 (12288 MiB)".into()])
        );
        assert_eq!(parse_devices("error: invalid argument"), None);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn detects_servers_without_devices() {
        use std::os::unix::fs::PermissionsExt;
        let dir = env::temp_dir().join(format!("devices-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("create");
        let cache = DeviceCache::default();
        for (name, script, expected) in [
            ("cpu", "echo 'Available devices:'; echo '  (none)'", false),
            ("gpu", "echo 'Available devices:'; echo '  CUDA0: X'", true),
            ("old", "exit 1", true),
        ] {
            let path = dir.join(name);
            std::fs::write(&path, format!("#!/bin/sh\n{script}\n")).expect("write");
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("chmod");
            assert_eq!(cache.has_devices(&path).await, expected, "{name}");
        }
        std::fs::remove_dir_all(&dir).expect("clean");
    }

    #[test]
    fn prefers_custom_then_managed_then_system() {
        let custom = Some(Path::new("custom"));
        let managed = Some(Path::new("managed"));
        let system = || Some(PathBuf::from("system"));
        let source = |c, m| select(c, m, system).map(|(_, source)| source);
        assert_eq!(source(custom, managed), Some(BackendSource::Settings));
        assert_eq!(source(None, managed), Some(BackendSource::Managed));
        assert_eq!(source(None, None), Some(BackendSource::SystemPath));
        assert_eq!(select(None, None, || None), None);
    }

    #[test]
    fn accepts_version_without_build_number() {
        assert_eq!(parse_version("version: unknown\n"), Some((None, None)));
    }

    #[test]
    fn rejects_unrelated_output() {
        assert_eq!(parse_version("usage: foo [options]"), None);
        assert_eq!(parse_version(""), None);
    }
}
