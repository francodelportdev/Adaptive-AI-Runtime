use serde::{Deserialize, Serialize};
use serde_json::json;

use super::args::LOCALHOST;
use super::error::RuntimeError;
use super::manager::RuntimeManager;
use super::sse::{SseParser, StreamItem, Timings, parse_payload};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ChatRole {
    System,
    User,
    Assistant,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: ChatRole,
    pub content: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "event", content = "data", rename_all = "camelCase")]
pub enum ChatEvent {
    Token {
        text: String,
    },
    #[serde(rename_all = "camelCase")]
    Done {
        finish_reason: Option<String>,
        // Only measured values reported by llama.cpp; absent if the server sent none
        timings: Option<Timings>,
    },
    Cancelled,
}

pub async fn stream_chat(
    manager: &RuntimeManager,
    messages: Vec<ChatMessage>,
    on_event: impl Fn(ChatEvent) -> Result<(), RuntimeError>,
) -> Result<(), RuntimeError> {
    let port = manager.ready_port().await?;
    let cancelled = manager.begin_generation();

    let mut response = manager
        .client
        .post(format!("http://{LOCALHOST}:{port}/v1/chat/completions"))
        .json(&json!({ "messages": messages, "stream": true }))
        .send()
        .await?;
    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        return Err(RuntimeError::Http(format!("{status}: {body}")));
    }

    let mut parser = SseParser::default();
    let mut finish_reason = None;
    let mut timings = None;

    'stream: loop {
        let chunk = tokio::select! {
            _ = cancelled.notified() => {
                on_event(ChatEvent::Cancelled)?;
                return Ok(());
            }
            chunk = response.chunk() => chunk?,
        };
        let Some(chunk) = chunk else { break };

        for payload in parser.feed(&chunk) {
            let item = parse_payload(&payload)
                .map_err(|e| RuntimeError::Http(format!("invalid stream data: {e}")))?;
            match item {
                StreamItem::Done => break 'stream,
                StreamItem::Chunk {
                    content,
                    finish_reason: reason,
                    timings: chunk_timings,
                } => {
                    if let Some(text) = content.filter(|t| !t.is_empty()) {
                        on_event(ChatEvent::Token { text })?;
                    }
                    finish_reason = reason.or(finish_reason);
                    timings = chunk_timings.or(timings);
                }
            }
        }
    }

    on_event(ChatEvent::Done {
        finish_reason,
        timings,
    })
}
