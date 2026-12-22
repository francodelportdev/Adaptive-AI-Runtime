use std::fs::{self, File};
use std::io::{self, BufReader};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use flate2::read::GzDecoder;
use serde::Serialize;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncWriteExt, BufWriter};
use tokio::sync::watch;

use crate::runtime::{BINARY_NAME, list_devices, probe_version};

use super::error::BackendError;
use super::registry::InstalledBackend;
use super::release::{Asset, get};
use super::variant::Variant;

const STAGING_PREFIX: &str = ".staging-";
const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum InstallPhase {
    Downloading,
    Extracting,
    Validating,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallProgress {
    pub variant: String,
    pub phase: InstallPhase,
    pub received_bytes: u64,
    pub total_bytes: u64,
}

// Everything happens in a staging folder that is renamed only after validation succeeds
pub async fn install(
    client: &reqwest::Client,
    root: &Path,
    build: u64,
    variant: &Variant,
    cancel: watch::Receiver<bool>,
    on_progress: impl Fn(InstallProgress),
) -> Result<InstalledBackend, BackendError> {
    let id = format!("b{build}-{}", variant.backend);
    let staging = root.join(format!("{STAGING_PREFIX}{id}"));
    remove_dir(&staging)?;
    fs::create_dir_all(&staging)?;

    let result = install_staged(
        client,
        root,
        &staging,
        &id,
        build,
        variant,
        cancel,
        on_progress,
    )
    .await;
    // Leftovers are harmless and are cleared on the next start
    let _ = remove_dir(&staging);
    result
}

#[allow(clippy::too_many_arguments)]
async fn install_staged(
    client: &reqwest::Client,
    root: &Path,
    staging: &Path,
    id: &str,
    build: u64,
    variant: &Variant,
    mut cancel: watch::Receiver<bool>,
    on_progress: impl Fn(InstallProgress),
) -> Result<InstalledBackend, BackendError> {
    let total_bytes = variant.assets.iter().map(|a| a.size).sum();
    let report = |phase, received_bytes| {
        on_progress(InstallProgress {
            variant: variant.backend.to_string(),
            phase,
            received_bytes,
            total_bytes,
        });
    };

    let mut received = 0;
    for asset in &variant.assets {
        let path = staging.join(&asset.name);
        let base = received;
        let mut last_report = None::<Instant>;
        let download = download(client, asset, &path, |bytes| {
            if last_report.is_none_or(|at| at.elapsed() >= PROGRESS_INTERVAL) {
                last_report = Some(Instant::now());
                report(InstallPhase::Downloading, base + bytes);
            }
        });
        tokio::select! {
            result = download => result?,
            _ = cancel.wait_for(|cancelled| *cancelled) => return Err(BackendError::Cancelled),
        }
        received += asset.size;
    }

    report(InstallPhase::Extracting, received);
    let files = staging.join("files");
    let archives: Vec<PathBuf> = variant
        .assets
        .iter()
        .map(|a| staging.join(&a.name))
        .collect();
    let target = files.clone();
    let server = tokio::task::spawn_blocking(move || unpack_all(&archives, &target))
        .await
        .map_err(io::Error::other)??;
    if *cancel.borrow() {
        return Err(BackendError::Cancelled);
    }

    report(InstallPhase::Validating, received);
    let devices = tokio::select! {
        result = validate(&server, build, variant) => result?,
        _ = cancel.wait_for(|cancelled| *cancelled) => return Err(BackendError::Cancelled),
    };

    let dir = root.join(id);
    let server_path = dir.join(server.strip_prefix(&files).map_err(io::Error::other)?);
    remove_dir(&dir)?;
    fs::rename(&files, &dir)?;
    Ok(InstalledBackend {
        id: id.to_owned(),
        build,
        variant: variant.backend.to_string(),
        dir,
        server_path,
        installed_at_unix: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs()),
        checksum_verified: variant.assets.iter().all(|a| a.sha256().is_some()),
        devices,
    })
}

async fn download(
    client: &reqwest::Client,
    asset: &Asset,
    path: &Path,
    mut on_bytes: impl FnMut(u64),
) -> Result<(), BackendError> {
    let mut response = get(client, &asset.url).await?;
    let mut file = BufWriter::new(tokio::fs::File::create(path).await?);
    let mut hasher = Sha256::new();
    let mut received = 0u64;
    while let Some(chunk) = response.chunk().await? {
        hasher.update(&chunk);
        file.write_all(&chunk).await?;
        received += chunk.len() as u64;
        on_bytes(received);
    }
    file.flush().await?;
    check_download(asset, received, &hasher.finalize())
}

fn check_download(asset: &Asset, received: u64, hash: &[u8]) -> Result<(), BackendError> {
    if received != asset.size {
        return Err(BackendError::Network(format!(
            "{}: received {received} of {} bytes",
            asset.name, asset.size
        )));
    }
    let actual: String = hash.iter().map(|byte| format!("{byte:02x}")).collect();
    match asset.sha256() {
        Some(expected) if !expected.eq_ignore_ascii_case(&actual) => {
            Err(BackendError::ChecksumMismatch(asset.name.clone()))
        }
        _ => Ok(()),
    }
}

// The first archive holds llama-server; the rest are libraries that must sit next to it
fn unpack_all(archives: &[PathBuf], files: &Path) -> Result<PathBuf, BackendError> {
    let mut server: Option<PathBuf> = None;
    for archive in archives {
        let name = archive
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let failed = |reason: String| BackendError::ExtractionFailed {
            name: name.clone(),
            reason,
        };
        let unpacked = archive.with_file_name("unpacked");
        remove_dir(&unpacked)?;
        unpack(archive, &unpacked).map_err(|e| failed(e.to_string()))?;
        // Free the disk space before handling the next, possibly large, archive
        fs::remove_file(archive)?;

        let content = skip_single_folder(unpacked.clone())?;
        match &server {
            None => {
                fs::rename(&content, files)?;
                let found = find_server(files)?
                    .ok_or_else(|| failed(format!("{BINARY_NAME} not found")))?;
                make_executable(&found)?;
                server = Some(found);
            }
            Some(server) => {
                let libraries = server.parent().unwrap_or(files);
                for entry in fs::read_dir(&content)? {
                    let entry = entry?;
                    fs::rename(entry.path(), libraries.join(entry.file_name()))?;
                }
            }
        }
        remove_dir(&unpacked)?;
    }
    server.ok_or_else(|| BackendError::NoMatchingAsset("an empty variant".into()))
}

// Both crates reject entries that would escape the target folder
fn unpack(archive: &Path, target: &Path) -> io::Result<()> {
    fs::create_dir_all(target)?;
    let file = BufReader::new(File::open(archive)?);
    if archive.extension().is_some_and(|e| e == "zip") {
        zip::ZipArchive::new(file)
            .and_then(|mut zip| zip.extract(target))
            .map_err(io::Error::other)
    } else {
        tar::Archive::new(GzDecoder::new(file)).unpack(target)
    }?;
    check_links(target, &target.canonicalize()?)
}

// Both crates write symlinks with any target; one pointing outside would later be followed
// when marking the server executable or moving libraries
fn check_links(dir: &Path, root: &Path) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let kind = entry.file_type()?;
        if kind.is_symlink() {
            let inside = path
                .canonicalize()
                .is_ok_and(|target| target.starts_with(root));
            if !inside {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!(
                        "link {} points outside the archive",
                        entry.file_name().display()
                    ),
                ));
            }
        } else if kind.is_dir() {
            check_links(&path, root)?;
        }
    }
    Ok(())
}

fn skip_single_folder(dir: PathBuf) -> io::Result<PathBuf> {
    let entries = fs::read_dir(&dir)?.collect::<io::Result<Vec<_>>>()?;
    match entries.as_slice() {
        [only] if only.file_type()?.is_dir() => Ok(only.path()),
        _ => Ok(dir),
    }
}

fn find_server(dir: &Path) -> io::Result<Option<PathBuf>> {
    let candidate = dir.join(BINARY_NAME);
    if candidate.is_file() {
        return Ok(Some(candidate));
    }
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if entry.file_type()?.is_dir()
            && let Some(found) = find_server(&entry.path())?
        {
            return Ok(Some(found));
        }
    }
    Ok(None)
}

#[cfg(unix)]
fn make_executable(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755))
}

#[cfg(not(unix))]
fn make_executable(_path: &Path) -> io::Result<()> {
    Ok(())
}

// Removes what interrupted installs of any build left behind
pub fn clear_staging(root: &Path) -> io::Result<()> {
    let entries = match fs::read_dir(root) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        entries => entries?,
    };
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name();
        if name.to_string_lossy().starts_with(STAGING_PREFIX) {
            remove_dir(&entry.path())?;
        }
    }
    Ok(())
}

async fn validate(
    server: &Path,
    build: u64,
    variant: &Variant,
) -> Result<Option<Vec<String>>, BackendError> {
    let (reported, _) = probe_version(server)
        .await
        .map_err(|e| BackendError::ValidationFailed(e.to_string()))?;
    if reported.is_some_and(|reported| reported != build) {
        return Err(BackendError::ValidationFailed(format!(
            "expected build {build}, got {reported:?}"
        )));
    }
    let devices = list_devices(server).await;
    // A GPU build without a device would silently run on the CPU
    if variant.backend.uses_gpu() && devices.as_ref().is_some_and(Vec::is_empty) {
        return Err(BackendError::ValidationFailed(format!(
            "the {} build found no usable device",
            variant.backend
        )));
    }
    Ok(devices)
}

pub fn remove_dir(path: &Path) -> io::Result<()> {
    match fs::remove_dir_all(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use flate2::Compression;
    use flate2::write::GzEncoder;

    use super::*;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("backend-{name}-{}", std::process::id()));
            remove_dir(&path).expect("clean");
            fs::create_dir_all(&path).expect("create");
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = remove_dir(&self.0);
        }
    }

    fn tar_gz(path: &Path, files: &[&str]) {
        let encoder = GzEncoder::new(File::create(path).expect("file"), Compression::fast());
        let mut tar = tar::Builder::new(encoder);
        for name in files {
            let mut header = tar::Header::new_gnu();
            header.set_size(1);
            header.set_mode(0o644);
            tar.append_data(&mut header, name, &b"x"[..]).expect("add");
        }
        tar.into_inner().and_then(GzEncoder::finish).expect("tar");
    }

    fn zip_file(path: &Path, files: &[&str]) {
        let mut zip = zip::ZipWriter::new(File::create(path).expect("file"));
        for name in files {
            zip.start_file(*name, zip::write::SimpleFileOptions::default())
                .expect("add");
            zip.write_all(b"x").expect("write");
        }
        zip.finish().expect("zip");
    }

    #[test]
    fn merges_runtime_libraries_next_to_the_server() {
        let temp = TempDir::new("merge");
        let main = temp.0.join("llama.tar.gz");
        let runtime = temp.0.join("cudart.tar.gz");
        tar_gz(
            &main,
            &[&format!("llama-b1/{BINARY_NAME}"), "llama-b1/libllama.so"],
        );
        tar_gz(&runtime, &["cudart-b1/libcudart.so.12"]);

        let files = temp.0.join("files");
        let server = unpack_all(&[main, runtime], &files).expect("unpack");
        assert_eq!(server, files.join(BINARY_NAME));
        assert!(files.join("libcudart.so.12").is_file());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&server)
                .expect("metadata")
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o755);
        }
    }

    #[test]
    fn clears_staging_folders_of_any_build() {
        let temp = TempDir::new("staging");
        assert!(clear_staging(&temp.0.join("missing")).is_ok());
        for name in [".staging-b1-cpu", ".staging-b2-vulkan", "b1-cpu"] {
            fs::create_dir_all(temp.0.join(name).join("files")).expect("create");
        }
        clear_staging(&temp.0).expect("clear");
        assert_eq!(entries(&temp.0), ["b1-cpu"]);
    }

    fn entries(dir: &Path) -> Vec<String> {
        fs::read_dir(dir)
            .expect("read")
            .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn unpacks_flat_zip_files() {
        let temp = TempDir::new("zip");
        let main = temp.0.join("llama.zip");
        zip_file(&main, &[BINARY_NAME, "llama.dll"]);
        let files = temp.0.join("files");
        assert_eq!(
            unpack_all(&[main], &files).expect("unpack"),
            files.join(BINARY_NAME)
        );
        assert!(files.join("llama.dll").is_file());
    }

    #[test]
    fn reports_corrupt_or_unexpected_archives() {
        let temp = TempDir::new("corrupt");
        let corrupt = temp.0.join("bad.tar.gz");
        fs::write(&corrupt, b"not an archive").expect("write");
        let no_server = temp.0.join("other.tar.gz");
        tar_gz(&no_server, &["a/readme", "a/license"]);
        for archive in [corrupt, no_server] {
            assert!(matches!(
                unpack_all(&[archive], &temp.0.join("files")),
                Err(BackendError::ExtractionFailed { .. })
            ));
        }
    }

    #[cfg(unix)]
    fn tar_with_link(path: &Path, link: &str, target: &str) {
        let encoder = GzEncoder::new(File::create(path).expect("file"), Compression::fast());
        let mut tar = tar::Builder::new(encoder);
        let mut header = tar::Header::new_gnu();
        header.set_size(1);
        header.set_mode(0o644);
        tar.append_data(&mut header, format!("b1/{BINARY_NAME}"), &b"x"[..])
            .expect("add");
        let mut header = tar::Header::new_gnu();
        header.set_entry_type(tar::EntryType::Symlink);
        header.set_size(0);
        tar.append_link(&mut header, format!("b1/{link}"), target)
            .expect("link");
        tar.into_inner().and_then(GzEncoder::finish).expect("tar");
    }

    #[cfg(unix)]
    #[test]
    fn refuses_links_that_leave_the_archive() {
        let temp = TempDir::new("links");
        let outside = temp.0.join("outside.txt");
        fs::write(&outside, b"keep").expect("write");
        let outside = outside.to_string_lossy().into_owned();
        for (i, target) in [
            outside.as_str(),
            "../../outside.txt",
            "/etc/passwd",
            "missing",
        ]
        .into_iter()
        .enumerate()
        {
            let archive = temp.0.join(format!("bad{i}.tar.gz"));
            tar_with_link(&archive, "libllama.so", target);
            assert!(
                matches!(
                    unpack_all(&[archive], &temp.0.join(format!("files{i}"))),
                    Err(BackendError::ExtractionFailed { .. })
                ),
                "{target}"
            );
        }

        // Versioned libraries link to their neighbours
        let archive = temp.0.join("good.tar.gz");
        tar_with_link(&archive, "libllama.so", BINARY_NAME);
        let files = temp.0.join("good");
        assert!(unpack_all(&[archive], &files).is_ok());
        assert!(files.join("libllama.so").is_symlink());
    }

    #[test]
    fn checks_size_and_digest() {
        let hash = Sha256::digest(b"abc");
        let mut asset = Asset {
            name: "a.zip".into(),
            size: 3,
            digest: Some(
                "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".into(),
            ),
            url: String::new(),
        };
        assert!(check_download(&asset, 3, &hash).is_ok());
        assert!(matches!(
            check_download(&asset, 2, &hash),
            Err(BackendError::Network(_))
        ));
        assert!(matches!(
            check_download(&asset, 3, &Sha256::digest(b"abd")),
            Err(BackendError::ChecksumMismatch(_))
        ));
        asset.digest = None;
        assert!(check_download(&asset, 3, &hash).is_ok());
    }
}
