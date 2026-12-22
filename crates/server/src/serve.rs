use std::convert::Infallible;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::Request;
use axum::response::Response;
use http_body::{Frame, SizeHint};
use hyper_util::rt::{TokioExecutor, TokioIo, TokioTimer};
use hyper_util::server::conn::auto::Builder;
use hyper_util::service::TowerToHyperService;
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use tokio::task::JoinSet;
use tower::ServiceExt;

// How long the API waits on a client; see "Timeouts" in docs/api.md
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timeouts {
    // To send the complete request headers, from the moment the connection opens or, on a
    // kept-alive connection, from its first byte; stops clients holding connections half-open
    pub headers: Duration,
    // A connection with no request in progress, including one that never sends anything, is
    // closed after this. Time spent loading a model or streaming an answer does not count
    pub idle: Duration,
    // To send the whole request body, which is at most 2 MB
    pub body: Duration,
    // Until the response starts; loads wait for the model, and non-streamed chats for the
    // whole answer, so this is long. A streamed answer is never cut once it starts
    pub response: Duration,
}

impl Default for Timeouts {
    fn default() -> Self {
        Self {
            headers: Duration::from_secs(10),
            idle: Duration::from_secs(60),
            body: Duration::from_secs(30),
            response: Duration::from_secs(30 * 60),
        }
    }
}

// Like axum::serve, plus header and idle timeouts, which it does not set
pub async fn serve(
    listener: TcpListener,
    router: Router,
    timeouts: Timeouts,
    mut shutdown: oneshot::Receiver<()>,
) {
    let mut builder = Builder::new(TokioExecutor::new());
    builder
        .http1()
        .timer(TokioTimer::new())
        .header_read_timeout(timeouts.headers);
    builder
        .http2()
        .timer(TokioTimer::new())
        .keep_alive_interval(None);
    // Dropping the set when this returns or is aborted ends every open connection
    let mut connections = JoinSet::new();
    let (closing, _) = tokio::sync::watch::channel(false);
    loop {
        let stream = tokio::select! {
            accepted = listener.accept() => match accepted {
                Ok((stream, _)) => stream,
                // e.g. too many open files; try again rather than stop serving
                Err(_) => {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    continue;
                }
            },
            _ = &mut shutdown => break,
            Some(_) = connections.join_next(), if !connections.is_empty() => continue,
        };
        let builder = builder.clone();
        let activity = Arc::new(Activity::new());
        let service = TowerToHyperService::new(tracked(router.clone(), Arc::clone(&activity)));
        let mut closing = closing.subscribe();
        connections.spawn(async move {
            let io = TokioIo::new(stream);
            let connection = builder.serve_connection_with_upgrades(io, service);
            tokio::pin!(connection);
            tokio::select! {
                _ = connection.as_mut() => return,
                // Dropping the connection closes the socket
                () = activity.idle_for(timeouts.idle) => return,
                _ = closing.changed() => connection.as_mut().graceful_shutdown(),
            }
            let _ = connection.await;
        });
    }
    let _ = closing.send(true);
    while connections.join_next().await.is_some() {}
}

// Requests in progress on one connection, and when the last one ended
struct Activity {
    active: AtomicUsize,
    last: Mutex<Instant>,
}

impl Activity {
    fn new() -> Self {
        Self {
            active: AtomicUsize::new(0),
            last: Mutex::new(Instant::now()),
        }
    }

    fn last(&self) -> Instant {
        self.last.lock().map_or_else(|e| *e.into_inner(), |l| *l)
    }

    // Resolves once no request has been in progress for `limit`
    async fn idle_for(&self, limit: Duration) {
        loop {
            let deadline = self.last() + limit;
            if self.active.load(Ordering::Acquire) == 0 && Instant::now() >= deadline {
                return;
            }
            let wake = deadline.max(Instant::now() + Duration::from_millis(100));
            tokio::time::sleep_until(wake.into()).await;
        }
    }
}

// Counts a request as in progress until its response body is finished or dropped
struct InProgress(Arc<Activity>);

impl InProgress {
    fn start(activity: Arc<Activity>) -> Self {
        activity.active.fetch_add(1, Ordering::AcqRel);
        Self(activity)
    }
}

impl Drop for InProgress {
    fn drop(&mut self) {
        if let Ok(mut last) = self.0.last.lock() {
            *last = Instant::now();
        }
        self.0.active.fetch_sub(1, Ordering::AcqRel);
    }
}

struct TrackedBody {
    inner: Body,
    _in_progress: InProgress,
}

impl http_body::Body for TrackedBody {
    type Data = Bytes;
    type Error = axum::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Self::Data>, Self::Error>>> {
        Pin::new(&mut self.inner).poll_frame(cx)
    }

    fn is_end_stream(&self) -> bool {
        self.inner.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        self.inner.size_hint()
    }
}

fn tracked(
    router: Router,
    activity: Arc<Activity>,
) -> impl tower::Service<
    Request<hyper::body::Incoming>,
    Response = Response,
    Error = Infallible,
    Future = impl Future<Output = Result<Response, Infallible>> + Send,
> + Clone {
    tower::service_fn(move |request: Request<hyper::body::Incoming>| {
        let in_progress = InProgress::start(Arc::clone(&activity));
        let router = router.clone();
        async move {
            let response = router.oneshot(request.map(Body::new)).await?;
            Ok(response.map(|inner| {
                Body::new(TrackedBody {
                    inner,
                    _in_progress: in_progress,
                })
            }))
        }
    })
}
