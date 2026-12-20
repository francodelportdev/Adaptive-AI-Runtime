use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use serde::{Deserialize, Serialize};

use super::error::RuntimeError;
use super::secrets::SecretStore;
use crate::hf::QuantPriority;
use crate::paths::AppPaths;

const SETTINGS_FILE: &str = "settings.json";
// Loading a large model from a slow HDD can take minutes
const DEFAULT_HEALTH_TIMEOUT_SECS: u64 = 600;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RuntimeSettings {
    pub llama_server_path: Option<PathBuf>,
    pub health_timeout_secs: u64,
    pub local_api: LocalApiConfig,
    // The token itself lives in the OS keyring
    pub has_hf_token: bool,
    // Which quant to recommend when browsing Hugging Face
    pub quant_priority: QuantPriority,
}

pub const DEFAULT_API_PORT: u16 = 8765;

// The app's local API always listens on 127.0.0.1
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalApiSettings {
    pub enabled: bool,
    pub port: u16,
    pub api_key: Option<String>,
}

// What settings.json holds: the key itself lives in the OS keyring
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LocalApiConfig {
    pub enabled: bool,
    pub port: u16,
    // Lets a machine without a keyring run the API without a key
    pub has_api_key: bool,
    // Written by older versions; read once to move it into the keyring, never written
    #[serde(rename = "apiKey", skip_serializing)]
    pub legacy_api_key: Option<String>,
}

impl Default for LocalApiConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            port: DEFAULT_API_PORT,
            has_api_key: false,
            legacy_api_key: None,
        }
    }
}

impl Default for RuntimeSettings {
    fn default() -> Self {
        Self {
            llama_server_path: None,
            health_timeout_secs: DEFAULT_HEALTH_TIMEOUT_SECS,
            local_api: LocalApiConfig::default(),
            has_hf_token: false,
            quant_priority: QuantPriority::default(),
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

    pub fn local_api(&self, secrets: &dyn SecretStore) -> Result<LocalApiSettings, RuntimeError> {
        let config = self.current()?.local_api;
        let api_key = match config.legacy_api_key {
            // Not migrated yet, e.g. because the keyring was unavailable
            Some(key) => Some(key),
            None if config.has_api_key => secrets.get().map_err(RuntimeError::Keyring)?,
            None => None,
        };
        Ok(LocalApiSettings {
            enabled: config.enabled,
            port: config.port,
            api_key,
        })
    }

    // Stores the key first, so a keyring failure leaves the old settings in place
    pub fn set_local_api(
        &self,
        local_api: LocalApiSettings,
        secrets: &dyn SecretStore,
    ) -> Result<(), RuntimeError> {
        let key = local_api.api_key.filter(|key| !key.trim().is_empty());
        let had_key = self.current()?.local_api.has_api_key;
        match &key {
            Some(key) => secrets.set(key).map_err(RuntimeError::Keyring)?,
            None if had_key => secrets.delete().map_err(RuntimeError::Keyring)?,
            None => {}
        }
        self.update(|settings| {
            settings.local_api = LocalApiConfig {
                enabled: local_api.enabled,
                port: local_api.port,
                has_api_key: key.is_some(),
                legacy_api_key: None,
            };
        })
    }

    // Moves a key written in plain text by an older version into the keyring.
    // On failure the file stays as it was, and the error says why
    pub fn migrate_api_key(&self, secrets: &dyn SecretStore) -> Result<(), RuntimeError> {
        let Some(key) = self.current()?.local_api.legacy_api_key else {
            return Ok(());
        };
        if key.trim().is_empty() {
            return self.update(|settings| settings.local_api.legacy_api_key = None);
        }
        secrets.set(&key).map_err(RuntimeError::Keyring)?;
        self.update(|settings| {
            settings.local_api.legacy_api_key = None;
            settings.local_api.has_api_key = true;
        })
    }

    pub fn set_quant_priority(&self, priority: QuantPriority) -> Result<(), RuntimeError> {
        self.update(|settings| settings.quant_priority = priority)
    }

    pub fn hf_token(&self, secrets: &dyn SecretStore) -> Result<Option<String>, RuntimeError> {
        if !self.current()?.has_hf_token {
            return Ok(None);
        }
        secrets.get().map_err(RuntimeError::Keyring)
    }

    // An empty token removes it
    pub fn set_hf_token(
        &self,
        token: Option<String>,
        secrets: &dyn SecretStore,
    ) -> Result<(), RuntimeError> {
        let token = token.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty());
        match &token {
            Some(token) => secrets.set(token).map_err(RuntimeError::Keyring)?,
            None => secrets.delete().map_err(RuntimeError::Keyring)?,
        }
        self.update(|settings| settings.has_hf_token = token.is_some())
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
    use std::sync::Mutex;

    use super::*;

    #[derive(Default)]
    struct MemoryStore {
        secret: Mutex<Option<String>>,
        broken: bool,
    }

    impl MemoryStore {
        fn broken() -> Self {
            Self {
                broken: true,
                ..Self::default()
            }
        }

        fn check(&self) -> Result<(), String> {
            if self.broken {
                Err("no keyring".into())
            } else {
                Ok(())
            }
        }

        fn secret(&self) -> Option<String> {
            self.secret.lock().expect("lock").clone()
        }
    }

    impl SecretStore for MemoryStore {
        fn get(&self) -> Result<Option<String>, String> {
            self.check()?;
            Ok(self.secret())
        }

        fn set(&self, secret: &str) -> Result<(), String> {
            self.check()?;
            *self.secret.lock().expect("lock") = Some(secret.into());
            Ok(())
        }

        fn delete(&self) -> Result<(), String> {
            self.check()?;
            *self.secret.lock().expect("lock") = None;
            Ok(())
        }
    }

    fn state(name: &str, file: &str) -> (SettingsState, PathBuf) {
        let dir = std::env::temp_dir().join(format!("settings-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("dir");
        fs::write(dir.join(SETTINGS_FILE), file).expect("write");
        let paths = AppPaths {
            config: dir.clone(),
            data: dir.clone(),
            local_data: dir.clone(),
        };
        (SettingsState::load(&paths), dir)
    }

    fn file(dir: &Path) -> String {
        fs::read_to_string(dir.join(SETTINGS_FILE)).expect("read")
    }

    const OLD_FILE: &str = r#"{"localApi":{"enabled":true,"port":9000,"apiKey":"sk-old"}}"#;

    #[test]
    fn moves_a_plain_text_key_into_the_keyring() {
        let (state, dir) = state("migrate", OLD_FILE);
        let store = MemoryStore::default();
        state.migrate_api_key(&store).expect("migrate");
        assert_eq!(store.secret().as_deref(), Some("sk-old"));
        assert!(!file(&dir).contains("sk-old"));
        assert!(file(&dir).contains(r#""hasApiKey": true"#));

        // Survives a restart of the app
        let restarted = SettingsState::load(&AppPaths {
            config: dir.clone(),
            data: dir.clone(),
            local_data: dir.clone(),
        });
        let settings = restarted.local_api(&store).expect("settings");
        assert_eq!(settings.api_key.as_deref(), Some("sk-old"));
        assert_eq!(settings.port, 9000);
        fs::remove_dir_all(dir).expect("clean");
    }

    #[test]
    fn never_drops_the_key_when_the_keyring_fails() {
        let (state, dir) = state("broken", OLD_FILE);
        let store = MemoryStore::broken();
        let error = state.migrate_api_key(&store).expect_err("no keyring");
        assert_eq!(error.kind(), "keyring");
        // Left as it was, so the key is not lost and the user can retry
        assert!(file(&dir).contains("sk-old"));

        let new_key = LocalApiSettings {
            enabled: true,
            port: 9000,
            api_key: Some("sk-new".into()),
        };
        assert!(state.set_local_api(new_key, &store).is_err());
        assert!(!file(&dir).contains("sk-new"));
        fs::remove_dir_all(dir).expect("clean");
    }

    #[test]
    fn works_without_a_keyring_when_no_key_is_set() {
        let (state, dir) = state("no-key", "{}");
        let store = MemoryStore::broken();
        let settings = LocalApiSettings {
            enabled: true,
            port: 8765,
            api_key: None,
        };
        state.set_local_api(settings.clone(), &store).expect("save");
        assert_eq!(state.local_api(&store).expect("read"), settings);
        fs::remove_dir_all(dir).expect("clean");
    }

    #[test]
    fn removes_the_key_from_the_keyring() {
        let (state, dir) = state("remove", "{}");
        let store = MemoryStore::default();
        let mut settings = LocalApiSettings {
            enabled: true,
            port: 8765,
            api_key: Some("sk-1".into()),
        };
        state.set_local_api(settings.clone(), &store).expect("save");
        assert!(!file(&dir).contains("sk-1"));
        assert_eq!(store.secret().as_deref(), Some("sk-1"));
        settings.api_key = Some("  ".into());
        state.set_local_api(settings, &store).expect("clear");
        assert_eq!(store.secret(), None);
        assert_eq!(state.local_api(&store).expect("read").api_key, None);
        fs::remove_dir_all(dir).expect("clean");
    }

    #[test]
    fn keeps_the_hf_token_out_of_the_file() {
        let (state, dir) = state("hf-token", "{}");
        let store = MemoryStore::default();
        assert_eq!(state.hf_token(&store).expect("read"), None);
        state
            .set_hf_token(Some(" hf_secret ".into()), &store)
            .expect("save");
        assert!(!file(&dir).contains("hf_secret"));
        assert!(file(&dir).contains("\"hasHfToken\": true"));
        assert_eq!(
            state.hf_token(&store).expect("read").as_deref(),
            Some("hf_secret")
        );
        state.set_hf_token(None, &store).expect("clear");
        assert_eq!(store.secret(), None);
        assert_eq!(state.hf_token(&store).expect("read"), None);
        assert!(
            state
                .set_hf_token(Some("x".into()), &MemoryStore::broken())
                .is_err()
        );
        assert!(!state.current().expect("settings").has_hf_token);
        fs::remove_dir_all(dir).expect("clean");
    }

    #[test]
    fn saves_the_quant_priority() {
        let (state, dir) = state("priority", "{}");
        assert_eq!(
            state.current().expect("settings").quant_priority,
            QuantPriority::Balanced
        );
        state
            .set_quant_priority(QuantPriority::Context)
            .expect("save");
        assert!(file(&dir).contains("\"quantPriority\": \"context\""));
        let paths = AppPaths {
            config: dir.clone(),
            data: dir.clone(),
            local_data: dir.clone(),
        };
        let reloaded = SettingsState::load(&paths);
        assert_eq!(
            reloaded.current().expect("settings").quant_priority,
            QuantPriority::Context
        );
        fs::remove_dir_all(dir).expect("clean");
    }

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
