use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::error::BackendError;
use crate::benchmark::BackendKey;

const REGISTRY_FILE: &str = "backends.json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledBackend {
    pub id: String,
    pub build: u64,
    pub variant: String,
    pub dir: PathBuf,
    pub server_path: PathBuf,
    pub installed_at_unix: u64,
    // False when the release gave no digest for some file
    pub checksum_verified: bool,
    // None when the build does not support --list-devices
    pub devices: Option<Vec<String>>,
}

impl InstalledBackend {
    pub fn key(&self) -> BackendKey {
        BackendKey::Managed {
            build: self.build,
            variant: self.variant.clone(),
        }
    }

    // Builds that cannot list devices are trusted to match their variant
    pub fn supports_gpu(&self) -> bool {
        self.variant != "cpu" && self.devices.as_ref().is_none_or(|d| !d.is_empty())
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Registry {
    pub active: Option<String>,
    // Last active backend, kept for rollback
    pub previous: Option<String>,
    pub installed: Vec<InstalledBackend>,
}

impl Registry {
    // An unreadable registry starts empty: backends can always be installed again
    pub fn load(config_dir: &Path) -> Self {
        fs::read_to_string(config_dir.join(REGISTRY_FILE))
            .ok()
            .and_then(|content| serde_json::from_str(&content).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, config_dir: &Path) -> Result<(), BackendError> {
        fs::create_dir_all(config_dir)?;
        let json = serde_json::to_string_pretty(self).map_err(std::io::Error::from)?;
        let temporary = config_dir.join(format!("{REGISTRY_FILE}.tmp"));
        fs::write(&temporary, json)?;
        fs::rename(temporary, config_dir.join(REGISTRY_FILE))?;
        Ok(())
    }

    pub fn get(&self, id: &str) -> Option<&InstalledBackend> {
        self.installed.iter().find(|b| b.id == id)
    }

    pub fn active(&self) -> Option<&InstalledBackend> {
        self.get(self.active.as_deref()?)
    }

    pub fn add(&mut self, backend: InstalledBackend) {
        self.installed.retain(|b| b.id != backend.id);
        self.installed.push(backend);
    }

    pub fn set_active(&mut self, id: &str) -> Result<(), BackendError> {
        if self.get(id).is_none() {
            return Err(BackendError::NotInstalled(id.into()));
        }
        if self.active.as_deref() != Some(id) {
            self.previous = self.active.replace(id.into());
        }
        Ok(())
    }

    // Removing the active backend rolls back to the previous one
    pub fn remove(&mut self, id: &str) {
        self.installed.retain(|b| b.id != id);
        if self.previous.as_deref() == Some(id) {
            self.previous = None;
        }
        if self.active.as_deref() == Some(id) {
            self.active = self.previous.take();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn registry(ids: &[&str]) -> Registry {
        let mut registry = Registry::default();
        for id in ids {
            registry.add(InstalledBackend {
                id: (*id).into(),
                build: 1,
                variant: "cpu".into(),
                dir: PathBuf::from(id),
                server_path: PathBuf::from(id).join("llama-server"),
                installed_at_unix: 0,
                checksum_verified: true,
                devices: None,
            });
            registry.set_active(id).expect("installed");
        }
        registry
    }

    #[test]
    fn keeps_previous_backend_for_rollback() {
        let mut registry = registry(&["a", "b"]);
        assert_eq!(registry.previous.as_deref(), Some("a"));

        registry.set_active("b").expect("installed");
        assert_eq!(registry.previous.as_deref(), Some("a"));

        registry.set_active("a").expect("installed");
        assert_eq!(registry.active.as_deref(), Some("a"));
        assert_eq!(registry.previous.as_deref(), Some("b"));
    }

    #[test]
    fn removing_the_active_backend_rolls_back() {
        let mut registry = registry(&["a", "b"]);
        registry.remove("b");
        assert_eq!(registry.active.as_deref(), Some("a"));
        assert_eq!(registry.previous, None);
        registry.remove("a");
        assert_eq!(registry, Registry::default());
    }

    #[test]
    fn gpu_support_follows_variant_and_devices() {
        let supports = |variant: &str, devices: Option<Vec<String>>| {
            InstalledBackend {
                variant: variant.into(),
                devices,
                ..registry(&["a"]).installed.remove(0)
            }
            .supports_gpu()
        };
        assert!(!supports("cpu", None));
        assert!(!supports("openvino-2026.5", Some(vec![])));
        assert!(supports("cuda-12.8", None));
        assert!(supports("vulkan", Some(vec!["Vulkan0: GPU".into()])));
    }

    #[test]
    fn rejects_activating_an_unknown_backend() {
        assert!(matches!(
            registry(&["a"]).set_active("x"),
            Err(BackendError::NotInstalled(_))
        ));
    }
}
