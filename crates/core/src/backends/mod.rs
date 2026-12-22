mod choice;
mod error;
mod install;
#[cfg(all(test, unix))]
mod install_tests;
mod registry;
mod release;
mod variant;

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;
use tokio::sync::watch;

use crate::events::{Event, EventHandler};
use crate::hardware::HardwareInfo;
use crate::paths::AppPaths;
use crate::runtime::RuntimeManager;

pub use choice::suggested_gpu_variant;
pub use error::BackendError;
pub use install::{InstallPhase, InstallProgress};
pub use registry::{InstalledBackend, Registry};

use choice::ChoiceReason;
use release::Release;
use variant::{Platform, Variant};

const USER_AGENT: &str = "llama-backend-manager";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const READ_TIMEOUT: Duration = Duration::from_secs(60);
// GitHub allows 60 anonymous API requests per hour
const RELEASE_CACHE_TTL: Duration = Duration::from_secs(600);

pub struct BackendsState {
    config_dir: PathBuf,
    root: PathBuf,
    events: EventHandler,
    client: reqwest::Client,
    registry: Mutex<Registry>,
    release: tokio::sync::Mutex<Option<(Instant, Release)>>,
    installing: Mutex<Option<watch::Sender<bool>>>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Catalog {
    build: u64,
    published_at: Option<String>,
    recommended: String,
    reason: ChoiceReason,
    variants: Vec<VariantInfo>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VariantInfo {
    id: String,
    size_bytes: u64,
    has_checksum: bool,
    needs_vendor_runtime: bool,
}

impl From<&Variant> for VariantInfo {
    fn from(variant: &Variant) -> Self {
        Self {
            id: variant.backend.to_string(),
            size_bytes: variant.assets.iter().map(|a| a.size).sum(),
            has_checksum: variant.assets.iter().all(|a| a.sha256().is_some()),
            needs_vendor_runtime: variant.backend.needs_vendor_runtime(),
        }
    }
}

// Frees the install slot even if the install future is dropped
struct InstallSlot<'a>(&'a BackendsState);

impl Drop for InstallSlot<'_> {
    fn drop(&mut self) {
        if let Ok(mut installing) = self.0.installing.lock() {
            *installing = None;
        }
    }
}

impl BackendsState {
    pub fn load(paths: &AppPaths, events: EventHandler) -> Result<Self, BackendError> {
        Ok(Self {
            registry: Mutex::new(Registry::load(&paths.config)),
            config_dir: paths.config.clone(),
            root: paths.backends(),
            events,
            client: reqwest::Client::builder()
                .user_agent(USER_AGENT)
                .connect_timeout(CONNECT_TIMEOUT)
                .read_timeout(READ_TIMEOUT)
                .https_only(true)
                .build()?,
            release: tokio::sync::Mutex::new(None),
            installing: Mutex::new(None),
        })
    }

    pub fn active(&self) -> Option<InstalledBackend> {
        self.registry.lock().ok()?.active().cloned()
    }

    pub fn active_server(&self) -> Option<PathBuf> {
        self.active().map(|b| b.server_path)
    }

    pub fn registry(&self) -> Result<Registry, BackendError> {
        self.registry.lock().map(|r| r.clone()).map_err(poisoned)
    }

    // Saves first, so memory never claims something the disk does not have
    fn update_registry(
        &self,
        change: impl FnOnce(&mut Registry) -> Result<(), BackendError>,
    ) -> Result<Registry, BackendError> {
        let mut registry = self.registry.lock().map_err(poisoned)?;
        let mut updated = registry.clone();
        change(&mut updated)?;
        updated.save(&self.config_dir)?;
        *registry = updated.clone();
        Ok(updated)
    }

    async fn latest_release(&self, refresh: bool) -> Result<Release, BackendError> {
        let mut cached = self.release.lock().await;
        if let Some((fetched, release)) = cached.as_ref()
            && !refresh
            && fetched.elapsed() < RELEASE_CACHE_TTL
        {
            return Ok(release.clone());
        }
        let release = release::fetch_latest(&self.client).await?;
        *cached = Some((Instant::now(), release.clone()));
        Ok(release)
    }

    fn claim_install(&self) -> Result<(InstallSlot<'_>, watch::Receiver<bool>), BackendError> {
        let mut installing = self.installing.lock().map_err(poisoned)?;
        if installing.is_some() {
            return Err(BackendError::Busy);
        }
        let (sender, receiver) = watch::channel(false);
        *installing = Some(sender);
        Ok((InstallSlot(self), receiver))
    }

    pub fn clear_interrupted_installs(&self) {
        // Leftovers only waste space, so a failure is not worth reporting
        let _ = install::clear_staging(&self.root);
    }

    pub async fn catalog(&self, refresh: bool) -> Result<Catalog, BackendError> {
        let release = self.latest_release(refresh).await?;
        let (build, variants) = platform_variants(&release)?;
        let hardware = tokio::task::spawn_blocking(HardwareInfo::collect)
            .await
            .map_err(std::io::Error::other)?;
        let (recommended, reason) = choice::choose(&variants, &hardware.gpus)
            .ok_or_else(|| BackendError::NoMatchingAsset("this machine".into()))?;

        let mut compatible: Vec<&Variant> = variants
            .iter()
            .filter(|v| choice::is_compatible(&v.backend, &hardware.gpus))
            .collect();
        choice::sort_by_relevance(&mut compatible, &recommended.backend);

        Ok(Catalog {
            build,
            published_at: release.published_at.clone(),
            recommended: recommended.backend.to_string(),
            reason,
            variants: compatible.into_iter().map(VariantInfo::from).collect(),
        })
    }

    // Without `activate` the backend in use stays the same
    // A build without a published checksum installs only when `allow_unverified` says the user
    // accepted that it cannot be verified
    pub async fn install(
        &self,
        variant: String,
        activate: bool,
        allow_unverified: bool,
    ) -> Result<Registry, BackendError> {
        let (_slot, mut cancel) = self.claim_install()?;
        let release = tokio::select! {
            release = self.latest_release(false) => release?,
            _ = cancel.wait_for(|cancelled| *cancelled) => return Err(BackendError::Cancelled),
        };
        let (build, variants) = platform_variants(&release)?;
        let selected = variants
            .iter()
            .find(|v| v.backend.to_string() == variant)
            .ok_or(BackendError::NoMatchingAsset(variant))?;
        let verifiable = selected.assets.iter().all(|a| a.sha256().is_some());
        if !verifiable && !allow_unverified {
            return Err(BackendError::Unverified(selected.backend.to_string()));
        }

        let id = format!("b{build}-{}", selected.backend);
        let already_installed = self
            .registry()?
            .get(&id)
            .is_some_and(|b| b.server_path.is_file());
        if already_installed {
            return if activate {
                self.set_active(&id)
            } else {
                self.registry()
            };
        }

        let installed = install::install(
            &self.client,
            &self.root,
            build,
            selected,
            cancel,
            |progress| (self.events)(Event::InstallProgress(&progress)),
        )
        .await?;
        self.update_registry(|registry| {
            registry.add(installed);
            if activate {
                registry.set_active(&id)?;
            }
            Ok(())
        })
    }

    pub fn cancel_install(&self) {
        if let Ok(installing) = self.installing.lock()
            && let Some(sender) = installing.as_ref()
        {
            sender.send_replace(true);
        }
    }

    pub fn set_active(&self, id: &str) -> Result<Registry, BackendError> {
        self.update_registry(|registry| registry.set_active(id))
    }

    pub async fn uninstall(
        &self,
        id: &str,
        runtime: &RuntimeManager,
    ) -> Result<Registry, BackendError> {
        // Held until the end, so installs and uninstalls never overlap
        let _slot = self.claim_install()?;
        let backend = self
            .registry()?
            .get(id)
            .cloned()
            .ok_or_else(|| BackendError::NotInstalled(id.into()))?;
        if let Some(running) = runtime.running_backend().await
            && running.starts_with(&backend.dir)
        {
            return Err(BackendError::InUse);
        }
        // The registry is a plain file: only ever delete folders the app created
        if is_managed_dir(&self.root, &backend.dir) {
            install::remove_dir(&backend.dir)?;
        }
        self.update_registry(|registry| {
            registry.remove(id);
            Ok(())
        })
    }
}

fn poisoned<T>(err: std::sync::PoisonError<T>) -> BackendError {
    std::io::Error::other(err.to_string()).into()
}

fn platform_variants(release: &Release) -> Result<(u64, Vec<Variant>), BackendError> {
    let unsupported = || {
        BackendError::NoMatchingAsset(format!(
            "{} {}",
            std::env::consts::OS,
            std::env::consts::ARCH
        ))
    };
    let platform = Platform::current().ok_or_else(unsupported)?;
    let build = release.build().ok_or_else(unsupported)?;
    Ok((build, variant::variants_for(release, platform)))
}

fn is_managed_dir(root: &Path, dir: &Path) -> bool {
    dir.parent() == Some(root) && dir.file_name().is_some()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    fn state() -> BackendsState {
        BackendsState {
            config_dir: PathBuf::new(),
            root: PathBuf::new(),
            events: Arc::new(|_| {}),
            client: reqwest::Client::new(),
            registry: Mutex::default(),
            release: tokio::sync::Mutex::new(None),
            installing: Mutex::new(None),
        }
    }

    #[test]
    fn only_one_install_or_uninstall_runs_at_a_time() {
        let state = state();
        let slot = state.claim_install().expect("free slot");
        assert!(matches!(state.claim_install(), Err(BackendError::Busy)));
        drop(slot);
        assert!(state.claim_install().is_ok());
    }

    #[tokio::test]
    async fn refuses_unverifiable_builds_unless_confirmed() {
        let mut release = super::release::fixtures::binaries_release();
        for asset in &mut release.assets {
            asset.digest = None;
            // Never reached: the check comes before any download
            asset.url = "http://127.0.0.1:9/unreachable".into();
        }
        let Ok((_, variants)) = platform_variants(&release) else {
            return;
        };
        let Some(variant) = variants.first() else {
            return;
        };
        let state = state();
        *state.release.lock().await = Some((Instant::now(), release.clone()));
        let name = variant.backend.to_string();

        let refused = state.install(name.clone(), false, false).await;
        assert!(
            matches!(refused, Err(BackendError::Unverified(_))),
            "{refused:?}"
        );
        // Confirmed, it goes on to the download, which fails here
        let confirmed = state.install(name, false, true).await;
        assert!(
            matches!(confirmed, Err(BackendError::Network(_))),
            "{confirmed:?}"
        );
    }

    #[test]
    fn only_direct_children_of_the_root_are_managed() {
        let root = Path::new("/data/backends");
        assert!(is_managed_dir(root, Path::new("/data/backends/b1-cpu")));
        for dir in ["/data/backends", "/data", "/home/user", "/data/backends/.."] {
            assert!(!is_managed_dir(root, Path::new(dir)), "{dir}");
        }
    }
}
