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
    let progress = DownloadProgress {
        id,
        repo: plan.repo.clone(),
        quant: plan.quant.clone(),
        phase: DownloadPhase::Checking,
        received_bytes: received(&dir, plan),
        total_bytes: total,
    };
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

    let progress = Mutex::new(progress);
    let report = |update: &dyn Fn(&mut DownloadProgress)| {
        if let Ok(mut current) = progress.lock() {
            update(&mut current);
            on_progress(&current);
        }
    };
    for file in &plan.files {
        download_file(client, plan, file, &part_path(&dir, file), cancel, &report).await?;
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
    report: &Report<'_>,
) -> Result<(), HfError> {
    if fs::metadata(part).is_ok_and(|m| m.len() > file.size_bytes) {
        fs::remove_file(part)?;
    }
    // The hash has to cover the bytes from earlier sessions too
    let (mut hasher, mut have) = hash_existing(part.to_path_buf()).await?;

    if have < file.size_bytes {
        let url = client.file_url(&plan.repo, &plan.revision, &file.path)?;
        let mut response = client.get_range(&plan.repo, &url, have, None).await?;
        let mut output = tokio::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(part)
            .await?;
        // A server that ignores Range sends everything again
        if have > 0 && response.status() != reqwest::StatusCode::PARTIAL_CONTENT {
            output.set_len(0).await?;
            hasher = Sha256::new();
            report(&|p| p.received_bytes = p.received_bytes.saturating_sub(have));
            have = 0;
        }
        report(&|p| p.phase = DownloadPhase::Downloading);
        let mut last_report = Instant::now();
        let mut unreported = 0u64;
        loop {
            let chunk = tokio::select! {
                chunk = response.chunk() => chunk?,
                // The guard `wait_for` returns must not live across the awaits below
                () = async { drop(cancel.wait_for(|cancelled| *cancelled).await) } => {
                    output.flush().await?;
                    report(&|p| p.received_bytes += unreported);
                    return Err(HfError::Cancelled);
                }
            };
            let Some(chunk) = chunk else { break };
            if have + chunk.len() as u64 > file.size_bytes {
                return Err(HfError::InvalidResponse(format!(
                    "{} is larger than published",
                    file.path
                )));
            }
            output.write_all(&chunk).await?;
            hasher.update(&chunk);
            have += chunk.len() as u64;
            unreported += chunk.len() as u64;
            if last_report.elapsed() >= PROGRESS_INTERVAL {
                let delta = unreported;
                report(&|p| p.received_bytes += delta);
                unreported = 0;
                last_report = Instant::now();
            }
        }
        output.flush().await?;
        report(&|p| p.received_bytes += unreported);
    }

    // A connection that closed early leaves the part for the next attempt
    if have < file.size_bytes {
        return Err(HfError::Network(format!(
            "the connection closed after {have} of {} bytes",
            file.size_bytes
        )));
    }
    report(&|p| p.phase = DownloadPhase::Verifying);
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

    impl Setup {
        async fn run(&self, cancel: &mut watch::Receiver<bool>) -> Result<PathBuf, HfError> {
            let client = HfClient::new(&self.server.base, None).expect("client");
            download(&client, &self.models, &self.plan, cancel, &|_| {}).await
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
    async fn resumes_where_the_connection_closed() {
        let setup = setup("resume", 1, false).await;
        let (_sender, mut cancel) = watch::channel(false);
        setup.set(Behavior::CutAfter(100_000));
        assert!(matches!(
            setup.run(&mut cancel).await,
            Err(HfError::Network(_))
        ));
        let partials = list_partials(&setup.models);
        assert_eq!(partials.len(), 1);
        assert_eq!(partials[0].received_bytes, 100_000);

        setup.set(Behavior::Normal);
        let before = setup.server.served.bytes.load(Ordering::SeqCst);
        let path = setup.run(&mut cancel).await.expect("resume");
        assert_eq!(fs::read(path).expect("file"), setup.bodies[0]);
        // Only the missing 200 000 bytes were sent again
        assert_eq!(
            setup.server.served.bytes.load(Ordering::SeqCst) - before,
            200_000
        );
        let requests = setup.server.served.requests.lock().expect("lock");
        assert!(
            requests
                .last()
                .is_some_and(|r| r.to_lowercase().contains("range: bytes=100000-"))
        );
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
