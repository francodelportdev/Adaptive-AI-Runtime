mod error;
mod guard;
mod routes;
mod serve;
mod state;

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use adaptive_runtime_core::Engine;
use adaptive_runtime_core::runtime::RuntimeError;
use axum::Router;
use axum::extract::{DefaultBodyLimit, Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tower_http::cors::{AllowOrigin, Any, CorsLayer};
use tower_http::timeout::{RequestBodyTimeoutLayer, TimeoutLayer};

pub use adaptive_runtime_core::runtime::LocalApiSettings;
pub use error::ApiError;
pub use serve::Timeouts;

use state::ApiState;

pub const DEFAULT_HOST: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);
pub const DEFAULT_PORT: u16 = 8765;
// Chat requests carry the whole conversation; anything larger is refused unread
const MAX_BODY_BYTES: usize = 2 * 1024 * 1024;
// Open streams may keep connections busy; after this they are cut
const SHUTDOWN_GRACE: Duration = Duration::from_secs(5);

#[derive(Clone, PartialEq, Eq)]
pub struct ServerConfig {
    pub host: IpAddr,
    pub port: u16,
    pub api_key: Option<String>,
    // Browser origins allowed to call the API; none disables CORS
    pub cors_origins: Vec<String>,
    // Full paths and device names in responses; by default the home folder shows as ~
    pub show_paths: bool,
    pub timeouts: Timeouts,
}

// The key never appears in logs or panic messages
impl std::fmt::Debug for ServerConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ServerConfig")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("api_key", &self.api_key.as_ref().map(|_| "<hidden>"))
            .field("cors_origins", &self.cors_origins)
            .field("show_paths", &self.show_paths)
            .field("timeouts", &self.timeouts)
            .finish()
    }
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            host: DEFAULT_HOST,
            port: DEFAULT_PORT,
            api_key: None,
            cors_origins: Vec::new(),
            show_paths: false,
            timeouts: Timeouts::default(),
        }
    }
}

impl ServerConfig {
    fn api_key(&self) -> Option<&str> {
        self.api_key.as_deref().filter(|key| !key.trim().is_empty())
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ServerError {
    #[error("listening on {0} exposes the API to the network, so an API key is required")]
    ApiKeyRequired(IpAddr),
    #[error("invalid CORS origin: {0}")]
    InvalidOrigin(String),
    #[error("could not listen on {addr}: {source}")]
    Bind {
        addr: SocketAddr,
        source: std::io::Error,
    },
    #[error(transparent)]
    Runtime(#[from] RuntimeError),
    #[error("HTTP client error: {0}")]
    Client(#[from] reqwest::Error),
}

impl ServerError {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::ApiKeyRequired(_) => "apiKeyRequired",
            Self::InvalidOrigin(_) => "invalidOrigin",
            Self::Bind { source, .. } if source.kind() == std::io::ErrorKind::AddrInUse => {
                "portInUse"
            }
            Self::Bind { .. } => "bind",
            Self::Runtime(RuntimeError::Locked(_)) => "locked",
            Self::Runtime(_) | Self::Client(_) => "runtime",
        }
    }
}

pub struct LocalServer {
    addr: SocketAddr,
    engine: Arc<Engine>,
    shutdown: Option<oneshot::Sender<()>>,
    task: JoinHandle<()>,
}

impl LocalServer {
    // Claims llama-server for this process until `stop`, so another app or CLI cannot also run one
    pub async fn start(engine: Arc<Engine>, config: ServerConfig) -> Result<Self, ServerError> {
        if !config.host.is_loopback() && config.api_key().is_none() {
            return Err(ServerError::ApiKeyRequired(config.host));
        }
        let router = router(Arc::clone(&engine), &config)?;
        let addr = SocketAddr::new(config.host, config.port);
        let listener = tokio::net::TcpListener::bind(addr)
            .await
            .map_err(|source| ServerError::Bind { addr, source })?;
        let addr = listener
            .local_addr()
            .map_err(|source| ServerError::Bind { addr, source })?;
        engine.claim_runtime()?;

        let (shutdown, signal) = oneshot::channel::<()>();
        let task = tokio::spawn(serve::serve(listener, router, config.timeouts, signal));
        Ok(Self {
            addr,
            engine,
            shutdown: Some(shutdown),
            task,
        })
    }

    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    pub fn base_url(&self) -> String {
        format!("http://{}/v1", self.addr)
    }

    pub async fn stop(mut self) {
        if let Some(shutdown) = self.shutdown.take() {
            let _ = shutdown.send(());
        }
        if tokio::time::timeout(SHUTDOWN_GRACE, &mut self.task)
            .await
            .is_err()
        {
            self.task.abort();
        }
        self.engine.unclaim_runtime().await;
    }
}

pub fn router(engine: Arc<Engine>, config: &ServerConfig) -> Result<Router, ServerError> {
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .no_proxy()
        .build()?;
    let state = Arc::new(ApiState::new(engine, client, config.show_paths));
    let key: Option<Arc<str>> = config.api_key().map(Arc::from);

    let mut router = Router::new()
        .route("/v1/models", get(routes::list_models))
        .route("/v1/chat/completions", post(routes::chat_completions))
        .route("/v1/runtime/hardware", get(routes::hardware))
        .route("/v1/runtime/plan", get(routes::plan))
        .route("/v1/runtime/load", post(routes::load))
        .route("/v1/runtime/unload", post(routes::unload))
        .route("/v1/runtime/status", get(routes::status))
        .fallback(routes::fallback)
        .with_state(state)
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .layer(RequestBodyTimeoutLayer::new(config.timeouts.body))
        .layer(TimeoutLayer::with_status_code(
            StatusCode::REQUEST_TIMEOUT,
            config.timeouts.response,
        ))
        .layer(middleware::from_fn_with_state(key.clone(), authorize))
        .layer(middleware::from_fn_with_state(
            guard::Guard::new(config.host, key.is_some(), &config.cors_origins),
            guard::check,
        ));
    if !config.cors_origins.is_empty() {
        router = router.layer(cors(&config.cors_origins)?);
    }
    Ok(router)
}

fn cors(origins: &[String]) -> Result<CorsLayer, ServerError> {
    let origins = origins
        .iter()
        .map(|origin| {
            HeaderValue::from_str(origin.trim_end_matches('/'))
                .map_err(|_| ServerError::InvalidOrigin(origin.clone()))
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(CorsLayer::new()
        .allow_origin(AllowOrigin::list(origins))
        .allow_methods(Any)
        .allow_headers(Any))
}

async fn authorize(State(key): State<Option<Arc<str>>>, request: Request, next: Next) -> Response {
    if let Some(key) = key {
        let given = request
            .headers()
            .get(header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.strip_prefix("Bearer "));
        if !given.is_some_and(|given| constant_time_eq(given.as_bytes(), key.as_bytes())) {
            return ApiError::unauthorized().into_response();
        }
    }
    next.run(request).await
}

// Takes the same time wherever the first difference is
fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_output_hides_the_key() {
        let config = ServerConfig {
            api_key: Some("sk-very-secret".into()),
            ..ServerConfig::default()
        };
        let printed = format!("{config:?}");
        assert!(!printed.contains("sk-very-secret"), "{printed}");
        assert!(printed.contains("<hidden>"));
    }
}
