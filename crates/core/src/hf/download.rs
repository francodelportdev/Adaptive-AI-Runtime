use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;
use tokio::sync::watch;

use super::client::{HfClient, RepoFile};
use super::error::HfError;
use crate::hardware::free_space;

const PARTIAL_DIR: &str = ".partial";
const META_FILE: &str = "download.json";
const LOCK_FILE: &str = "lock";
const PART_EXTENSION: &str = "part";
const PROGRESS_INTERVAL: Duration = Duration::from_millis(200);
// Left free after a download, so the system and the model's own use keep some room
pub const DISK_RESERVE: u64 = 512 * 1024 * 1024;
const HASH_BUFFER: usize = 1024 * 1024;
// Speed is averaged over this window, so a short stall does not swing the time left
const SPEED_WINDOW: Duration = Duration::from_secs(5);

// How a download recovers from dropped connections: it reconnects up to `attempts` times in a
// row, waiting `first_delay`, then twice as long each time. Any new byte resets the count
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetryPolicy {
    pub attempts: u32,
    pub first_delay: Duration,
}

impl Default for RetryPolicy {
    // 1 + 2 + 4 + 8 + 16 s: about half a minute without a connection before pausing
    fn default() -> Self {
        Self {
            attempts: 5,
            first_delay: Duration::from_secs(1),
        }
    }
}

impl RetryPolicy {
    fn delay(&self, attempt: u32) -> Duration {
        self.first_delay
            .saturating_mul(1 << attempt.saturating_sub(1).min(16))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadPlan {
    pub repo: String,
    // Pinned commit, so every part comes from the same version
    pub revision: String,
    pub quant: String,
    pub files: Vec<RepoFile>,
}

impl DownloadPlan {
    pub fn id(&self) -> String {
        download_id(&self.repo, &self.quant)
    }

    pub fn total_bytes(&self) -> u64 {
        self.files.iter().map(|f| f.size_bytes).sum()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DownloadPhase {
    Checking,
    Downloading,
    // The connection dropped; waiting before trying again
    Reconnecting,
    Verifying,
    Done,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadProgress {
    pub id: String,
    pub repo: String,
    pub quant: String,
    pub phase: DownloadPhase,
    pub received_bytes: u64,
    pub total_bytes: u64,
    // Average over the last few seconds; None until there is enough to measure
    pub bytes_per_sec: Option<u64>,
    // Set while reconnecting: which attempt this is, out of how many
    pub reconnect: Option<Reconnect>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Reconnect {
    pub attempt: u32,
    pub max_attempts: u32,
}

impl DownloadProgress {
    pub fn new(plan: &DownloadPlan, received_bytes: u64) -> Self {
        Self {
            id: plan.id(),
            repo: plan.repo.clone(),
            quant: plan.quant.clone(),
            phase: DownloadPhase::Checking,
            received_bytes,
            total_bytes: plan.total_bytes(),
            bytes_per_sec: None,
            reconnect: None,
        }
    }
}

// Bytes received over a sliding window of time
#[derive(Debug, Default)]
struct SpeedMeter {
    samples: std::collections::VecDeque<(Instant, u64)>,
}

impl SpeedMeter {
    fn record(&mut self, at: Instant, received: u64) -> Option<u64> {
        self.samples.push_back((at, received));
        // Keeps one sample from before a long gap, so a stall lowers the speed instead of
        // hiding it
        while self.samples.len() > 2
            && self
                .samples
                .front()
                .is_some_and(|(t, _)| at.duration_since(*t) > SPEED_WINDOW)
        {
            self.samples.pop_front();
        }
        let (first_at, first) = *self.samples.front()?;
        let elapsed = at.duration_since(first_at).as_secs_f64();
        // Under a second of data says little about the speed
        (elapsed >= 1.0).then(|| (received.saturating_sub(first) as f64 / elapsed) as u64)
    }

    // A reconnect starts a new measurement
    fn reset(&mut self) {
        self.samples.clear();
    }
}

// An unfinished download that can be resumed
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PartialDownload {
    pub id: String,
    pub repo: String,
    pub quant: String,
    pub revision: String,
    pub received_bytes: u64,
    pub total_bytes: u64,
}

pub fn download_id(repo: &str, quant: &str) -> String {
    format!("{}--{}", safe_name(repo), safe_name(quant))
}

// "Qwen/Qwen3-4B-GGUF" becomes "Qwen--Qwen3-4B-GGUF"
pub fn repo_dir_name(repo: &str) -> String {
    safe_name(repo)
}

fn safe_name(text: &str) -> String {
    text.replace('/', "--")
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect::<String>()
        .trim_start_matches('.')
        .to_owned()
}

fn file_name(file: &RepoFile) -> String {
    safe_name(file.path.rsplit('/').next().unwrap_or(&file.path))
}

fn partial_dir(models: &Path, id: &str) -> PathBuf {
    models.join(PARTIAL_DIR).join(id)
}

fn part_path(dir: &Path, file: &RepoFile) -> PathBuf {
    dir.join(format!("{}.{PART_EXTENSION}", file_name(file)))
}

fn received(dir: &Path, plan: &DownloadPlan) -> u64 {
    plan.files
        .iter()
        .map(|f| {
            fs::metadata(part_path(dir, f))
                .map_or(0, |m| m.len())
                .min(f.size_bytes)
        })
        .sum()
}

fn read_meta(dir: &Path) -> Option<DownloadPlan> {
    serde_json::from_str(&fs::read_to_string(dir.join(META_FILE)).ok()?).ok()
}

pub fn partial_plan(models: &Path, id: &str) -> Option<DownloadPlan> {
    read_meta(&partial_dir(models, id))
}

pub fn list_partials(models: &Path) -> Vec<PartialDownload> {
    let mut partials: Vec<PartialDownload> = fs::read_dir(models.join(PARTIAL_DIR))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let dir = entry.path();
            let plan = read_meta(&dir)?;
            Some(PartialDownload {
                id: plan.id(),
                received_bytes: received(&dir, &plan),
                total_bytes: plan.total_bytes(),
                repo: plan.repo,
                quant: plan.quant,
                revision: plan.revision,
            })
        })
        .collect();
    partials.sort_by(|a, b| a.id.cmp(&b.id));
    partials
}

pub fn discard(models: &Path, id: &str) -> Result<(), HfError> {
    // An id like ".." becomes empty, which would name the folder of every paused download
    let name = safe_name(id);
    if name.is_empty() || id != name {
        return Err(HfError::NotFound(id.to_owned()));
    }
    let dir = partial_dir(models, &name);
    // Refused while another process downloads into it
    if let Ok(lock) = fs::File::open(dir.join(LOCK_FILE))
        && lock.try_lock().is_err()
    {
        return Err(HfError::Busy);
    }
    match fs::remove_dir_all(dir) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

// Downloads every file of the plan into the models folder and returns the model's first file.
// Unfinished parts stay in a hidden folder, so a cancelled or failed download resumes where
// it stopped. Each file is checked against its published SHA-256 before it is moved in place
pub async fn download(
    client: &HfClient,
    models: &Path,
    plan: &DownloadPlan,
    cancel: &mut watch::Receiver<bool>,
    retry: RetryPolicy,
    on_progress: &(dyn Fn(&DownloadProgress) + Send + Sync),
) -> Result<PathBuf, HfError> {
    let id = plan.id();
    let dir = partial_dir(models, &id);
    // Parts of another commit cannot be continued
    if read_meta(&dir).is_some_and(|old| old.revision != plan.revision || old.files != plan.files) {
        discard(models, &id)?;
    }
    fs::create_dir_all(&dir)?;
    // Another process may be downloading the same model; the lock goes with the folder
    let lock = fs::File::create(dir.join(LOCK_FILE))?;
    if lock.try_lock().is_err() {
        return Err(HfError::Busy);
    }
    fs::write(
        dir.join(META_FILE),
        serde_json::to_string_pretty(plan).map_err(io::Error::other)?,
    )?;

    let total = plan.total_bytes();
    let progress = DownloadProgress::new(plan, received(&dir, plan));
    on_progress(&progress);

    let needed = total.saturating_sub(progress.received_bytes);
    if let Some(available) = free_space(&dir)
        && available < needed.saturating_add(DISK_RESERVE)
    {
        return Err(HfError::DiskSpace {
            needed: needed.saturating_add(DISK_RESERVE),
            available,
        });
    }

    let progress = Mutex::new((progress, SpeedMeter::default()));
    let report = |update: &dyn Fn(&mut DownloadProgress)| {
        if let Ok(mut guard) = progress.lock() {
            let (current, meter) = &mut *guard;
            update(current);
            match current.phase {
                DownloadPhase::Downloading => {
                    current.bytes_per_sec = meter.record(Instant::now(), current.received_bytes);
                }
                _ => {
                    meter.reset();
                    current.bytes_per_sec = None;
                }
            }
            on_progress(current);
        }
    };
    for file in &plan.files {
        let part = part_path(&dir, file);
        download_file(client, plan, file, &part, cancel, retry, &report).await?;
    }

    let target_dir = models.join(repo_dir_name(&plan.repo));
    fs::create_dir_all(&target_dir)?;
    let mut first = None;
    for file in &plan.files {
        let target = target_dir.join(file_name(file));
        fs::rename(part_path(&dir, file), &target)?;
        first.get_or_insert(target);
    }
    drop(lock);
    fs::remove_dir_all(&dir)?;
    report(&|p| p.phase = DownloadPhase::Done);
    first.ok_or_else(|| HfError::InvalidResponse("the model has no files".into()))
}

async fn download_file(
    client: &HfClient,
    plan: &DownloadPlan,
    file: &RepoFile,
    part: &Path,
    cancel: &mut watch::Receiver<bool>,
    retry: RetryPolicy,
    report: &Report<'_>,
) -> Result<(), HfError> {
    if fs::metadata(part).is_ok_and(|m| m.len() > file.size_bytes) {
        fs::remove_file(part)?;
    }
    // The hash has to cover the bytes from earlier sessions too. It stays in memory across
    // reconnects, so each one continues with a Range request instead of reading the part again
    let (mut hasher, mut have) = hash_existing(part.to_path_buf()).await?;

    // Failed connections in a row; any new byte starts the count again
    let mut failures = 0u32;
    while have < file.size_bytes {
        let before = have;
        let error = match transfer(
            client,
            plan,
            file,
            part,
            &mut hasher,
            &mut have,
            cancel,
            report,
        )
        .await
        {
            Ok(()) if have >= file.size_bytes => break,
            // A connection that closed early leaves the part for the next attempt
            Ok(()) => HfError::Network(format!(
                "the connection closed after {have} of {} bytes",
                file.size_bytes
            )),
            Err(error) if is_transient(&error) => error,
            Err(error) => return Err(error),
        };
        if have > before {
            failures = 0;
        }
        failures += 1;
        if failures > retry.attempts {
            return Err(error);
        }
        let wait = match &error {
            HfError::RateLimited {
                retry_after_secs: Some(secs),
            } => retry.delay(failures).max(Duration::from_secs(*secs)),
            _ => retry.delay(failures),
        };
        report(&|p| {
            p.phase = DownloadPhase::Reconnecting;
            p.reconnect = Some(Reconnect {
                attempt: failures,
                max_attempts: retry.attempts,
            });
        });
        tokio::select! {
            () = tokio::time::sleep(wait) => {}
            () = async { drop(cancel.wait_for(|cancelled| *cancelled).await) } => {
                return Err(HfError::Cancelled);
            }
        }
    }

    report(&|p| {
        p.phase = DownloadPhase::Verifying;
        p.reconnect = None;
    });
    let digest = hex(&hasher.finalize());
    if let Some(expected) = &file.sha256
        && *expected != digest
    {
        fs::remove_file(part)?;
        report(&|p| p.received_bytes = p.received_bytes.saturating_sub(file.size_bytes));
        return Err(HfError::ChecksumMismatch(file.path.clone()));
    }
    Ok(())
}

// Worth another try: the network or the server failed, not the request or the disk
fn is_transient(error: &HfError) -> bool {
    match error {
        HfError::Network(_) | HfError::RateLimited { .. } => true,
        HfError::Http { status, .. } => *status >= 500,
        _ => false,
    }
}

// One connection: appends what the server sends to the part until it ends or fails
#[allow(clippy::too_many_arguments)]
async fn transfer(
    client: &HfClient,
    plan: &DownloadPlan,
    file: &RepoFile,
    part: &Path,
    hasher: &mut Sha256,
    have: &mut u64,
    cancel: &mut watch::Receiver<bool>,
    report: &Report<'_>,
) -> Result<(), HfError> {
    let url = client.file_url(&plan.repo, &plan.revision, &file.path)?;
    let mut response = client.get_range(&plan.repo, &url, *have, None).await?;
    let mut output = tokio::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(part)
        .await?;
    // A server that ignores Range sends everything again
    if *have > 0 && response.status() != reqwest::StatusCode::PARTIAL_CONTENT {
        output.set_len(0).await?;
        *hasher = Sha256::new();
        let dropped = *have;
        report(&|p| p.received_bytes = p.received_bytes.saturating_sub(dropped));
        *have = 0;
    }
    report(&|p| {
        p.phase = DownloadPhase::Downloading;
        p.reconnect = None;
    });
    let mut last_report = Instant::now();
    let mut unreported = 0u64;
    let result = loop {
        let chunk = tokio::select! {
            chunk = response.chunk() => chunk,
            // The guard `wait_for` returns must not live across the awaits below
            () = async { drop(cancel.wait_for(|cancelled| *cancelled).await) } => {
                break Err(HfError::Cancelled);
            }
        };
        let chunk = match chunk {
            Ok(Some(chunk)) => chunk,
            Ok(None) => break Ok(()),
            Err(error) => break Err(error.into()),
        };
        if *have + chunk.len() as u64 > file.size_bytes {
            break Err(HfError::InvalidResponse(format!(
                "{} is larger than published",
                file.path
            )));
        }
        if let Err(error) = output.write_all(&chunk).await {
            break Err(error.into());
        }
        hasher.update(&chunk);
        *have += chunk.len() as u64;
        unreported += chunk.len() as u64;
        if last_report.elapsed() >= PROGRESS_INTERVAL {
            let delta = unreported;
            report(&|p| p.received_bytes += delta);
            unreported = 0;
            last_report = Instant::now();
        }
    };
    // Whatever arrived is on disk and counted, however the connection ended
    output.flush().await?;
    report(&|p| p.received_bytes += unreported);
    result
}

// Applies a change to the shared progress and reports it
type Report<'a> = dyn Fn(&dyn Fn(&mut DownloadProgress)) + Sync + 'a;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

// Hashes a part left by an earlier session; returns the hasher and how many bytes it covered
async fn hash_existing(part: PathBuf) -> Result<(Sha256, u64), HfError> {
    tokio::task::spawn_blocking(move || {
        let mut hasher = Sha256::new();
        let mut total = 0u64;
        let mut file = match fs::File::open(&part) {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok((hasher, 0)),
            Err(e) => return Err(e.into()),
        };
        let mut buffer = vec![0u8; HASH_BUFFER];
        loop {
            let n = file.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            hasher.update(&buffer[..n]);
            total += n as u64;
        }
        Ok((hasher, total))
    })
    .await
    .map_err(|e| HfError::Io(io::Error::other(e)))?
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Arc;
    use std::sync::atomic::Ordering;

    use super::*;
    use crate::hf::test_server::{Behavior, TestServer, serve};

    struct Setup {
        models: PathBuf,
        server: TestServer,
        behavior: Arc<Mutex<Behavior>>,
        plan: DownloadPlan,
        bodies: Vec<Vec<u8>>,
    }

    fn sha(bytes: &[u8]) -> String {
        hex(&Sha256::digest(bytes))
    }

    async fn setup(name: &str, parts: usize, corrupt: bool) -> Setup {
        let models =
            std::env::temp_dir().join(format!("hf-download-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&models);
        fs::create_dir_all(&models).expect("dir");
        let mut files = HashMap::new();
        let mut repo_files = Vec::new();
        let mut bodies = Vec::new();
        for index in 1..=parts {
            let body: Vec<u8> = (0..300_000u32)
                .map(|i| (i * 7 + index as u32) as u8)
                .collect();
            let path = if parts == 1 {
                "m-Q4_K_M.gguf".to_owned()
            } else {
                format!("Q4_K_M/m-Q4_K_M-{index:05}-of-{parts:05}.gguf")
            };
            files.insert(format!("/org/model/resolve/abc/{path}"), body.clone());
            repo_files.push(RepoFile {
                path,
                size_bytes: body.len() as u64,
                sha256: Some(if corrupt { sha(b"other") } else { sha(&body) }),
            });
            bodies.push(body);
        }
        let behavior = Arc::new(Mutex::new(Behavior::Normal));
        let server = serve(files, Arc::clone(&behavior)).await;
        Setup {
            models,
            server,
            behavior,
            plan: DownloadPlan {
                repo: "org/model".into(),
                revision: "abc".into(),
                quant: "Q4_K_M".into(),
                files: repo_files,
            },
            bodies,
        }
    }

    // Reconnects quickly, so the tests do not wait for real backoff
    const FAST_RETRY: RetryPolicy = RetryPolicy {
        attempts: 5,
        first_delay: Duration::from_millis(5),
    };

    impl Setup {
        async fn run(&self, cancel: &mut watch::Receiver<bool>) -> Result<PathBuf, HfError> {
            self.run_recording(cancel).await.0
        }

        // Also returns every progress report
        async fn run_recording(
            &self,
            cancel: &mut watch::Receiver<bool>,
        ) -> (Result<PathBuf, HfError>, Vec<DownloadProgress>) {
            let client = HfClient::new(&self.server.base, None).expect("client");
            let reports = Mutex::new(Vec::new());
            let record = |p: &DownloadProgress| reports.lock().expect("lock").push(p.clone());
            let result = download(
                &client,
                &self.models,
                &self.plan,
                cancel,
                FAST_RETRY,
                &record,
            )
            .await;
            (result, reports.into_inner().expect("lock"))
        }

        fn range_starts(&self) -> Vec<u64> {
            let requests = self.server.served.requests.lock().expect("lock");
            requests
                .iter()
                .filter_map(|r| {
                    let lower = r.to_lowercase();
                    let start = lower
                        .split("range: bytes=")
                        .nth(1)?
                        .split('-')
                        .next()?
                        .to_owned();
                    start.parse().ok()
                })
                .collect()
        }

        fn set(&self, behavior: Behavior) {
            *self.behavior.lock().expect("lock") = behavior;
        }
    }

    impl Drop for Setup {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.models);
        }
    }

    #[tokio::test]
    async fn downloads_and_verifies_every_part() {
        let setup = setup("parts", 3, false).await;
        let (_sender, mut cancel) = watch::channel(false);
        let first = setup.run(&mut cancel).await.expect("download");
        assert_eq!(
            first,
            setup.models.join("org--model/m-Q4_K_M-00001-of-00003.gguf")
        );
        for (index, body) in setup.bodies.iter().enumerate() {
            let path = setup.models.join(format!(
                "org--model/m-Q4_K_M-{:05}-of-00003.gguf",
                index + 1
            ));
            assert_eq!(&fs::read(path).expect("part"), body);
        }
        assert!(list_partials(&setup.models).is_empty());
        assert!(
            !setup
                .models
                .join(PARTIAL_DIR)
                .join(setup.plan.id())
                .exists()
        );
    }

    #[tokio::test]
    async fn reconnects_and_resumes_when_the_connection_drops() {
        let setup = setup("reconnect", 1, false).await;
        let (_sender, mut cancel) = watch::channel(false);
        // Every connection drops after 100 000 bytes; each reconnect continues from there
        setup.set(Behavior::CutAfter(100_000));
        let (result, reports) = setup.run_recording(&mut cancel).await;
        let path = result.expect("download survives dropped connections");
        assert_eq!(fs::read(path).expect("file"), setup.bodies[0]);
        assert_eq!(setup.range_starts(), [0, 100_000, 200_000]);
        // Nothing was sent twice
        assert_eq!(setup.server.served.bytes.load(Ordering::SeqCst), 300_000);
        // Progress made between drops resets the count, so it never passes the first attempt
        let attempts: Vec<u32> = reports
            .iter()
            .filter_map(|p| p.reconnect.map(|r| r.attempt))
            .collect();
        assert!(
            !attempts.is_empty() && attempts.iter().all(|a| *a == 1),
            "{attempts:?}"
        );
        assert!(
            reports
                .iter()
                .filter(|p| p.phase == DownloadPhase::Reconnecting)
                .all(|p| p.reconnect.is_some_and(|r| r.max_attempts == 5))
        );
    }

    #[tokio::test]
    async fn pauses_with_the_progress_saved_after_every_retry_fails() {
        let setup = setup("give-up", 1, false).await;
        let (_sender, mut cancel) = watch::channel(false);
        setup.set(Behavior::CutAfter(100_000));
        // The first connection works, then the network goes down for good
        let behavior = Arc::clone(&setup.behavior);
        let watcher = tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_millis(1)).await;
                let mut current = behavior.lock().expect("lock");
                if *current == Behavior::CutAfter(100_000) {
                    *current = Behavior::Down;
                    break;
                }
            }
        });
        let (result, reports) = setup.run_recording(&mut cancel).await;
        watcher.await.expect("watcher");
        assert!(matches!(result, Err(HfError::Network(_))), "{result:?}");
        let attempts: Vec<u32> = reports
            .iter()
            .filter_map(|p| p.reconnect.map(|r| r.attempt))
            .collect();
        assert_eq!(attempts, [1, 2, 3, 4, 5]);
        // What arrived before the network went down stays for a later resume
        let partials = list_partials(&setup.models);
        assert_eq!(partials.len(), 1);
        let kept = partials[0].received_bytes;
        assert!(kept > 0 && kept <= 100_000, "{kept}");

        setup.set(Behavior::Normal);
        let path = setup.run(&mut cancel).await.expect("resume");
        assert_eq!(fs::read(path).expect("file"), setup.bodies[0]);
        assert_eq!(setup.range_starts().last(), Some(&kept));
    }

    #[tokio::test]
    async fn cancelling_while_reconnecting_stops_at_once() {
        let setup = setup("cancel-retry", 1, false).await;
        setup.set(Behavior::Down);
        let (sender, mut cancel) = watch::channel(false);
        let client = HfClient::new(&setup.server.base, None).expect("client");
        // A long wait between attempts, which the cancel must cut short
        let slow = RetryPolicy {
            attempts: 5,
            first_delay: Duration::from_secs(60),
        };
        let canceller = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(300)).await;
            sender.send_replace(true);
            sender
        });
        let result = tokio::time::timeout(
            Duration::from_secs(10),
            download(
                &client,
                &setup.models,
                &setup.plan,
                &mut cancel,
                slow,
                &|_| {},
            ),
        )
        .await
        .expect("cancel did not stop the wait");
        assert!(matches!(result, Err(HfError::Cancelled)), "{result:?}");
        let _sender = canceller.await.expect("canceller");
    }

    #[test]
    fn measures_speed_over_a_window() {
        let mut meter = SpeedMeter::default();
        let start = Instant::now();
        assert_eq!(meter.record(start, 0), None);
        assert_eq!(meter.record(start + Duration::from_millis(500), 500), None);
        assert_eq!(
            meter.record(start + Duration::from_secs(2), 2_000),
            Some(1_000)
        );
        // After an 8 s gap the speed covers the gap: 16 000 bytes in 8 s
        assert_eq!(
            meter.record(start + Duration::from_secs(10), 18_000),
            Some(2_000)
        );
        // Then old samples fall out of the window, so it follows the recent rate
        assert_eq!(
            meter.record(start + Duration::from_secs(11), 28_000),
            Some(10_000)
        );
        meter.reset();
        assert_eq!(meter.record(start + Duration::from_secs(11), 19_000), None);
    }

    #[test]
    fn waits_twice_as_long_after_each_failure() {
        let policy = RetryPolicy::default();
        let delays: Vec<u64> = (1..=5).map(|a| policy.delay(a).as_secs()).collect();
        assert_eq!(delays, [1, 2, 4, 8, 16]);
    }

    #[tokio::test]
    async fn cancelling_keeps_the_part_for_later() {
        let setup = setup("cancel", 1, false).await;
        setup.set(Behavior::Stall);
        let (sender, mut cancel) = watch::channel(false);
        let canceller = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(300)).await;
            sender.send_replace(true);
            sender
        });
        let result = tokio::time::timeout(Duration::from_secs(10), setup.run(&mut cancel))
            .await
            .expect("cancel did not stop the download");
        assert!(matches!(result, Err(HfError::Cancelled)), "{result:?}");
        let _sender = canceller.await.expect("canceller");
        let partials = list_partials(&setup.models);
        assert_eq!(partials[0].received_bytes, 150_000);

        discard(&setup.models, &partials[0].id).expect("discard");
        assert!(list_partials(&setup.models).is_empty());
    }

    #[tokio::test]
    async fn rejects_a_checksum_mismatch() {
        let setup = setup("checksum", 1, true).await;
        let (_sender, mut cancel) = watch::channel(false);
        let result = setup.run(&mut cancel).await;
        assert!(
            matches!(result, Err(HfError::ChecksumMismatch(_))),
            "{result:?}"
        );
        // Nothing reaches the library, and the bad bytes are gone
        assert!(!setup.models.join("org--model").exists());
        assert_eq!(list_partials(&setup.models)[0].received_bytes, 0);
    }

    #[test]
    fn names_are_safe_on_disk() {
        assert_eq!(repo_dir_name("Qwen/Qwen3-4B-GGUF"), "Qwen--Qwen3-4B-GGUF");
        assert_eq!(download_id("a/b", "Q4 K"), "a--b--Q4_K");
        assert_eq!(safe_name("../x"), "--x");
    }

    #[test]
    fn discard_removes_only_the_named_download() {
        let models = std::env::temp_dir().join(format!("discard-{}", std::process::id()));
        let _ = fs::remove_dir_all(&models);
        let kept = partial_dir(&models, "org--model--Q4_K_M");
        let gone = partial_dir(&models, "org--other--Q8_0");
        for dir in [&kept, &gone] {
            fs::create_dir_all(dir).expect("dir");
            fs::write(dir.join("a.part"), b"data").expect("part");
        }
        fs::write(models.join("model.gguf"), b"GGUF").expect("model");

        for id in [
            "..",
            ".",
            "",
            "../..",
            "org--model--Q4_K_M/..",
            "/etc",
            "org/model",
        ] {
            assert!(
                matches!(discard(&models, id), Err(HfError::NotFound(_))),
                "{id}"
            );
        }
        assert!(kept.join("a.part").exists());
        assert!(models.join("model.gguf").exists());

        discard(&models, "org--other--Q8_0").expect("discard");
        assert!(!gone.exists());
        assert!(kept.join("a.part").exists());
        let _ = fs::remove_dir_all(&models);
    }
}
