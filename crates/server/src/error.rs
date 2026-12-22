use adaptive_runtime_core::privacy::Redactor;
use adaptive_runtime_core::recommender::{Plan, RecommendError};
use adaptive_runtime_core::runtime::RuntimeError;
use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};

// An error in OpenAI's format: {"error": {"message", "type", "param", "code"}}
#[derive(Debug)]
pub struct ApiError {
    status: StatusCode,
    kind: &'static str,
    code: &'static str,
    message: String,
    // Runtime-specific details, such as the plan that did not fit
    extra: Option<(&'static str, Value)>,
}

impl ApiError {
    fn new(status: StatusCode, kind: &'static str, code: &'static str, message: String) -> Self {
        Self {
            status,
            kind,
            code,
            message,
            extra: None,
        }
    }

    pub fn invalid_request(code: &'static str, message: impl Into<String>) -> Self {
        Self::new(
            StatusCode::BAD_REQUEST,
            "invalid_request_error",
            code,
            message.into(),
        )
    }

    pub fn unauthorized() -> Self {
        Self::new(
            StatusCode::UNAUTHORIZED,
            "invalid_request_error",
            "invalid_api_key",
            "Missing or invalid API key. Send it as 'Authorization: Bearer <key>'.".into(),
        )
    }

    pub fn model_not_found(id: &str) -> Self {
        Self::new(
            StatusCode::NOT_FOUND,
            "invalid_request_error",
            "model_not_found",
            format!("The model '{id}' does not exist. GET /v1/models lists the available ones."),
        )
    }

    pub fn not_found() -> Self {
        Self::new(
            StatusCode::NOT_FOUND,
            "invalid_request_error",
            "not_found",
            "Unknown endpoint.".into(),
        )
    }

    pub fn does_not_fit(id: &str, plan: &Plan) -> Self {
        let mut error = Self::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_request_error",
            "model_does_not_fit",
            format!("The model '{id}' does not fit in this computer's memory with this context."),
        );
        error.extra = Some(("plan", json!(plan)));
        error
    }

    // Keeps 413 for bodies over the size limit and 408 for bodies sent too slowly; any other
    // malformed body is a 400
    pub fn invalid_body(code: &'static str, rejection: JsonRejection) -> Self {
        let mut error = Self::invalid_request(code, rejection.body_text());
        if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE {
            error.status = StatusCode::PAYLOAD_TOO_LARGE;
            error.code = "body_too_large";
        } else if caused_by_timeout(&rejection) {
            error.status = StatusCode::REQUEST_TIMEOUT;
            error.code = "body_timeout";
        }
        error
    }

    pub fn forbidden(code: &'static str, message: &str) -> Self {
        Self::new(
            StatusCode::FORBIDDEN,
            "invalid_request_error",
            code,
            message.into(),
        )
    }

    pub fn unsupported_media_type() -> Self {
        Self::new(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "invalid_request_error",
            "json_required",
            "POST requests must send 'Content-Type: application/json'.".into(),
        )
    }

    pub fn upstream(message: impl Into<String>) -> Self {
        Self::new(
            StatusCode::BAD_GATEWAY,
            "server_error",
            "llama_server_error",
            message.into(),
        )
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "server_error",
            "internal_error",
            message.into(),
        )
    }
}

impl From<RecommendError> for ApiError {
    fn from(error: RecommendError) -> Self {
        let status = match error {
            RecommendError::InvalidContext => StatusCode::BAD_REQUEST,
            RecommendError::Model(_) | RecommendError::MissingMetadata(_) => {
                StatusCode::UNPROCESSABLE_ENTITY
            }
            _ => StatusCode::INTERNAL_SERVER_ERROR,
        };
        let kind = if status.is_server_error() {
            "server_error"
        } else {
            "invalid_request_error"
        };
        Self::new(status, kind, "plan_failed", error.to_string())
    }
}

impl From<RuntimeError> for ApiError {
    fn from(error: RuntimeError) -> Self {
        let status = match error {
            RuntimeError::Locked(_)
            | RuntimeError::BenchmarkRunning
            | RuntimeError::BackendNotFound
            | RuntimeError::BackendInvalid { .. } => StatusCode::SERVICE_UNAVAILABLE,
            RuntimeError::PlanDoesNotFit => StatusCode::UNPROCESSABLE_ENTITY,
            RuntimeError::Plan(error) => return error.into(),
            _ => StatusCode::INTERNAL_SERVER_ERROR,
        };
        let kind = if status.is_server_error() {
            "server_error"
        } else {
            "invalid_request_error"
        };
        Self::new(status, kind, error.kind(), error.to_string())
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        // Error messages may quote a path; they never need the user name in it
        let mut body = json!({
            "message": Redactor::new().text(&self.message),
            "type": self.kind,
            "param": null,
            "code": self.code,
        });
        if let (Some((name, value)), Some(object)) = (self.extra, body.as_object_mut()) {
            object.insert(name.into(), value);
        }
        (self.status, Json(json!({ "error": body }))).into_response()
    }
}

fn caused_by_timeout(error: &(dyn std::error::Error + 'static)) -> bool {
    let mut current = Some(error);
    while let Some(error) = current {
        if error.is::<tower_http::timeout::TimeoutError>() {
            return true;
        }
        current = error.source();
    }
    false
}
