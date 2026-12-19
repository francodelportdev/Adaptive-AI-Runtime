use crate::paths::APP_IDENTIFIER;

const API_KEY_ENTRY: &str = "local-api-key";

// Where the local API key lives. Errors are messages for the user
pub trait SecretStore: Send + Sync {
    fn get(&self) -> Result<Option<String>, String>;
    fn set(&self, secret: &str) -> Result<(), String>;
    fn delete(&self) -> Result<(), String>;
}

// Secret Service on Linux, Credential Manager on Windows, Keychain on macOS
pub struct Keyring;

impl Keyring {
    fn entry() -> Result<keyring::Entry, String> {
        keyring::Entry::new(APP_IDENTIFIER, API_KEY_ENTRY).map_err(|e| e.to_string())
    }
}

impl SecretStore for Keyring {
    fn get(&self) -> Result<Option<String>, String> {
        match Self::entry()?.get_password() {
            Ok(secret) => Ok(Some(secret)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(error.to_string()),
        }
    }

    fn set(&self, secret: &str) -> Result<(), String> {
        Self::entry()?
            .set_password(secret)
            .map_err(|e| e.to_string())
    }

    fn delete(&self) -> Result<(), String> {
        match Self::entry()?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(error) => Err(error.to_string()),
        }
    }
}
