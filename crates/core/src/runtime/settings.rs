use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use serde::{Deserialize, Serialize};

use super::error::RuntimeError;
use crate::paths::AppPaths;

const SETTINGS_FILE: &str = "settings.json";
// Loading a large model from a slow HDD can take minutes
const DEFAULT_HEALTH_TIMEOUT_SECS: u64 = 600;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RuntimeSettings {
    pub llama_server_path: Option<PathBuf>,
    pub health_timeout_secs: u64,
    pub local_api: LocalApiSettings,
}

pub const DEFAULT_API_PORT: u16 = 8765;

// The app's local API always listens on 127.0.0.1
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LocalApiSettings {
    pub enabled: bool,
    pub port: u16,
    pub api_key: Option<String>,
}

impl Default for LocalApiSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            port: DEFAULT_API_PORT,
            api_key: None,
        }
    }
}

impl Default for RuntimeSettings {
    fn default() -> Self {
        Self {
            llama_server_path: None,
            health_timeout_secs: DEFAULT_HEALTH_TIMEOUT_SECS,
            local_api: LocalApiSettings::default(),
        }
    }
}

impl RuntimeSettings {
    // A missing or unreadable file falls back to defaults so the app always starts
    pub fn load(config_dir: &Path) -> Self {
        fs::read_to_string(config_dir.join(SETTINGS_FILE))
            .ok()
            .and_then(|content| serde_json::from_str(&content).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, config_dir: &Path) -> Result<(), RuntimeError> {
        fs::create_dir_all(config_dir)?;
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| RuntimeError::Settings(e.to_string()))?;
        fs::write(config_dir.join(SETTINGS_FILE), json)?;
        Ok(())
    }
}

pub struct SettingsState {
    config_dir: PathBuf,
    settings: Mutex<RuntimeSettings>,
}

impl SettingsState {
    pub fn load(paths: &AppPaths) -> Self {
        Self {
            settings: Mutex::new(RuntimeSettings::load(&paths.config)),
            config_dir: paths.config.clone(),
        }
    }

    pub fn current(&self) -> Result<RuntimeSettings, RuntimeError> {
        self.lock().map(|s| s.clone())
    }

    pub fn set_llama_server_path(&self, path: Option<PathBuf>) -> Result<(), RuntimeError> {
        self.update(|settings| settings.llama_server_path = path)
    }

    pub fn set_local_api(&self, local_api: LocalApiSettings) -> Result<(), RuntimeError> {
        self.update(|settings| settings.local_api = local_api)
    }

    fn update(&self, change: impl FnOnce(&mut RuntimeSettings)) -> Result<(), RuntimeError> {
        let updated = {
            let mut current = self.lock()?;
            change(&mut current);
            current.clone()
        };
        updated.save(&self.config_dir)
    }

    fn lock(&self) -> Result<MutexGuard<'_, RuntimeSettings>, RuntimeError> {
        self.settings
            .lock()
            .map_err(|e| RuntimeError::Settings(e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_missing_fields_with_defaults() {
        let settings: RuntimeSettings =
            serde_json::from_str(r#"{"llamaServerPath":"/opt/llama-server"}"#).expect("json");
        assert_eq!(
            settings.llama_server_path,
            Some(PathBuf::from("/opt/llama-server"))
        );
        assert_eq!(settings.health_timeout_secs, DEFAULT_HEALTH_TIMEOUT_SECS);
    }
}
