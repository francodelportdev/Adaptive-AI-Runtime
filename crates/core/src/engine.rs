use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use tokio::sync::watch;
use tokio::task::spawn_blocking;

use crate::backends::{BackendError, BackendsState, Catalog, InstalledBackend, Registry};
use crate::benchmark::{
    self, BackendBenchmark, BackendComparison, BackendKey, BenchmarkError, BenchmarkProgress,
    BenchmarkRequest, BenchmarkResult, BenchmarkSlot, ComparisonStore, DiskBenchmark, DiskStore,
    GpuReads, MachineKey, Measurement, SavedComparison, SlotGuard, ThreadBenchmark, TuningStore,
    fastest, measure_disk, normalize_threads, thread_candidates,
};
use crate::events::{Event, EventHandler};
use crate::hardware::{HardwareInfo, disk_for};
use crate::hf::{
    self, AnalysisCache, CuratedPick, DownloadPlan, DownloadProgress, HF_URL, HfClient, HfError,
    PartialDownload, QuantPriority, QuickPlan, RemoteModel, RepoFile, RepoInfo, RepoPlans,
    RepoSummary, SearchFilters,
};
use crate::library::{LibraryError, ModelEntry, ModelLibrary, Origin, RemovedModel};
use crate::paths::AppPaths;
use crate::recommender::{
    ModelSummary, Plan, PlanBackend, PlanStatus, ProfileCache, RecommendError, SizeLimits,
    build_plan, current_budget, plan_with_summary, recommend, size_limits, tuning_key,
};
use crate::runtime::{
    BackendInfo, BackendSource, ChatEvent, ChatMessage, DeviceCache, Endpoint, FlagCache, Keyring,
    LaunchConfig, LocalApiSettings, LogLine, Placement, ProcessLock, RuntimeError, RuntimeManager,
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
    flags: FlagCache,
    tuning: TuningStore,
    disks: DiskStore,
    comparisons: ComparisonStore,
    benchmark: BenchmarkSlot,
    events: EventHandler,
    library: ModelLibrary,
    lock: ProcessLock,
    hf_token: Arc<dyn SecretStore>,
    // A token given for this process only, e.g. HF_TOKEN for the CLI
    hf_token_override: std::sync::Mutex<Option<String>>,
    hf_analyses: Arc<AnalysisCache>,
    download: DownloadSlot,
    // Repo listings for quick checks, so scrolling back does not ask again
    repos: std::sync::Mutex<HashMap<String, (Instant, RepoInfo)>>,
}

// What the library shows about a model besides its entry. Without a plan, the file could not be read
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelOverview {
    pub id: String,
    #[serde(flatten)]
    pub summary: ModelSummary,
    pub plan: Option<Plan>,
}

// Debug builds can point at a local mirror, to try downloads over a connection that drops.
// Release builds always use Hugging Face
fn hf_url_override() -> Option<String> {
    if cfg!(debug_assertions) {
        std::env::var("ADAPTIVE_RUNTIME_HF_URL")
            .ok()
            .filter(|url| !url.is_empty())
    } else {
        None
    }
}

// One download at a time, so they do not compete for bandwidth and disk
#[derive(Default)]
struct DownloadSlot {
    active: std::sync::Mutex<Option<(watch::Sender<bool>, DownloadProgress)>>,
    // Set when the running download is cancelled rather than paused: its parts are deleted
    // once it has stopped writing
    discard: std::sync::atomic::AtomicBool,
    retry: hf::RetryPolicy,
}

// Frees the slot however the download ends
struct DownloadGuard<'a>(&'a DownloadSlot);

impl Drop for DownloadGuard<'_> {
    fn drop(&mut self) {
        if let Ok(mut active) = self.0.active.lock() {
            *active = None;
        }
    }
}

// How many headers are read at once when planning a repo
const PARALLEL_ANALYSES: usize = 4;
// Files change rarely, and a stale listing only delays seeing a new quantization
const REPO_CACHE_TTL: Duration = Duration::from_secs(600);

// What the dashboard says about this machine, from the same data the plans use
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MachineSummary {
    pub logical_cores: Option<usize>,
    pub ram_total_bytes: u64,
    // The GPU plans would use; None without dedicated VRAM
    pub gpu_name: Option<String>,
    pub vram_total_bytes: Option<u64>,
    #[serde(flatten)]
    pub limits: SizeLimits,
    // The energy preference that slows the CPU down, if one is active
    pub power_saving: Option<String>,
    // Free space on the disk that holds the models folder
    pub models_disk_free_bytes: Option<u64>,
}

impl Engine {
    // `tokio` is the runtime that reaps llama-server
    pub fn new(
        paths: &AppPaths,
        events: EventHandler,
        tokio: tokio::runtime::Handle,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        paths.create_private()?;
        Ok(Self {
            settings: Arc::new(SettingsState::load(paths)),
            secrets: Arc::new(Keyring::LOCAL_API_KEY),
            backends: BackendsState::load(paths, events.clone())?,
            runtime: RuntimeManager::new(events.clone(), tokio)?,
            profiles: ProfileCache::default(),
            devices: DeviceCache::default(),
            flags: FlagCache::default(),
            tuning: TuningStore::new(&paths.data),
            disks: DiskStore::new(&paths.data),
            comparisons: ComparisonStore::new(&paths.data),
            benchmark: BenchmarkSlot::default(),
            events,
            library: ModelLibrary::new(&paths.data),
            lock: ProcessLock::new(&paths.data),
            hf_token: Arc::new(Keyring::HF_TOKEN),
            hf_token_override: std::sync::Mutex::new(None),
            hf_analyses: Arc::new(AnalysisCache::new(&paths.data)),
            download: DownloadSlot::default(),
            repos: std::sync::Mutex::default(),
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
        let disks = self.disks.clone();
        let model = model.to_path_buf();
        spawn_blocking(move || build_plan(&cache, &tuning, &disks, &model, context, backend))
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
            return self.managed_backend(&active).await;
        }
        match unmanaged_path(configured) {
            Some(path) => PlanBackend {
                supports_gpu: self.devices.has_devices(&path).await,
                places_experts: self.flags.get(&path).await.can_place_experts(),
                key: BackendKey::unmanaged(&path),
            },
            None => PlanBackend {
                supports_gpu: true,
                places_experts: true,
                key: None,
            },
        }
    }

    async fn managed_backend(&self, backend: &InstalledBackend) -> PlanBackend {
        PlanBackend {
            supports_gpu: backend.supports_gpu(),
            places_experts: self
                .flags
                .get(&backend.server_path)
                .await
                .can_place_experts(),
            key: Some(backend.key()),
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
        let placement = Placement::from(&plan);
        // Estimates for hybrid plans need the speed of RAM too, which a GPU run does not show
        let in_ram = plan.memory.ram.budget_bytes >= plan.weights_bytes();
        let measures_ram = save && plan.gpu_layers > 0 && in_ram;
        let stages = if measures_ram { 2 } else { 1 };
        let request = BenchmarkRequest::new(server.into(), model, threads, placement);
        let results = self.run_benchmark(&request, &mut cancel, 0, stages).await?;
        let best_threads = fastest(&results)
            .map(|best| best.threads)
            .ok_or_else(|| BenchmarkError::Failed("no results".into()))?;

        let key = tuning_key(&hardware, backend.key, model).filter(|_| save);
        let saved = key.is_some();
        if let Some(key) = key {
            let now = unix_now();
            let mut all_results = results.clone();
            if measures_ram {
                let on_cpu = Placement {
                    gpu_layers: 0,
                    cpu_expert_layers: 0,
                    ..placement
                };
                let request = BenchmarkRequest {
                    placement: on_cpu,
                    threads: vec![best_threads],
                    ..request
                };
                all_results.extend(self.run_benchmark(&request, &mut cancel, 1, stages).await?);
            }
            let fits = matches!(plan.status, PlanStatus::Comfortable | PlanStatus::Tight);
            self.tuning.save(
                key,
                Measurement {
                    measured_at_unix: now,
                    results: all_results,
                    bytes_per_token: Some(plan.bytes_per_token),
                    gpu_reads: plan.tiers.vram.map(|vram| GpuReads {
                        vram_bytes: vram.bytes_per_token,
                        ram_bytes: plan.tiers.ram.bytes_per_token,
                    }),
                    exceeded_memory: !fits || plan.requires_closing_apps,
                },
            )?;
        }
        Ok(ThreadBenchmark {
            best_threads,
            saved,
            results,
        })
    }

    // Measures the disk that holds `file` by reading parts of it, and saves the result
    pub async fn benchmark_disk(&self, file: &Path) -> Result<DiskBenchmark, BenchmarkError> {
        let (_slot, cancel) = self.claim_benchmark().await?;
        let (file, disks, events) = (file.to_path_buf(), self.disks.clone(), self.events.clone());
        spawn_blocking(move || {
            let hardware = HardwareInfo::collect();
            let disk = disk_for(&hardware.disks, &file).ok_or(BenchmarkError::DiskUnknown)?;
            let speed = measure_disk(
                &file,
                hardware.memory.as_ref(),
                || *cancel.borrow(),
                |completed, total| {
                    events(Event::BenchmarkProgress(&BenchmarkProgress {
                        completed,
                        total,
                    }));
                },
            )?;
            disks.save(disk, speed)?;
            Ok(DiskBenchmark::new(disk, speed))
        })
        .await
        .map_err(std::io::Error::other)?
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
            .plan_for(self.managed_backend(&candidate).await, model, None)
            .await?;
        // The same thread count for both, so only the backend differs
        let threads = active_plan.threads.unwrap_or(1);
        let request = |server: PathBuf, plan: &Plan| {
            BenchmarkRequest::new(server, model, vec![threads], Placement::from(plan))
        };

        let active_request = request(info.path.into(), &active_plan);
        let active = self
            .run_benchmark(&active_request, &mut cancel, 0, 2)
            .await?;
        let candidate_request = request(candidate.server_path, &candidate_plan);
        let other = self
            .run_benchmark(&candidate_request, &mut cancel, 1, 2)
            .await?;

        let comparison = BackendComparison::new(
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
        );
        if let Some(machine) = self.machine().await? {
            self.comparisons.save(SavedComparison {
                machine,
                model: model
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                measured_at_unix: unix_now(),
                comparison: comparison.clone(),
            })?;
        }
        Ok(comparison)
    }

    async fn machine(&self) -> Result<Option<MachineKey>, std::io::Error> {
        spawn_blocking(|| MachineKey::from_hardware(&HardwareInfo::collect()))
            .await
            .map_err(std::io::Error::other)
    }

    // Results of `compare_backend` on this machine, newest first
    pub async fn backend_comparisons(&self) -> Result<Vec<SavedComparison>, BenchmarkError> {
        Ok(self
            .machine()
            .await?
            .map(|machine| self.comparisons.list(&machine))
            .unwrap_or_default())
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
        let flags = self.flags.get(Path::new(&backend.path)).await;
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
                &flags,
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

    // The running llama-server, only reachable from this machine and only with its key
    pub async fn server_endpoint(&self) -> Result<Endpoint, RuntimeError> {
        self.runtime.endpoint().await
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

    // Deletes a downloaded model, or forgets a registered file without touching it
    pub async fn remove_model(&self, id: &str) -> Result<RemovedModel, LibraryError> {
        let entry = self
            .library
            .find(id)
            .ok_or_else(|| LibraryError::NotFound(id.to_owned()))?;
        // Keeps benchmarks and new runs away until the file is gone
        let _claim = self.benchmark.claim().map_err(|_| LibraryError::Busy)?;
        if self.hf_active_download().is_some_and(|download| {
            entry
                .origin
                .as_ref()
                .is_some_and(|o| o.repo == download.repo && o.quant == download.quant)
        }) {
            return Err(LibraryError::Busy);
        }
        let running = self.runtime.running_backend().await.is_some();
        if running {
            let loaded = self.runtime.status().await.model;
            if loaded.is_some_and(|m| same_file(Path::new(&m.path), &entry.path)) {
                return Err(LibraryError::Loaded(id.to_owned()));
            }
        } else {
            // Another process, such as the command line server, may have it loaded
            self.lock.ensure().map_err(|e| match e {
                RuntimeError::Locked(owner) => LibraryError::Locked(owner),
                e => std::io::Error::other(e.to_string()).into(),
            })?;
        }
        let removed = self.library.remove(id);
        if !running {
            self.lock.release_if_unpinned();
        }
        removed
    }

    // Name, quantization and recommended plan of every model in the library
    pub async fn model_overviews(&self) -> Result<Vec<ModelOverview>, RecommendError> {
        let backend = self.plan_backend().await;
        let entries = self.models();
        let (cache, tuning, disks) = (
            self.profiles.clone(),
            self.tuning.clone(),
            self.disks.clone(),
        );
        spawn_blocking(move || {
            let hardware = HardwareInfo::collect();
            entries
                .into_iter()
                .map(|entry| {
                    let backend = backend.clone();
                    let (path, id) = (&entry.path, entry.id);
                    match plan_with_summary(&cache, &hardware, &tuning, &disks, path, backend) {
                        Ok((plan, summary)) => ModelOverview {
                            id,
                            summary,
                            plan: Some(plan),
                        },
                        Err(_) => ModelOverview {
                            id,
                            summary: ModelSummary::default(),
                            plan: None,
                        },
                    }
                })
                .collect()
        })
        .await
        .map_err(|e| RecommendError::Task(e.to_string()))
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

    // Only whether one is stored: reading it would open the keyring
    pub fn has_hf_token(&self) -> bool {
        self.settings.current().is_ok_and(|s| s.has_hf_token)
    }

    pub async fn set_hf_token(&self, token: Option<String>) -> Result<(), RuntimeError> {
        let settings = Arc::clone(&self.settings);
        let secrets = Arc::clone(&self.hf_token);
        with_keyring(move || settings.set_hf_token(token, secrets.as_ref())).await
    }

    // Used instead of the stored token, without saving it
    pub fn override_hf_token(&self, token: Option<String>) {
        if let Ok(mut current) = self.hf_token_override.lock() {
            *current = token.filter(|t| !t.trim().is_empty());
        }
    }

    async fn hf_client(&self) -> Result<HfClient, HfError> {
        let given = self.hf_token_override.lock().ok().and_then(|t| t.clone());
        let token = match given {
            Some(token) => Some(token),
            None if self.has_hf_token() => {
                let settings = Arc::clone(&self.settings);
                let secrets = Arc::clone(&self.hf_token);
                with_keyring(move || settings.hf_token(secrets.as_ref())).await?
            }
            None => None,
        };
        match hf_url_override() {
            // The saved token belongs to Hugging Face, never to a local mirror
            Some(base) => HfClient::new(&base, None),
            None => HfClient::new(HF_URL, token),
        }
    }

    pub async fn hf_search(
        &self,
        query: &str,
        filters: &SearchFilters,
    ) -> Result<Vec<RepoSummary>, HfError> {
        self.hf_client().await?.search(query, filters).await
    }

    async fn repo_info(&self, client: &HfClient, repo: &str) -> Result<RepoInfo, HfError> {
        let cached = self.repos.lock().ok().and_then(|repos| {
            repos
                .get(repo)
                .filter(|(at, _)| at.elapsed() < REPO_CACHE_TTL)
                .map(|(_, info)| info.clone())
        });
        if let Some(info) = cached {
            return Ok(info);
        }
        let info = client.repo(repo).await?;
        if let Ok(mut repos) = self.repos.lock() {
            repos.insert(repo.to_owned(), (Instant::now(), info.clone()));
        }
        Ok(info)
    }

    // Reads the header of one quantization over Range requests; cached on disk by commit
    async fn analyze(
        &self,
        client: &HfClient,
        repo: &str,
        revision: &str,
        files: Vec<RepoFile>,
        limit: Arc<tokio::sync::Semaphore>,
    ) -> Result<RemoteModel, HfError> {
        let Some(first) = files.first() else {
            return Err(HfError::InvalidResponse("no files".into()));
        };
        let key = AnalysisCache::key(repo, revision, first);
        if let Some(model) = self.hf_analyses.get(&key) {
            return Ok(model);
        }
        let _permit = limit
            .acquire_owned()
            .await
            .map_err(|e| HfError::Network(e.to_string()))?;
        let (client, handle) = (client.clone(), tokio::runtime::Handle::current());
        let (repo, revision) = (repo.to_owned(), revision.to_owned());
        let model: RemoteModel =
            spawn_blocking(move || hf::analyze_remote(&client, &handle, &repo, &revision, &files))
                .await
                .map_err(|e| HfError::Io(std::io::Error::other(e)))??;
        self.hf_analyses.insert(key, model.clone());
        Ok(model)
    }

    async fn hf_budget(&self) -> Result<crate::recommender::MemoryBudget, HfError> {
        let backend = self.plan_backend().await;
        let (tuning, disks) = (self.tuning.clone(), self.disks.clone());
        let folder = self.library.dir().to_path_buf();
        Ok(spawn_blocking(move || {
            current_budget(&HardwareInfo::collect(), backend, &tuning, &disks, &folder)
        })
        .await
        .map_err(|e| HfError::Io(std::io::Error::other(e)))??)
    }

    // Plans one representative quantization of each repo: enough to tell whether it fits,
    // without reading every header. Failures stay with their repo
    pub async fn hf_quick_plans(&self, repos: &[String]) -> Result<Vec<QuickPlan>, HfError> {
        let client = self.hf_client().await?;
        let budget = self.hf_budget().await?;
        let limit = Arc::new(tokio::sync::Semaphore::new(PARALLEL_ANALYSES));
        let plans = repos.iter().map(|repo| {
            let (client, budget, limit) = (&client, &budget, Arc::clone(&limit));
            async move {
                let quick =
                    |quant: Option<&hf::QuantFiles>, plan: Option<Plan>, error, incompatible| {
                        QuickPlan {
                            repo: repo.clone(),
                            quant: quant.map(|q| q.quant.clone()),
                            size_bytes: quant.map(|q| q.size_bytes),
                            fits: plan.as_ref().is_some_and(hf::fits),
                            plan,
                            error,
                            incompatible,
                        }
                    };
                let info = match self.repo_info(client, repo).await {
                    Ok(info) => info,
                    Err(error) => return quick(None, None, Some(error), false),
                };
                let quants = hf::group_quants(&info.files);
                let Some(first) = hf::representative_quant(&quants) else {
                    return quick(None, None, None, false);
                };
                // A file llama.cpp cannot load says little about the others, so they are
                // tried in turn before the repo is called incompatible
                let others = quants.iter().filter(|q| q.quant != first.quant);
                let mut first_error = None;
                for chosen in std::iter::once(first).chain(others) {
                    let analyzed = self
                        .analyze(
                            client,
                            &info.id,
                            &info.revision,
                            chosen.files.clone(),
                            Arc::clone(&limit),
                        )
                        .await;
                    match analyzed {
                        Ok(model) => {
                            let plan = recommend(&model.profile, budget);
                            return quick(Some(chosen), Some(plan), None, false);
                        }
                        Err(error) if error.is_incompatible() => {
                            first_error.get_or_insert(error);
                        }
                        Err(error) => return quick(Some(chosen), None, Some(error), false),
                    }
                }
                quick(Some(first), None, first_error, true)
            }
        });
        Ok(futures_join_all(plans).await)
    }

    // For each use, the largest curated model that runs well here
    pub async fn curated_picks(&self) -> Result<Vec<CuratedPick>, HfError> {
        let models = hf::curated();
        let repos: Vec<String> = models.iter().map(|m| m.repo.clone()).collect();
        let plans = self.hf_quick_plans(&repos).await?;
        Ok(hf::pick_for_machine(
            models.into_iter().zip(plans).collect(),
        ))
    }

    pub async fn machine_summary(&self) -> Result<MachineSummary, RecommendError> {
        let backend = self.plan_backend().await;
        let (tuning, disks) = (self.tuning.clone(), self.disks.clone());
        let folder = self.library.dir().to_path_buf();
        spawn_blocking(move || {
            let hardware = HardwareInfo::collect();
            let budget = current_budget(&hardware, backend, &tuning, &disks, &folder)?;
            let gpu = hardware
                .gpus
                .iter()
                .filter(|gpu| gpu.memory_type == crate::hardware::GpuMemoryType::Dedicated)
                .max_by_key(|gpu| gpu.vram_total_bytes);
            Ok(MachineSummary {
                logical_cores: hardware.cpu.as_ref().map(|cpu| cpu.logical_cores),
                ram_total_bytes: budget.ram_total,
                gpu_name: gpu.and_then(|gpu| gpu.name.clone()),
                vram_total_bytes: gpu.and_then(|gpu| gpu.vram_total_bytes),
                limits: size_limits(&budget),
                power_saving: budget.power_saving.map(str::to_owned),
                models_disk_free_bytes: disk_for(&hardware.disks, &folder).map(|d| d.free_bytes),
            })
        })
        .await
        .map_err(|e| RecommendError::Task(e.to_string()))?
    }

    // Reads the header of every quantization over Range requests and plans each one for
    // this machine. Nothing is downloaded beyond the headers, and results are cached
    pub fn quant_priority(&self) -> QuantPriority {
        self.settings
            .current()
            .map(|s| s.quant_priority)
            .unwrap_or_default()
    }

    pub fn set_quant_priority(&self, priority: QuantPriority) -> Result<(), RuntimeError> {
        self.settings.set_quant_priority(priority)
    }

    // `priority` overrides the saved one for this call
    pub async fn hf_plans(
        &self,
        repo: &str,
        priority: Option<QuantPriority>,
    ) -> Result<RepoPlans, HfError> {
        let priority = priority.unwrap_or_else(|| self.quant_priority());
        let client = self.hf_client().await?;
        let info = self.repo_info(&client, repo).await?;
        let quants = hf::group_quants(&info.files);
        let limit = Arc::new(tokio::sync::Semaphore::new(PARALLEL_ANALYSES));
        let analyses = quants.iter().map(|quant| {
            let limit = Arc::clone(&limit);
            self.analyze(
                &client,
                &info.id,
                &info.revision,
                quant.files.clone(),
                limit,
            )
        });
        let models = futures_join_all(analyses).await;
        let budget = self.hf_budget().await?;
        Ok(hf::plan_quants(&info, quants, models, &budget, priority))
    }

    // Downloads one quantization of a repo into the models folder and adds it to the library
    pub async fn hf_download(&self, repo: &str, quant: &str) -> Result<ModelEntry, HfError> {
        let client = self.hf_client().await?;
        let info = client.repo(repo).await?;
        let found = hf::group_quants(&info.files)
            .into_iter()
            .find(|q| q.quant.eq_ignore_ascii_case(quant))
            .ok_or_else(|| HfError::QuantNotFound {
                repo: info.id.clone(),
                quant: quant.to_owned(),
            })?;
        let plan = DownloadPlan {
            repo: info.id,
            revision: info.revision,
            quant: found.quant,
            files: found.files,
        };
        self.run_download(client, plan).await
    }

    // Continues an unfinished download from the commit it started with
    pub async fn hf_resume(&self, id: &str) -> Result<ModelEntry, HfError> {
        let plan = hf::partial_plan(self.library.dir(), id)
            .ok_or_else(|| HfError::NotFound(id.to_owned()))?;
        let client = self.hf_client().await?;
        self.run_download(client, plan).await
    }

    async fn run_download(
        &self,
        client: HfClient,
        plan: DownloadPlan,
    ) -> Result<ModelEntry, HfError> {
        let (sender, mut cancel) = watch::channel(false);
        let idle = DownloadProgress::new(&plan, 0);
        {
            let mut active = self.download.active.lock().map_err(|_| HfError::Busy)?;
            if active.is_some() {
                return Err(HfError::Busy);
            }
            *active = Some((sender, idle));
        }
        self.download
            .discard
            .store(false, std::sync::atomic::Ordering::SeqCst);
        let _guard = DownloadGuard(&self.download);
        let on_progress = |progress: &DownloadProgress| {
            if let Ok(mut active) = self.download.active.lock()
                && let Some((_, current)) = active.as_mut()
            {
                *current = progress.clone();
            }
            (self.events)(Event::DownloadProgress(progress));
        };
        let result = hf::download(
            &client,
            self.library.dir(),
            &plan,
            &mut cancel,
            self.download.retry,
            &on_progress,
        )
        .await;
        // The download has stopped and released its lock, so its parts can go
        if matches!(result, Err(HfError::Cancelled))
            && self
                .download
                .discard
                .load(std::sync::atomic::Ordering::SeqCst)
        {
            hf::discard(self.library.dir(), &plan.id())?;
        }
        let first = result?;
        let origin = Origin {
            repo: plan.repo,
            revision: plan.revision,
            quant: plan.quant,
        };
        Ok(self.library.record_download(&first, origin)?)
    }

    pub fn hf_active_download(&self) -> Option<DownloadProgress> {
        let active = self.download.active.lock().ok()?;
        active.as_ref().map(|(_, progress)| progress.clone())
    }

    // Stops the running download; its parts are kept for a later resume
    pub fn hf_cancel_download(&self) {
        if let Ok(active) = self.download.active.lock()
            && let Some((sender, _)) = active.as_ref()
        {
            sender.send_replace(true);
        }
    }

    pub fn hf_partial_downloads(&self) -> Vec<PartialDownload> {
        let active = self.hf_active_download().map(|p| p.id);
        hf::list_partials(self.library.dir())
            .into_iter()
            .filter(|p| Some(&p.id) != active.as_ref())
            .collect()
    }

    // Deletes an unfinished download. The running one is stopped first and deletes its own
    // parts once it has, so this returns before they are gone
    pub fn hf_discard_download(&self, id: &str) -> Result<(), HfError> {
        if let Ok(active) = self.download.active.lock()
            && let Some((sender, progress)) = active.as_ref()
            && progress.id == id
        {
            self.download
                .discard
                .store(true, std::sync::atomic::Ordering::SeqCst);
            sender.send_replace(true);
            return Ok(());
        }
        hf::discard(self.library.dir(), id)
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
        allow_unverified: bool,
    ) -> Result<Registry, BackendError> {
        self.backends
            .install(variant, activate, allow_unverified)
            .await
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

// Runs the futures concurrently on this task and keeps their order
async fn futures_join_all<F: std::future::Future>(
    futures: impl IntoIterator<Item = F>,
) -> Vec<F::Output> {
    let mut pending: Vec<std::pin::Pin<Box<F>>> = futures.into_iter().map(Box::pin).collect();
    let mut results: Vec<Option<F::Output>> = pending.iter().map(|_| None).collect();
    std::future::poll_fn(|cx| {
        let mut done = true;
        for (future, result) in pending.iter_mut().zip(results.iter_mut()) {
            if result.is_none() {
                match future.as_mut().poll(cx) {
                    std::task::Poll::Ready(output) => *result = Some(output),
                    std::task::Poll::Pending => done = false,
                }
            }
        }
        if done {
            std::task::Poll::Ready(())
        } else {
            std::task::Poll::Pending
        }
    })
    .await;
    results.into_iter().flatten().collect()
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn same_file(a: &Path, b: &Path) -> bool {
    a == b || matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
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

#[cfg(all(test, unix))]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    fn engine(root: &Path) -> Engine {
        let paths = AppPaths {
            config: root.join("config"),
            data: root.join("data"),
            local_data: root.join("data"),
        };
        Engine::new(&paths, Arc::new(|_| {}), tokio::runtime::Handle::current()).expect("engine")
    }

    #[tokio::test]
    async fn models_in_use_are_not_removed() {
        let root = std::env::temp_dir().join(format!("engine-remove-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let engine = engine(&root);
        let file = engine.library.dir().join("Repo/a.gguf");
        fs::create_dir_all(file.parent().expect("parent")).expect("dir");
        fs::write(&file, b"abc").expect("write");
        let origin = Origin {
            repo: "Org/Repo".into(),
            revision: "abc".into(),
            quant: "Q4_0".into(),
        };
        engine
            .library
            .record_download(&file, origin)
            .expect("record");
        let external = root.join("mine.gguf");
        fs::write(&external, b"xyz").expect("write");
        engine.add_model(&external).expect("add");

        let server = root.join("server.sh");
        fs::write(
            &server,
            "#!/bin/sh\n[ \"$1\" = --help ] && exit\nexec sleep 60\n",
        )
        .expect("write");
        fs::set_permissions(&server, fs::Permissions::from_mode(0o755)).expect("chmod");
        let flags = engine.flags.get(&server).await;
        let config = LaunchConfig {
            context_size: 512,
            placement: Placement {
                gpu_layers: 0,
                total_layers: 1,
                cpu_expert_layers: 0,
                from_disk: false,
            },
            threads: None,
            alias: None,
        };
        for (id, path) in [("a", &file), ("mine", &external)] {
            engine
                .runtime
                .start(
                    &server,
                    path,
                    config.clone(),
                    &flags,
                    Duration::from_secs(60),
                )
                .await
                .expect("start");
            assert!(matches!(
                engine.remove_model(id).await,
                Err(LibraryError::Loaded(_))
            ));
        }
        engine.stop().await;

        let claimed = engine.benchmark.claim().expect("free slot");
        assert!(matches!(
            engine.remove_model("a").await,
            Err(LibraryError::Busy)
        ));
        drop(claimed);
        assert!(file.exists());

        assert!(engine.remove_model("a").await.expect("remove").file_deleted);
        assert!(!file.exists());
        let forgotten = engine.remove_model("mine").await.expect("remove");
        assert!(!forgotten.file_deleted);
        assert!(external.exists());
        fs::remove_dir_all(root).expect("clean");
    }

    #[tokio::test]
    async fn another_process_managing_models_blocks_removal() {
        let root = std::env::temp_dir().join(format!("engine-locked-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("dir");
        let external = root.join("mine.gguf");
        fs::write(&external, b"xyz").expect("write");
        let (server, app) = (engine(&root), engine(&root));
        app.add_model(&external).expect("add");
        server.claim_runtime().expect("claim");
        assert!(matches!(
            app.remove_model("mine").await,
            Err(LibraryError::Locked(_))
        ));
        assert_eq!(app.models().len(), 1);
        fs::remove_dir_all(root).expect("clean");
    }
}
