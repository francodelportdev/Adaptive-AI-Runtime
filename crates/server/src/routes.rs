use std::sync::Arc;

use adaptive_runtime_core::hardware::HardwareInfo;
use adaptive_runtime_core::library::ModelEntry;
use axum::Json;
use axum::body::Body;
use axum::extract::{Query, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use futures_util::StreamExt;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::error::ApiError;
use crate::state::ApiState;

type ApiResult<T> = Result<T, ApiError>;
type AppState = State<Arc<ApiState>>;

const OWNER: &str = "adaptive-runtime";

fn openai_model(model: &ModelEntry) -> Value {
    json!({
        "id": model.id,
        "object": "model",
        "created": model.modified_unix.unwrap_or(0),
        "owned_by": OWNER,
    })
}

pub async fn list_models(State(state): AppState) -> Json<Value> {
    let data: Vec<Value> = state.engine.models().iter().map(openai_model).collect();
    Json(json!({ "object": "list", "data": data }))
}

pub async fn chat_completions(
    State(state): AppState,
    body: Result<Json<Value>, axum::extract::rejection::JsonRejection>,
) -> ApiResult<Response> {
    let Json(body) = body.map_err(|e| ApiError::invalid_body("invalid_json", e))?;
    let id = body
        .get("model")
        .and_then(Value::as_str)
        .ok_or_else(|| ApiError::invalid_request("missing_model", "'model' is required."))?;
    let model = state.find_model(id)?;
    let streaming = body.get("stream").and_then(Value::as_bool) == Some(true);

    let model_use = state.use_model(&model, None).await?;
    let response = model_use
        .server
        .post(&state.client, "/v1/chat/completions")
        .json(&body)
        .send()
        .await
        .map_err(|e| ApiError::upstream(e.to_string()))?;

    let status = StatusCode::from_u16(response.status().as_u16())
        .map_err(|e| ApiError::internal(e.to_string()))?;
    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| HeaderValue::from_bytes(v.as_bytes()).ok())
        .unwrap_or(HeaderValue::from_static("application/json"));

    // Bytes are passed through unchanged; the model stays loaded until the body ends
    let stream = response.bytes_stream();
    let guarded =
        futures_util::stream::unfold((stream, model_use), |(mut stream, model_use)| async move {
            let item = stream.next().await?;
            Some((item, (stream, model_use)))
        });
    let mut builder = Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, content_type);
    if streaming {
        builder = builder.header(header::CACHE_CONTROL, "no-cache");
    }
    builder
        .body(Body::from_stream(guarded))
        .map_err(|e| ApiError::internal(e.to_string()))
}

pub async fn hardware(State(state): AppState) -> ApiResult<Json<Value>> {
    let hardware = tokio::task::spawn_blocking(HardwareInfo::collect)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    let value = serde_json::to_value(hardware).map_err(|e| ApiError::internal(e.to_string()))?;
    Ok(Json(state.redact(value)))
}

#[derive(Deserialize)]
pub struct PlanQuery {
    model: Option<String>,
    context: Option<u64>,
}

// Describes the plan even when it does not fit; loading is what refuses it
pub async fn plan(
    State(state): AppState,
    query: Result<Query<PlanQuery>, axum::extract::rejection::QueryRejection>,
) -> ApiResult<Response> {
    let Query(query) =
        query.map_err(|e| ApiError::invalid_request("invalid_query", e.body_text()))?;
    let id = query
        .model
        .ok_or_else(|| ApiError::invalid_request("missing_model", "'model' is required."))?;
    let model = state.find_model(&id)?;
    let plan = state.plan(&model, query.context).await?;
    Ok(Json(json!({ "model": model.id, "plan": plan })).into_response())
}

#[derive(Deserialize)]
pub struct LoadRequest {
    model: String,
    context: Option<u64>,
}

pub async fn load(
    State(state): AppState,
    body: Result<Json<LoadRequest>, axum::extract::rejection::JsonRejection>,
) -> ApiResult<Json<Value>> {
    let Json(request) = body.map_err(|e| ApiError::invalid_body("invalid_body", e))?;
    let model = state.find_model(&request.model)?;
    drop(state.use_model(&model, request.context).await?);
    Ok(Json(status_body(&state).await))
}

pub async fn unload(State(state): AppState) -> Json<Value> {
    state.unload().await;
    Json(status_body(&state).await)
}

pub async fn status(State(state): AppState) -> Json<Value> {
    Json(status_body(&state).await)
}

async fn status_body(state: &ApiState) -> Value {
    let status = state.engine.status().await;
    let backend = state.engine.backend().await.ok();
    let (model, plan) = match &status.model {
        Some(loaded) => {
            let path = std::path::Path::new(&loaded.path);
            let id = state.engine.find_model_by_path(path).map(|m| m.id);
            let plan = state.current_plan(path).await;
            (
                Some(json!({
                    "id": id,
                    "path": loaded.path,
                    "contextSize": loaded.context_size,
                    "gpuLayers": loaded.gpu_layers,
                    "threads": loaded.threads,
                })),
                plan,
            )
        }
        None => (None, None),
    };
    state.redact(json!({
        "state": status.state,
        "model": model,
        "plan": plan,
        "backend": backend,
        "error": status.error,
    }))
}

pub async fn fallback() -> ApiError {
    ApiError::not_found()
}
