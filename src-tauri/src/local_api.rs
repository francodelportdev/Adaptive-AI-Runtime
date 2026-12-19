use std::sync::Arc;

use adaptive_runtime_core::Engine;
use adaptive_runtime_core::runtime::RuntimeError;
use adaptive_runtime_server::{LocalApiSettings, LocalServer, ServerConfig, ServerError};
use serde::Serialize;
use tokio::sync::Mutex;

#[derive(Debug, Clone, Serialize)]
pub struct LocalApiError {
    kind: &'static str,
    message: String,
}

impl From<ServerError> for LocalApiError {
    fn from(error: ServerError) -> Self {
        Self {
            kind: error.kind(),
            message: error.to_string(),
        }
    }
}

impl From<RuntimeError> for LocalApiError {
    fn from(error: RuntimeError) -> Self {
        Self {
            kind: if matches!(error, RuntimeError::Keyring(_)) {
                "keyring"
            } else {
                "settings"
            },
            message: error.to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalApiStatus {
    settings: LocalApiSettings,
    // Set while the server listens
    base_url: Option<String>,
    // Why the last start failed
    error: Option<LocalApiError>,
}

struct Running {
    server: Option<LocalServer>,
    error: Option<LocalApiError>,
}

// The app's local API: the same server as the CLI, always on 127.0.0.1
pub struct LocalApi {
    engine: Arc<Engine>,
    running: Mutex<Running>,
}

impl LocalApi {
    pub fn new(engine: Arc<Engine>) -> Self {
        Self {
            engine,
            running: Mutex::new(Running {
                server: None,
                error: None,
            }),
        }
    }

    pub async fn status(&self) -> Result<LocalApiStatus, LocalApiError> {
        let running = self.running.lock().await;
        Ok(LocalApiStatus {
            settings: self.engine.local_api_settings().await?,
            base_url: running.server.as_ref().map(LocalServer::base_url),
            error: running.error.clone(),
        })
    }

    // Saves the settings, then restarts the server so they take effect
    pub async fn apply(&self, settings: LocalApiSettings) -> Result<LocalApiStatus, LocalApiError> {
        self.engine.set_local_api_settings(settings).await?;
        self.restart().await;
        self.status().await
    }

    pub async fn restart(&self) {
        let mut running = self.running.lock().await;
        if let Some(server) = running.server.take() {
            server.stop().await;
        }
        running.error = None;
        // A key that cannot reach the keyring must not leave the API running without it
        if let Err(error) = self.engine.migrate_api_key().await {
            running.error = Some(error.into());
            return;
        }
        let settings = match self.engine.local_api_settings().await {
            Ok(settings) => settings,
            Err(error) => {
                running.error = Some(error.into());
                return;
            }
        };
        if !settings.enabled {
            return;
        }
        let config = ServerConfig {
            port: settings.port,
            api_key: settings.api_key,
            ..ServerConfig::default()
        };
        match LocalServer::start(Arc::clone(&self.engine), config).await {
            Ok(server) => running.server = Some(server),
            Err(error) => running.error = Some(error.into()),
        }
    }

    pub async fn stop(&self) {
        if let Some(server) = self.running.lock().await.server.take() {
            server.stop().await;
        }
    }
}
