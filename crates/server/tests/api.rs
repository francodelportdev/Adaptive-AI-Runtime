use std::net::{IpAddr, Ipv4Addr};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use adaptive_runtime_core::model::GgufBuilder;
use adaptive_runtime_core::{AppPaths, Engine};
use adaptive_runtime_server::{LocalServer, ServerConfig, ServerError, Timeouts};
use reqwest::StatusCode;
use serde_json::{Value, json};

const FAKE_SERVER: &str = env!("CARGO_BIN_EXE_fake-llama-server");
const KEY: &str = "test-key";

fn gguf(layers: u32, embedding: u32) -> Vec<u8> {
    GgufBuilder::new(3)
        .string("general.architecture", "llama")
        .u32("llama.block_count", layers)
        .u32("llama.context_length", 4096)
        .u32("llama.embedding_length", embedding)
        .u32("llama.attention.head_count", 4)
        .u32("llama.attention.head_count_kv", 4)
        .tensor("token_embd.weight", &[64, 32], 0)
        .tensor("blk.0.attn_q.weight", &[64, 64], 0)
        .build()
}

struct Setup {
    root: PathBuf,
    engine: Arc<Engine>,
}

impl Setup {
    async fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("api-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = AppPaths {
            config: root.join("config"),
            data: root.join("data"),
            local_data: root.join("data"),
        };
        let models = paths.data.join("models");
        std::fs::create_dir_all(&models).expect("models dir");
        std::fs::write(models.join("Tiny Model.gguf"), gguf(1, 64)).expect("tiny");
        // Its KV cache alone needs about 128 GB even at the smallest context
        std::fs::write(models.join("huge.gguf"), gguf(1000, 65536)).expect("huge");
        let engine = Self::engine(&paths);
        engine
            .set_backend_path(Some(FAKE_SERVER.into()))
            .await
            .expect("fake backend");
        Self {
            root,
            engine: Arc::new(engine),
        }
    }

    fn engine(paths: &AppPaths) -> Engine {
        Engine::new(paths, Arc::new(|_| {}), tokio::runtime::Handle::current()).expect("engine")
    }

    fn paths(&self) -> AppPaths {
        AppPaths {
            config: self.root.join("config"),
            data: self.root.join("data"),
            local_data: self.root.join("data"),
        }
    }

    async fn serve(&self, api_key: Option<&str>) -> LocalServer {
        let config = ServerConfig {
            port: 0,
            api_key: api_key.map(str::to_owned),
            ..ServerConfig::default()
        };
        LocalServer::start(Arc::clone(&self.engine), config)
            .await
            .expect("server")
    }

    async fn finish(self, server: LocalServer) {
        server.stop().await;
        self.engine.shutdown().await;
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn url(server: &LocalServer, path: &str) -> String {
    format!("http://{}{path}", server.addr())
}

async fn json_of(response: reqwest::Response) -> (StatusCode, Value) {
    let status = response.status();
    (status, response.json().await.expect("json body"))
}

#[tokio::test(flavor = "multi_thread")]
async fn requires_the_api_key_when_one_is_set() {
    let setup = Setup::new("auth").await;
    let server = setup.serve(Some(KEY)).await;
    let client = reqwest::Client::new();

    let (status, body) = json_of(
        client
            .get(url(&server, "/v1/models"))
            .send()
            .await
            .expect("send"),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["error"]["code"], "invalid_api_key");
    assert_eq!(body["error"]["type"], "invalid_request_error");

    let wrong = client
        .get(url(&server, "/v1/models"))
        .bearer_auth("other")
        .send()
        .await
        .expect("send");
    assert_eq!(wrong.status(), StatusCode::UNAUTHORIZED);

    let (status, body) = json_of(
        client
            .get(url(&server, "/v1/models"))
            .bearer_auth(KEY)
            .send()
            .await
            .expect("send"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["object"], "list");
    let ids: Vec<&str> = body["data"]
        .as_array()
        .expect("data")
        .iter()
        .filter_map(|m| m["id"].as_str())
        .collect();
    // Sorted by file name, where uppercase comes first
    assert_eq!(ids, ["tiny-model", "huge"]);
    setup.finish(server).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn refuses_network_addresses_without_a_key() {
    let setup = Setup::new("bind").await;
    let exposed = |api_key: Option<&str>| ServerConfig {
        host: IpAddr::V4(Ipv4Addr::UNSPECIFIED),
        port: 0,
        api_key: api_key.map(str::to_owned),
        ..ServerConfig::default()
    };
    for key in [None, Some(""), Some("  ")] {
        let result = LocalServer::start(Arc::clone(&setup.engine), exposed(key)).await;
        assert!(matches!(result, Err(ServerError::ApiKeyRequired(_))));
    }
    let server = LocalServer::start(Arc::clone(&setup.engine), exposed(Some(KEY)))
        .await
        .expect("allowed with a key");
    setup.finish(server).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn loads_the_model_and_passes_streams_through() {
    let setup = Setup::new("chat").await;
    let server = setup.serve(None).await;
    let client = reqwest::Client::new();
    let chat = |stream: bool| {
        client
            .post(url(&server, "/v1/chat/completions"))
            .json(&json!({
                "model": "tiny-model",
                "messages": [{ "role": "user", "content": "Hi" }],
                "stream": stream,
            }))
    };

    let response = chat(true).send().await.expect("send");
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers()["content-type"].to_str().ok(),
        Some("text/event-stream")
    );
    let text = response.text().await.expect("body");
    assert!(text.starts_with("data: {"), "{text}");
    assert!(text.contains("\"content\":\" world\""), "{text}");
    assert!(text.trim_end().ends_with("data: [DONE]"), "{text}");

    let (status, body) = json_of(chat(false).send().await.expect("send")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["choices"][0]["message"]["content"], "Hello world");
    assert_eq!(body["model"], "tiny-model");

    let (_, status) = json_of(
        client
            .get(url(&server, "/v1/runtime/status"))
            .send()
            .await
            .expect("send"),
    )
    .await;
    assert_eq!(status["state"], "ready");
    assert_eq!(status["model"]["id"], "tiny-model");
    assert_eq!(status["plan"]["status"], "comfortable");
    // Responses show the home folder as ~ by default
    let backend = adaptive_runtime_core::privacy::Redactor::new().text(FAKE_SERVER);
    assert_eq!(status["backend"]["path"], backend.as_str());

    let (_, status) = json_of(
        client
            .post(url(&server, "/v1/runtime/unload"))
            .json(&json!({}))
            .send()
            .await
            .expect("send"),
    )
    .await;
    assert_eq!(status["state"], "stopped");
    assert!(status["model"].is_null());
    setup.finish(server).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn reports_unknown_models_and_endpoints() {
    let setup = Setup::new("unknown").await;
    let server = setup.serve(None).await;
    let client = reqwest::Client::new();

    let (status, body) = json_of(
        client
            .post(url(&server, "/v1/chat/completions"))
            .json(&json!({ "model": "missing", "messages": [] }))
            .send()
            .await
            .expect("send"),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["error"]["code"], "model_not_found");

    let (status, body) = json_of(
        client
            .post(url(&server, "/v1/chat/completions"))
            .json(&json!({ "messages": [] }))
            .send()
            .await
            .expect("send"),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"]["code"], "missing_model");

    let (status, body) = json_of(
        client
            .get(url(&server, "/v1/runtime/plan?model=missing"))
            .send()
            .await
            .expect("send"),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["error"]["code"], "model_not_found");

    let (status, _) = json_of(
        client
            .get(url(&server, "/v2/nothing"))
            .send()
            .await
            .expect("send"),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(setup.engine.status().await.model.is_none());
    setup.finish(server).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn refuses_models_that_do_not_fit() {
    let setup = Setup::new("fit").await;
    let server = setup.serve(None).await;
    let client = reqwest::Client::new();

    let (status, body) = json_of(
        client
            .get(url(&server, "/v1/runtime/plan?model=huge"))
            .send()
            .await
            .expect("send"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["plan"]["status"], "doesNotFit");

    for response in [
        client
            .post(url(&server, "/v1/runtime/load"))
            .json(&json!({ "model": "huge" })),
        client
            .post(url(&server, "/v1/chat/completions"))
            .json(&json!({ "model": "huge", "messages": [] })),
    ] {
        let (status, body) = json_of(response.send().await.expect("send")).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(body["error"]["code"], "model_does_not_fit");
        assert!(
            !body["error"]["plan"]["reasons"]
                .as_array()
                .expect("reasons")
                .is_empty()
        );
    }
    assert!(setup.engine.status().await.model.is_none());
    setup.finish(server).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn only_one_process_manages_llama_server() {
    let setup = Setup::new("lock").await;
    let server = setup.serve(None).await;

    // A second engine on the same data dir stands in for another process
    let other = Arc::new(Setup::engine(&setup.paths()));
    let result = LocalServer::start(
        Arc::clone(&other),
        ServerConfig {
            port: 0,
            ..ServerConfig::default()
        },
    )
    .await;
    let error = result.err().expect("locked");
    assert_eq!(error.kind(), "locked");
    assert!(
        error.to_string().contains("managed by another process"),
        "{error}"
    );
    let model = Path::new(&setup.root).join("data/models/Tiny Model.gguf");
    assert_eq!(
        other.start(&model, 512).await.err().map(|e| e.kind()),
        Some("locked")
    );

    setup.finish(server).await;
    let server = LocalServer::start(
        Arc::clone(&other),
        ServerConfig {
            port: 0,
            ..ServerConfig::default()
        },
    )
    .await
    .expect("free after the first one stopped");
    server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn allows_only_configured_origins() {
    let setup = Setup::new("cors").await;
    let client = reqwest::Client::new();
    let preflight = |server: &LocalServer, origin: &str| {
        client
            .request(reqwest::Method::OPTIONS, url(server, "/v1/models"))
            .header("Origin", origin)
            .header("Access-Control-Request-Method", "GET")
            .send()
    };
    let allowed = |response: &reqwest::Response| {
        response
            .headers()
            .get("access-control-allow-origin")
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned)
    };

    let server = setup.serve(None).await;
    let response = preflight(&server, "http://localhost:3000")
        .await
        .expect("send");
    assert_eq!(allowed(&response), None);
    server.stop().await;

    let config = ServerConfig {
        port: 0,
        api_key: Some(KEY.into()),
        cors_origins: vec!["http://localhost:3000/".into()],
        ..ServerConfig::default()
    };
    let server = LocalServer::start(Arc::clone(&setup.engine), config)
        .await
        .expect("server");
    // Preflight requests carry no credentials, so they pass before the key check
    let response = preflight(&server, "http://localhost:3000")
        .await
        .expect("send");
    assert_eq!(allowed(&response).as_deref(), Some("http://localhost:3000"));
    let response = preflight(&server, "http://evil.example")
        .await
        .expect("send");
    assert_eq!(allowed(&response), None);
    setup.finish(server).await;
}

#[tokio::test]
async fn refuses_rebinding_and_cross_site_requests() {
    let setup = Setup::new("guard").await;
    let server = setup.serve(None).await;
    let client = reqwest::Client::new();
    let code = |response: reqwest::Response| async move {
        let (status, body) = json_of(response).await;
        (
            status,
            body["error"]["code"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
        )
    };

    // DNS rebinding: an attacker's name resolved to 127.0.0.1
    let rebound = client
        .get(url(&server, "/v1/models"))
        .header("Host", format!("attacker.example:{}", server.addr().port()))
        .send()
        .await
        .expect("send");
    assert_eq!(
        code(rebound).await,
        (StatusCode::FORBIDDEN, "invalid_host".into())
    );
    let localhost = client
        .get(url(&server, "/v1/models"))
        .header("Host", format!("localhost:{}", server.addr().port()))
        .send()
        .await
        .expect("send");
    assert_eq!(localhost.status(), StatusCode::OK);

    // A page's "simple" POST skips the CORS preflight: text/plain, or no body at all
    let text = client
        .post(url(&server, "/v1/chat/completions"))
        .header("Content-Type", "text/plain")
        .body(r#"{"model": "tiny-model", "messages": []}"#)
        .send()
        .await
        .expect("send");
    assert_eq!(
        code(text).await,
        (StatusCode::UNSUPPORTED_MEDIA_TYPE, "json_required".into())
    );
    let empty = client
        .post(url(&server, "/v1/runtime/unload"))
        .send()
        .await
        .expect("send");
    assert_eq!(empty.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
    let foreign = client
        .post(url(&server, "/v1/runtime/unload"))
        .header("Origin", "http://evil.example")
        .json(&json!({}))
        .send()
        .await
        .expect("send");
    assert_eq!(
        code(foreign).await,
        (StatusCode::FORBIDDEN, "origin_not_allowed".into())
    );

    let huge = client
        .post(url(&server, "/v1/chat/completions"))
        .json(&json!({ "model": "tiny-model", "messages": [{ "role": "user", "content": "x".repeat(3 << 20) }] }))
        .send()
        .await
        .expect("send");
    assert_eq!(huge.status(), StatusCode::PAYLOAD_TOO_LARGE);
    setup.finish(server).await;
}

#[tokio::test]
async fn hides_the_home_folder_unless_asked() {
    let Some(home) = std::env::var_os("HOME").filter(|h| h.len() > 1) else {
        return;
    };
    let setup = Setup::new("redact").await;
    // A model inside the home folder, registered from there
    let dir = PathBuf::from(&home).join(format!(".adaptive-redact-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    let file = dir.join("home-model.gguf");
    std::fs::write(&file, gguf(1, 64)).expect("model");
    setup.engine.add_model(&file).expect("add");
    let client = reqwest::Client::new();
    let home = home.to_string_lossy().into_owned();

    for show_paths in [false, true] {
        let config = ServerConfig {
            port: 0,
            show_paths,
            ..ServerConfig::default()
        };
        let server = LocalServer::start(Arc::clone(&setup.engine), config)
            .await
            .expect("server");
        let (status, body) = json_of(
            client
                .post(url(&server, "/v1/runtime/load"))
                .json(&json!({ "model": "home-model" }))
                .send()
                .await
                .expect("send"),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let text = body.to_string();
        assert_eq!(text.contains(&home), show_paths, "{text}");
        if !show_paths {
            assert!(text.contains("~/.adaptive-redact-test-"), "{text}");
        }
        server.stop().await;
    }
    let _ = std::fs::remove_dir_all(&dir);
    setup.engine.stop().await;
    let _ = std::fs::remove_dir_all(&setup.root);
}

// Reads until the server closes the connection or `limit` passes; None if it stayed open
async fn read_until_closed(stream: &mut tokio::net::TcpStream, limit: Duration) -> Option<String> {
    use tokio::io::AsyncReadExt;
    let mut received = Vec::new();
    let read = tokio::time::timeout(limit, stream.read_to_end(&mut received)).await;
    match read {
        Ok(_) => Some(String::from_utf8_lossy(&received).into_owned()),
        Err(_) => None,
    }
}

#[tokio::test]
async fn closes_slow_and_stalled_connections() {
    use tokio::io::AsyncWriteExt;
    use tokio::net::TcpStream;

    let setup = Setup::new("timeouts").await;
    let timeouts = Timeouts {
        headers: Duration::from_millis(300),
        idle: Duration::from_millis(300),
        body: Duration::from_millis(300),
        ..Timeouts::default()
    };
    let server = LocalServer::start(
        Arc::clone(&setup.engine),
        ServerConfig {
            port: 0,
            timeouts,
            ..ServerConfig::default()
        },
    )
    .await
    .expect("server");
    let limit = Duration::from_secs(5);

    // Headers that never end
    let mut slow = TcpStream::connect(server.addr()).await.expect("connect");
    slow.write_all(b"GET /v1/models HTTP/1.1\r\nHost: localhost\r\n")
        .await
        .expect("write");
    assert!(
        read_until_closed(&mut slow, limit).await.is_some(),
        "headers"
    );

    // A connection that never sends anything
    let mut silent = TcpStream::connect(server.addr()).await.expect("connect");
    assert!(
        read_until_closed(&mut silent, limit).await.is_some(),
        "silent"
    );

    // A kept-alive connection that goes quiet after its first request
    let mut idle = TcpStream::connect(server.addr()).await.expect("connect");
    idle.write_all(b"GET /v1/models HTTP/1.1\r\nHost: localhost\r\n\r\n")
        .await
        .expect("write");
    let answer = read_until_closed(&mut idle, limit).await.expect("closed");
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    assert!(answer.contains("\"object\""), "{answer}");

    // A body that stops halfway
    let mut stalled = TcpStream::connect(server.addr()).await.expect("connect");
    stalled
        .write_all(
            b"POST /v1/runtime/load HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: 100\r\n\r\n{\"model\"",
        )
        .await
        .expect("write");
    let answer = read_until_closed(&mut stalled, limit)
        .await
        .expect("closed");
    assert!(answer.starts_with("HTTP/1.1 408"), "{answer}");
    assert!(answer.contains("body_timeout"), "{answer}");

    // A load longer than the idle limit is not cut: only time between requests counts
    let started = std::time::Instant::now();
    let (status, body) = json_of(
        reqwest::Client::new()
            .post(url(&server, "/v1/runtime/load"))
            .json(&json!({ "model": "tiny-model" }))
            .send()
            .await
            .expect("send"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    eprintln!("load took {:?}", started.elapsed());

    setup.finish(server).await;
}
