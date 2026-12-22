use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use adaptive_runtime_core::Engine;
use adaptive_runtime_core::library::ModelEntry;
use adaptive_runtime_core::privacy::Redactor;
use adaptive_runtime_core::recommender::{Plan, PlanStatus};
use adaptive_runtime_core::runtime::{Endpoint, RuntimeError, RuntimeState};
use serde_json::Value;
use tokio::sync::{Mutex, OwnedRwLockReadGuard, RwLock};

use crate::error::ApiError;

const READY_POLL: Duration = Duration::from_millis(250);

pub struct ApiState {
    pub engine: Arc<Engine>,
    pub client: reqwest::Client,
    // Hides the home folder and device ids in responses, unless full paths were asked for
    pub redactor: Option<Redactor>,
    // Requests hold it for reading while they use the model; loading takes it for writing
    model: Arc<RwLock<()>>,
    // Plan of the last model loaded through the API
    plan: Mutex<Option<(PathBuf, Plan)>>,
}

// Keeps the loaded model in place until the request is done
pub struct ModelUse {
    pub server: Endpoint,
    pub _guard: OwnedRwLockReadGuard<()>,
}

impl ApiState {
    pub fn redact(&self, mut value: Value) -> Value {
        if let Some(redactor) = &self.redactor {
            redactor.json(&mut value);
        }
        value
    }

    pub fn new(engine: Arc<Engine>, client: reqwest::Client, show_paths: bool) -> Self {
        Self {
            engine,
            client,
            redactor: (!show_paths).then(Redactor::new),
            model: Arc::default(),
            plan: Mutex::default(),
        }
    }

    pub fn find_model(&self, id: &str) -> Result<ModelEntry, ApiError> {
        self.engine
            .find_model(id)
            .ok_or_else(|| ApiError::model_not_found(id))
    }

    pub async fn plan(&self, model: &ModelEntry, context: Option<u64>) -> Result<Plan, ApiError> {
        Ok(match context {
            Some(context) => self.engine.evaluate_plan(&model.path, context).await?,
            None => self.engine.recommend_plan(&model.path).await?,
        })
    }

    pub async fn current_plan(&self, path: &Path) -> Option<Plan> {
        let plan = self.plan.lock().await;
        plan.as_ref()
            .filter(|(planned, _)| planned == path)
            .map(|(_, plan)| plan.clone())
    }

    // Loads the model unless it already runs; without a context, any running context is kept
    pub async fn use_model(
        &self,
        model: &ModelEntry,
        context: Option<u64>,
    ) -> Result<ModelUse, ApiError> {
        let guard = Arc::clone(&self.model).write_owned().await;
        if !self.is_loaded(model, context).await {
            let plan = self.plan(model, context).await?;
            if plan.status == PlanStatus::DoesNotFit {
                return Err(ApiError::does_not_fit(&model.id, &plan));
            }
            self.engine
                .start_as(&model.path, plan.context_size, Some(&model.id))
                .await?;
            *self.plan.lock().await = Some((model.path.clone(), plan));
        }
        self.wait_until_ready().await?;
        Ok(ModelUse {
            server: self.engine.server_endpoint().await?,
            _guard: guard.downgrade(),
        })
    }

    pub async fn unload(&self) {
        let _guard = self.model.write().await;
        self.engine.stop().await;
        *self.plan.lock().await = None;
    }

    async fn is_loaded(&self, model: &ModelEntry, context: Option<u64>) -> bool {
        let status = self.engine.status().await;
        let Some(loaded) = status.model else {
            return false;
        };
        let healthy = matches!(
            status.state,
            RuntimeState::Starting | RuntimeState::Loading | RuntimeState::Ready
        );
        healthy
            && same_file(Path::new(&loaded.path), &model.path)
            && context.is_none_or(|c| c == loaded.context_size)
    }

    // The engine's own health timeout ends the wait if llama-server never gets ready
    async fn wait_until_ready(&self) -> Result<(), ApiError> {
        loop {
            let status = self.engine.status().await;
            match status.state {
                RuntimeState::Ready => return Ok(()),
                RuntimeState::Starting | RuntimeState::Loading => {
                    tokio::time::sleep(READY_POLL).await;
                }
                RuntimeState::Error => {
                    let message = status
                        .error
                        .map_or_else(|| "llama-server failed".into(), |e| e.message);
                    return Err(ApiError::upstream(message));
                }
                RuntimeState::Stopped => return Err(RuntimeError::NotRunning.into()),
            }
        }
    }
}

fn same_file(a: &Path, b: &Path) -> bool {
    a == b || matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}
