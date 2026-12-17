use std::fs::{self, File};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use flate2::Compression;
use flate2::write::GzEncoder;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio::sync::watch;

use super::error::BackendError;
use super::install::{InstallPhase, InstallProgress, install, remove_dir};
use super::registry::InstalledBackend;
use super::release::{Asset, fetch_latest};
use super::variant::{Backend, Platform, Variant, variants_for};
use crate::runtime::{BINARY_NAME, probe_version};

const BUILD: u64 = 4242;
const SERVER_SCRIPT: &str = "#!/bin/sh
case \"$1\" in
  --version) echo 'version: 1.0.0 (build 4242, commit abc1234)' >&2 ;;
  --list-devices) echo 'Available devices:'; echo '  (none)' ;;
esac
";

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("install-{name}-{}", std::process::id()));
        remove_dir(&path).expect("clean");
        fs::create_dir_all(&path).expect("create");
        Self(path)
    }

    fn root(&self) -> PathBuf {
        self.0.join("backends")
    }

    fn installed(&self) -> Vec<String> {
        fs::read_dir(self.root())
            .expect("read")
            .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
            .collect()
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = remove_dir(&self.0);
    }
}

fn archive(temp: &TempDir) -> Vec<u8> {
    let path = temp.0.join("source.tar.gz");
    let encoder = GzEncoder::new(File::create(&path).expect("file"), Compression::fast());
    let mut tar = tar::Builder::new(encoder);
    let mut header = tar::Header::new_gnu();
    header.set_size(SERVER_SCRIPT.len() as u64);
    // Not executable, so the installer has to fix the mode
    header.set_mode(0o644);
    tar.append_data(
        &mut header,
        format!("llama-b{BUILD}/{BINARY_NAME}"),
        SERVER_SCRIPT.as_bytes(),
    )
    .expect("add");
    tar.into_inner().and_then(GzEncoder::finish).expect("tar");
    fs::read(path).expect("read")
}

// With `stall` it sends only half of the body and keeps the connection open
async fn serve(body: Vec<u8>, stall: bool) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let address = listener.local_addr().expect("address");
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let mut stream = BufReader::new(stream);
            let mut line = String::new();
            while stream.read_line(&mut line).await.is_ok_and(|n| n > 2) {
                line.clear();
            }
            let head = format!(
                "HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                body.len()
            );
            let sent = if stall { body.len() / 2 } else { body.len() };
            let _ = stream.write_all(head.as_bytes()).await;
            let _ = stream.write_all(&body[..sent]).await;
            let _ = stream.flush().await;
            if stall {
                std::future::pending::<()>().await;
            }
        }
    });
    format!("http://{address}/llama.tar.gz")
}

fn sha256(body: &[u8]) -> String {
    let hash = Sha256::digest(body);
    let hex: String = hash.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("sha256:{hex}")
}

fn cpu_variant(url: String, size: usize, digest: Option<String>) -> Variant {
    Variant {
        backend: Backend::Cpu,
        assets: vec![Asset {
            name: format!("llama-b{BUILD}-bin-ubuntu-x64.tar.gz"),
            size: size as u64,
            digest,
            url,
        }],
    }
}

async fn run(
    root: &Path,
    variant: &Variant,
    cancel: watch::Receiver<bool>,
    on_progress: impl Fn(InstallProgress),
) -> Result<InstalledBackend, BackendError> {
    let client = reqwest::Client::builder()
        .no_proxy()
        .build()
        .expect("client");
    let install = install(&client, root, BUILD, variant, cancel, on_progress);
    tokio::time::timeout(Duration::from_secs(20), install)
        .await
        .expect("install hung")
}

#[tokio::test]
async fn installs_and_validates_a_release() {
    let temp = TempDir::new("success");
    let body = archive(&temp);
    let url = serve(body.clone(), false).await;
    let variant = cpu_variant(url, body.len(), Some(sha256(&body)));
    let (_sender, cancel) = watch::channel(false);
    let phases = std::sync::Mutex::new(Vec::new());
    let installed = run(&temp.root(), &variant, cancel, |progress| {
        assert_eq!(progress.total_bytes, body.len() as u64);
        let mut phases = phases.lock().expect("lock");
        if phases.last() != Some(&progress.phase) {
            phases.push(progress.phase);
        }
    })
    .await
    .expect("install");

    assert_eq!(installed.id, "b4242-cpu");
    assert!(installed.checksum_verified);
    assert_eq!(installed.devices, Some(vec![]));
    assert_eq!(
        installed.server_path,
        temp.root().join("b4242-cpu").join(BINARY_NAME)
    );
    let mode = fs::metadata(&installed.server_path)
        .expect("metadata")
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o755);
    assert_eq!(
        phases.into_inner().expect("lock"),
        [
            InstallPhase::Downloading,
            InstallPhase::Extracting,
            InstallPhase::Validating
        ]
    );
    assert_eq!(temp.installed(), ["b4242-cpu"]);
}

#[tokio::test]
async fn marks_a_release_without_digest_as_not_verified() {
    let temp = TempDir::new("no-digest");
    let body = archive(&temp);
    let variant = cpu_variant(serve(body.clone(), false).await, body.len(), None);
    let (_sender, cancel) = watch::channel(false);
    let installed = run(&temp.root(), &variant, cancel, |_| {})
        .await
        .expect("install");
    assert!(!installed.checksum_verified);
}

#[tokio::test]
async fn rejects_a_checksum_mismatch_and_leaves_nothing() {
    let temp = TempDir::new("mismatch");
    let body = archive(&temp);
    let url = serve(body.clone(), false).await;
    let variant = cpu_variant(url, body.len(), Some(sha256(b"something else")));
    let (_sender, cancel) = watch::channel(false);
    let result = run(&temp.root(), &variant, cancel, |_| {}).await;
    assert!(matches!(result, Err(BackendError::ChecksumMismatch(_))));
    assert!(temp.installed().is_empty());
}

#[tokio::test]
async fn cancels_a_download_in_progress_and_leaves_nothing() {
    let temp = TempDir::new("cancel");
    let body = archive(&temp);
    // The server never finishes, so only the cancel can end this install
    let url = serve(body.clone(), true).await;
    let variant = cpu_variant(url, body.len(), Some(sha256(&body)));
    let (sender, cancel) = watch::channel(false);
    let result = run(&temp.root(), &variant, cancel, |progress| {
        assert_eq!(progress.phase, InstallPhase::Downloading);
        sender.send_replace(true);
    })
    .await;
    assert!(matches!(result, Err(BackendError::Cancelled)));
    assert!(temp.installed().is_empty());
}

#[tokio::test]
#[ignore = "downloads a real build from GitHub"]
async fn installs_the_latest_official_cpu_build() {
    let temp = TempDir::new("official");
    let client = reqwest::Client::builder()
        .user_agent(super::USER_AGENT)
        .https_only(true)
        .build()
        .expect("client");
    let release = fetch_latest(&client).await.expect("release");
    let build = release.build().expect("build");
    let variants = variants_for(&release, Platform::current().expect("platform"));
    let cpu = variants
        .iter()
        .find(|v| v.backend == Backend::Cpu)
        .expect("cpu variant");
    let (_sender, cancel) = watch::channel(false);
    let installed = install(&client, &temp.root(), build, cpu, cancel, |_| {})
        .await
        .expect("install");
    assert!(installed.checksum_verified);
    let (reported, _) = probe_version(&installed.server_path).await.expect("probe");
    assert_eq!(reported, Some(build));
    println!(
        "installed {} with devices {:?}",
        installed.id, installed.devices
    );
}
