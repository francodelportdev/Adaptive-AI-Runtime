// Answers like llama-server: --version, --list-devices, /health and chat completions
use std::net::SocketAddr;

use axum::Json;
use axum::Router;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use serde_json::{Value, json};

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--version") {
        println!("version: 1 (fake)");
        return;
    }
    if args.iter().any(|a| a == "--list-devices") {
        println!("Available devices:");
        return;
    }
    let port: u16 = args
        .iter()
        .position(|a| a == "--port")
        .and_then(|i| args.get(i + 1))
        .and_then(|p| p.parse().ok())
        .unwrap_or_else(|| std::process::exit(2));
    let router = Router::new()
        .route("/health", get(|| async { Json(json!({ "status": "ok" })) }))
        .route("/v1/chat/completions", post(chat));
    let Ok(listener) =
        tokio::net::TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], port))).await
    else {
        std::process::exit(3);
    };
    let _ = axum::serve(listener, router).await;
}

async fn chat(headers: HeaderMap, Json(body): Json<Value>) -> axum::response::Response {
    // Like llama-server started with LLAMA_API_KEY: no key, no answer
    let expected = std::env::var("LLAMA_API_KEY")
        .ok()
        .filter(|k| k.len() >= 32);
    let sent = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "));
    if expected.is_none() || sent != expected.as_deref() {
        return (StatusCode::UNAUTHORIZED, "Invalid API Key").into_response();
    }
    // Like llama-server, reports the --alias it was started with, whatever the request says
    let model = std::env::args()
        .skip_while(|a| a != "--alias")
        .nth(1)
        .map_or(Value::Null, Value::String);
    if body.get("stream").and_then(Value::as_bool) == Some(true) {
        let chunk = |content: &str| json!({ "object": "chat.completion.chunk", "model": model, "choices": [{ "index": 0, "delta": { "content": content } }] });
        let text = format!(
            "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
            chunk("Hello"),
            chunk(" world")
        );
        return ([(header::CONTENT_TYPE, "text/event-stream")], text).into_response();
    }
    Json(json!({
        "object": "chat.completion",
        "model": model,
        "choices": [{ "index": 0, "message": { "role": "assistant", "content": "Hello world" }, "finish_reason": "stop" }],
    }))
    .into_response()
}
