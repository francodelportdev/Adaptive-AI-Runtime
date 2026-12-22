use crate::paths::APP_IDENTIFIER;

// Where a secret lives, such as the local API key. Errors are messages for the user
pub trait SecretStore: Send + Sync {
    fn get(&self) -> Result<Option<String>, String>;
    fn set(&self, secret: &str) -> Result<(), String>;
    fn delete(&self) -> Result<(), String>;
}

// One entry in the OS keyring: Secret Service on Linux, Credential Manager on Windows,
// Keychain on macOS
pub struct Keyring {
    entry: &'static str,
}

impl Keyring {
    pub const LOCAL_API_KEY: Self = Self {
        entry: "local-api-key",
    };
    pub const HF_TOKEN: Self = Self {
        entry: "huggingface-token",
    };

    fn entry(&self) -> Result<keyring::Entry, String> {
        keyring::Entry::new(APP_IDENTIFIER, self.entry).map_err(|e| e.to_string())
    }
}

impl SecretStore for Keyring {
    fn get(&self) -> Result<Option<String>, String> {
        match self.entry()?.get_password() {
            Ok(secret) => Ok(Some(secret)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(error.to_string()),
        }
    }

    fn set(&self, secret: &str) -> Result<(), String> {
        self.entry()?
            .set_password(secret)
            .map_err(|e| e.to_string())
    }

    fn delete(&self) -> Result<(), String> {
        match self.entry()?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(error) => Err(error.to_string()),
        }
    }
}
