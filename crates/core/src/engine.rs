use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tokio::sync::watch;
use tokio::task::spawn_blocking;

use crate::backends::{BackendError, BackendsState, Catalog, InstalledBackend, Registry};
use crate::benchmark::{
    self, BackendBenchmark, BackendComparison, BackendKey, BenchmarkError, BenchmarkProgress,
    BenchmarkRequest, BenchmarkResult, BenchmarkSlot, SlotGuard, ThreadBenchmark, TuningStore,
    fastest, normalize_threads, thread_candidates,
};
use crate::events::{Event, EventHandler};
use crate::hardware::HardwareInfo;
use crate::library::{LibraryError, ModelEntry, ModelLibrary};
use crate::paths::AppPaths;
use crate::recommender::{
    Plan, PlanBackend, PlanStatus, ProfileCache, RecommendError, build_plan, tuning_key,
};
use crate::runtime::{
    BackendInfo, BackendSource, ChatEvent, ChatMessage, DeviceCache, Keyring, LOCALHOST,
    LaunchConfig, LocalApiSettings, LogLine, ProcessLock, RuntimeError, RuntimeManager,
    RuntimeStatus, SecretStore, SettingsState, locate, stream_chat, unmanaged_path,
};

// Everything a frontend needs. Async methods must run inside a tokio runtime
pub struct Engine {
    settings: Arc<SettingsState>,
    secrets: Arc<dyn SecretStore>,
    backends: BackendsState,
    runtime: RuntimeManager,
    profiles: ProfileCache,
    devices: DeviceCache,
    tuning: TuningStore,
    benchmark: BenchmarkSlot,
    events: EventHandler,
    library: ModelLibrary,
    lock: ProcessLock,
}

impl Engine {
    // `tokio` is the runtime that reaps llama-server
    pub fn new(
        paths: &AppPaths,
        events: EventHandler,
        tokio: tokio::runtime::Handle,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        Ok(Self {
            settings: Arc::new(SettingsState::load(paths)),
            secrets: Arc::new(Keyring),
            backends: BackendsState::load(paths, events.clone())?,
            runtime: RuntimeManager::new(events.clone(), tokio)?,
            profiles: ProfileCache::default(),
            devices: DeviceCache::default(),
            tuning: TuningStore::new(&paths.data),
            benchmark: BenchmarkSlot::default(),
            events,
            library: ModelLibrary::new(&paths.data),
            lock: ProcessLock::new(&paths.data),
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
        let backend = self.plan_backend().await;
        self.plan_for(backend, model, context).await
    }

    async fn plan_for(
        &self,
        backend: PlanBackend,
        model: &Path,
        context: Option<u64>,
    ) -> Result<Plan, RecommendError> {
        let cache = self.profiles.clone();
        let tuning = self.tuning.clone();
        let model = model.to_path_buf();
        tokio::task::spawn_blocking(move || build_plan(&cache, &tuning, &model, context, backend))
            .await
            .map_err(|e| RecommendError::Task(e.to_string()))?
    }

    // Follows the same order as `locate`, without running the server on every plan
    async fn plan_backend(&self) -> PlanBackend {
        let configured = self
            .settings
            .current()
            .ok()
            .and_then(|s| s.llama_server_path);
        if configured.is_none()
            && let Some(active) = self.backends.active()
        {
            return managed_backend(&active);
        }
        match unmanaged_path(configured) {
            Some(path) => PlanBackend {
                supports_gpu: self.devices.has_devices(&path).await,
                key: BackendKey::unmanaged(&path),
            },
            None => PlanBackend {
                supports_gpu: true,
                key: None,
            },
        }
    }

    // Finds the fastest thread count. Only the default candidates are saved for later plans,
    // since a custom list may not contain the best one
    pub async fn benchmark_threads(
        &self,
        model: &Path,
        threads: Option<Vec<usize>>,
    ) -> Result<ThreadBenchmark, BenchmarkError> {
        if threads
            .as_ref()
            .is_some_and(|t| t.is_empty() || t.contains(&0))
        {
            return Err(BenchmarkError::InvalidThreads);
        }
        let (_slot, mut cancel) = self.claim_benchmark().await?;
        let server = self.backend().await?.path;
        let backend = self.plan_backend().await;
        let plan = self.plan_for(backend.clone(), model, None).await?;
        let hardware = tokio::task::spawn_blocking(HardwareInfo::collect)
            .await
            .map_err(std::io::Error::other)?;

        let save = threads.is_none();
        let threads = match threads {
            Some(threads) => normalize_threads(threads),
            None => hardware
                .cpu
                .as_ref()
                .map(thread_candidates)
                .ok_or(RecommendError::HardwareUnavailable)?,
        };
        let request = BenchmarkRequest::new(server.into(), model, threads, plan.gpu_layers);
        let results = self.run_benchmark(&request, &mut cancel, 0, 1).await?;
        let best_threads = fastest(&results)
            .map(|best| best.threads)
            .ok_or_else(|| BenchmarkError::Failed("no results".into()))?;

        let key = tuning_key(&hardware, backend.key, model).filter(|_| save);
        let saved = key.is_some();
        if let Some(key) = key {
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            self.tuning.save(key, results.clone(), now)?;
        }
        Ok(ThreadBenchmark {
            best_threads,
            saved,
            results,
        })
    }

    // Measures what each backend would do with its own plan; never changes the active one
    pub async fn compare_backend(
        &self,
        id: &str,
        model: &Path,
    ) -> Result<BackendComparison, BenchmarkError> {
        let (_slot, mut cancel) = self.claim_benchmark().await?;
        let candidate = self
            .backends
            .registry()?
            .get(id)
            .cloned()
            .ok_or_else(|| BackendError::NotInstalled(id.into()))?;
        let info = self.backend().await?;
        let managed = (info.source == BackendSource::Managed)
            .then(|| self.backends.active())
            .flatten();

        let active_plan = self.plan(model, None).await?;
        let candidate_plan = self
            .plan_for(managed_backend(&candidate), model, None)
            .await?;
        // The same thread count for both, so only the backend differs
        let threads = active_plan.threads.unwrap_or(1);
        let request = |server: PathBuf, plan: &Plan| {
            BenchmarkRequest::new(server, model, vec![threads], plan.gpu_layers)
        };

        let active_request = request(info.path.into(), &active_plan);
        let active = self
            .run_benchmark(&active_request, &mut cancel, 0, 2)
            .await?;
        let candidate_request = request(candidate.server_path, &candidate_plan);
        let other = self
            .run_benchmark(&candidate_request, &mut cancel, 1, 2)
            .await?;

        Ok(BackendComparison::new(
            BackendBenchmark {
                id: managed.as_ref().map(|b| b.id.clone()),
                variant: managed.map(|b| b.variant),
                build: info.build,
                result: active[0],
            },
            BackendBenchmark {
                id: Some(candidate.id),
                variant: Some(candidate.variant),
                build: Some(candidate.build),
                result: other[0],
            },
        ))
    }

    pub fn cancel_benchmark(&self) {
        self.benchmark.cancel();
    }

    // Checks for a loaded model after claiming, as `start` checks the claim last
    async fn claim_benchmark(
        &self,
    ) -> Result<(SlotGuard<'_>, watch::Receiver<bool>), BenchmarkError> {
        let claimed = self.benchmark.claim()?;
        if self.runtime.running_backend().await.is_some() {
            return Err(BenchmarkError::ModelLoaded);
        }
        Ok(claimed)
    }

    // Reports progress as one of several equal stages
    async fn run_benchmark(
        &self,
        request: &BenchmarkRequest,
        cancel: &mut watch::Receiver<bool>,
        stage: u32,
        stages: u32,
    ) -> Result<Vec<BenchmarkResult>, BenchmarkError> {
        let spawner = self.runtime.spawner();
        benchmark::run(spawner, request, cancel, |completed, total| {
            (self.events)(Event::BenchmarkProgress(&BenchmarkProgress {
                completed: stage * total + completed,
                total: stages * total,
            }));
        })
        .await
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
        self.start_as(model, context, None).await
    }

    // `name` is what llama-server reports as the model, e.g. the API's model id
    pub async fn start_as(
        &self,
        model: &Path,
        context: u64,
        name: Option<&str>,
    ) -> Result<RuntimeStatus, RuntimeError> {
        let settings = self.settings.current()?;
        let backend = self.locate(settings.llama_server_path.as_deref()).await?;
        let plan = self.plan(model, Some(context)).await?;
        if plan.status == PlanStatus::DoesNotFit {
            return Err(RuntimeError::PlanDoesNotFit);
        }
        if self.benchmark.is_claimed() {
            return Err(RuntimeError::BenchmarkRunning);
        }
        self.lock.ensure()?;
        let started = self
            .runtime
            .start(
                Path::new(&backend.path),
                model,
                LaunchConfig {
                    alias: name.map(str::to_owned),
                    ..LaunchConfig::from(&plan)
                },
                Duration::from_secs(settings.health_timeout_secs),
            )
            .await;
        if started.is_err() {
            self.lock.release_if_unpinned();
        }
        started
    }

    pub async fn stop(&self) -> RuntimeStatus {
        let status = self.runtime.stop().await;
        self.lock.release_if_unpinned();
        status
    }

    // Used on exit, where no events need to reach the closing frontend
    pub async fn shutdown(&self) {
        self.runtime.shutdown().await;
        self.lock.release_if_unpinned();
    }

    // Claims llama-server for this process until `unclaim_runtime`, e.g. while a local API runs
    pub fn claim_runtime(&self) -> Result<(), RuntimeError> {
        self.lock.pin()
    }

    pub async fn unclaim_runtime(&self) {
        let running = self.runtime.running_backend().await.is_some();
        self.lock.unpin(running);
    }

    // Base URL of the running llama-server, only reachable from this machine
    pub async fn server_url(&self) -> Result<String, RuntimeError> {
        let port = self.runtime.ready_port().await?;
        Ok(format!("http://{LOCALHOST}:{port}"))
    }

    pub fn models(&self) -> Vec<ModelEntry> {
        self.library.list()
    }

    pub fn find_model(&self, id: &str) -> Option<ModelEntry> {
        self.library.find(id)
    }

    pub fn find_model_by_path(&self, path: &Path) -> Option<ModelEntry> {
        self.library.find_by_path(path)
    }

    pub fn add_model(&self, path: &Path) -> Result<ModelEntry, LibraryError> {
        self.library.add(path)
    }

    pub fn remove_model(&self, id: &str) -> Result<bool, LibraryError> {
        self.library.remove(id)
    }

    // The keyring may block on D-Bus or a system prompt, so it is used off the async threads
    pub async fn local_api_settings(&self) -> Result<LocalApiSettings, RuntimeError> {
        let settings = Arc::clone(&self.settings);
        let secrets = Arc::clone(&self.secrets);
        with_keyring(move || settings.local_api(secrets.as_ref())).await
    }

    pub async fn set_local_api_settings(
        &self,
        local_api: LocalApiSettings,
    ) -> Result<(), RuntimeError> {
        let settings = Arc::clone(&self.settings);
        let secrets = Arc::clone(&self.secrets);
        with_keyring(move || settings.set_local_api(local_api, secrets.as_ref())).await
    }

    // Moves an API key that older versions kept in settings.json into the keyring
    pub async fn migrate_api_key(&self) -> Result<(), RuntimeError> {
        let settings = Arc::clone(&self.settings);
        let secrets = Arc::clone(&self.secrets);
        with_keyring(move || settings.migrate_api_key(secrets.as_ref())).await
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

    pub async fn install_backend(
        &self,
        variant: String,
        activate: bool,
    ) -> Result<Registry, BackendError> {
        self.backends.install(variant, activate).await
    }

    pub fn cancel_backend_install(&self) {
        self.backends.cancel_install();
    }

    pub fn set_active_backend(&self, id: &str) -> Result<Registry, BackendError> {
        self.backends.set_active(id)
    }

    pub async fn uninstall_backend(&self, id: &str) -> Result<Registry, BackendError> {
        if self.benchmark.is_claimed() {
            return Err(BackendError::InUse);
        }
        self.backends.uninstall(id, &self.runtime).await
    }
}

// Long enough to type a password into an unlock prompt, short enough to not hang forever
const KEYRING_TIMEOUT: Duration = Duration::from_secs(120);

async fn with_keyring<T: Send + 'static>(
    task: impl FnOnce() -> Result<T, RuntimeError> + Send + 'static,
) -> Result<T, RuntimeError> {
    match tokio::time::timeout(KEYRING_TIMEOUT, spawn_blocking(task)).await {
        Ok(Ok(result)) => result,
        Ok(Err(error)) => Err(RuntimeError::Io(std::io::Error::other(error))),
        Err(_) => Err(RuntimeError::Keyring(
            "the keyring did not answer; it may be waiting to be unlocked".into(),
        )),
    }
}

fn managed_backend(backend: &InstalledBackend) -> PlanBackend {
    PlanBackend {
        supports_gpu: backend.supports_gpu(),
        key: Some(backend.key()),
    }
}
