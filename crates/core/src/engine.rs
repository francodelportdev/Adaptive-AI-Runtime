use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::backends::{BackendError, BackendsState, Catalog, Registry};
use crate::events::EventHandler;
use crate::paths::AppPaths;
use crate::recommender::{Plan, PlanStatus, ProfileCache, RecommendError, build_plan};
use crate::runtime::{
    BackendInfo, ChatEvent, ChatMessage, DeviceCache, LaunchConfig, LogLine, RuntimeError,
    RuntimeManager, RuntimeStatus, SettingsState, locate, stream_chat, unmanaged_path,
};

// Everything a frontend needs. Async methods must run inside a tokio runtime
pub struct Engine {
    settings: SettingsState,
    backends: BackendsState,
    runtime: RuntimeManager,
    profiles: ProfileCache,
    devices: DeviceCache,
}

impl Engine {
    // `tokio` is the runtime that reaps llama-server
    pub fn new(
        paths: &AppPaths,
        events: EventHandler,
        tokio: tokio::runtime::Handle,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        Ok(Self {
            settings: SettingsState::load(paths),
            backends: BackendsState::load(paths, events.clone())?,
            runtime: RuntimeManager::new(events, tokio)?,
            profiles: ProfileCache::default(),
            devices: DeviceCache::default(),
        })
    }

    // Only for the process that installs backends: it would break an install running elsewhere
    pub fn clear_interrupted_installs(&self) {
        self.backends.clear_interrupted_installs();
    }

    pub async fn recommend_plan(&self, model: &Path) -> Result<Plan, RecommendError> {
        self.plan(model, None).await
    }

    pub async fn evaluate_plan(&self, model: &Path, context: u64) -> Result<Plan, RecommendError> {
        if context == 0 {
            return Err(RecommendError::InvalidContext);
        }
        self.plan(model, Some(context)).await
    }

    async fn plan(&self, model: &Path, context: Option<u64>) -> Result<Plan, RecommendError> {
        let supports_gpu = self.backend_supports_gpu().await;
        let cache = self.profiles.clone();
        let model = model.to_path_buf();
        tokio::task::spawn_blocking(move || build_plan(&cache, &model, context, supports_gpu))
            .await
            .map_err(|e| RecommendError::Task(e.to_string()))?
    }

    // Whether the backend that would run a model can use a GPU; true when it cannot be determined
    async fn backend_supports_gpu(&self) -> bool {
        let configured = self
            .settings
            .current()
            .ok()
            .and_then(|s| s.llama_server_path);
        if configured.is_none()
            && let Some(supported) = self.backends.active_supports_gpu()
        {
            return supported;
        }
        match unmanaged_path(configured) {
            Some(path) => self.devices.has_devices(&path).await,
            None => true,
        }
    }

    pub async fn backend(&self) -> Result<BackendInfo, RuntimeError> {
        let configured = self.settings.current()?.llama_server_path;
        self.locate(configured.as_deref()).await
    }

    async fn locate(&self, configured: Option<&Path>) -> Result<BackendInfo, RuntimeError> {
        locate(configured, self.backends.active_server().as_deref()).await
    }

    pub fn custom_backend_path(&self) -> Result<Option<PathBuf>, RuntimeError> {
        Ok(self.settings.current()?.llama_server_path)
    }

    pub async fn set_backend_path(
        &self,
        path: Option<PathBuf>,
    ) -> Result<BackendInfo, RuntimeError> {
        // Validate before saving so a broken path is never persisted
        let backend = self.locate(path.as_deref()).await;
        if path.is_some() && backend.is_err() {
            return backend;
        }
        self.settings.set_llama_server_path(path)?;
        backend
    }

    pub async fn start(&self, model: &Path, context: u64) -> Result<RuntimeStatus, RuntimeError> {
        let settings = self.settings.current()?;
        let backend = self.locate(settings.llama_server_path.as_deref()).await?;
        let plan = self.plan(model, Some(context)).await?;
        if plan.status == PlanStatus::DoesNotFit {
            return Err(RuntimeError::PlanDoesNotFit);
        }
        self.runtime
            .start(
                Path::new(&backend.path),
                model,
                LaunchConfig::from(&plan),
                Duration::from_secs(settings.health_timeout_secs),
            )
            .await
    }

    pub async fn stop(&self) -> RuntimeStatus {
        self.runtime.stop().await
    }

    // Used on exit, where no events need to reach the closing frontend
    pub async fn shutdown(&self) {
        self.runtime.shutdown().await;
    }

    pub async fn status(&self) -> RuntimeStatus {
        self.runtime.status().await
    }

    pub fn logs(&self) -> Vec<LogLine> {
        self.runtime.logs()
    }

    pub async fn chat(
        &self,
        messages: Vec<ChatMessage>,
        on_event: impl Fn(ChatEvent) -> Result<(), RuntimeError>,
    ) -> Result<(), RuntimeError> {
        stream_chat(&self.runtime, messages, on_event).await
    }

    pub fn cancel_chat(&self) {
        self.runtime.cancel_generation();
    }

    pub async fn backend_catalog(&self, refresh: bool) -> Result<Catalog, BackendError> {
        self.backends.catalog(refresh).await
    }

    pub fn installed_backends(&self) -> Result<Registry, BackendError> {
        self.backends.registry()
    }

    pub async fn install_backend(&self, variant: String) -> Result<Registry, BackendError> {
        self.backends.install(variant).await
    }

    pub fn cancel_backend_install(&self) {
        self.backends.cancel_install();
    }

    pub fn set_active_backend(&self, id: &str) -> Result<Registry, BackendError> {
        self.backends.set_active(id)
    }

    pub async fn uninstall_backend(&self, id: &str) -> Result<Registry, BackendError> {
        self.backends.uninstall(id, &self.runtime).await
    }
}
