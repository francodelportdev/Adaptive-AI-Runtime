use serde::{Deserialize, Serialize};

// Splits a byte stream into SSE `data:` payloads, buffering incomplete lines and UTF-8
#[derive(Debug, Default)]
pub struct SseParser {
    buffer: Vec<u8>,
    data: Vec<String>,
}

impl SseParser {
    pub fn feed(&mut self, chunk: &[u8]) -> Vec<String> {
        self.buffer.extend_from_slice(chunk);
        let mut events = Vec::new();
        while let Some(pos) = self.buffer.iter().position(|&b| b == b'\n') {
            let line: Vec<u8> = self.buffer.drain(..=pos).collect();
            let line = String::from_utf8_lossy(&line);
            let line = line.trim_end_matches(['\n', '\r']);
            if line.is_empty() {
                if !self.data.is_empty() {
                    events.push(self.data.join("\n"));
                    self.data.clear();
                }
            } else if let Some(value) = line.strip_prefix("data:") {
                self.data
                    .push(value.strip_prefix(' ').unwrap_or(value).to_owned());
            }
        }
        events
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Timings {
    #[serde(rename(deserialize = "prompt_n"))]
    pub prompt_tokens: u64,
    #[serde(rename(deserialize = "prompt_per_second"))]
    pub prompt_tokens_per_second: f64,
    #[serde(rename(deserialize = "predicted_n"))]
    pub generated_tokens: u64,
    #[serde(rename(deserialize = "predicted_per_second"))]
    pub generated_tokens_per_second: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum StreamItem {
    Done,
    Chunk {
        content: Option<String>,
        finish_reason: Option<String>,
        timings: Option<Timings>,
    },
}

#[derive(Deserialize)]
struct ChunkJson {
    #[serde(default)]
    choices: Vec<ChoiceJson>,
    timings: Option<Timings>,
}

#[derive(Deserialize)]
struct ChoiceJson {
    delta: Option<DeltaJson>,
    finish_reason: Option<String>,
}

#[derive(Deserialize)]
struct DeltaJson {
    content: Option<String>,
}

pub fn parse_payload(payload: &str) -> Result<StreamItem, serde_json::Error> {
    if payload.trim() == "[DONE]" {
        return Ok(StreamItem::Done);
    }
    let chunk: ChunkJson = serde_json::from_str(payload)?;
    let choice = chunk.choices.into_iter().next();
    Ok(StreamItem::Chunk {
        content: choice
            .as_ref()
            .and_then(|c| c.delta.as_ref())
            .and_then(|d| d.content.clone()),
        finish_reason: choice.and_then(|c| c.finish_reason),
        timings: chunk.timings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_events_across_chunks() {
        let mut parser = SseParser::default();
        assert!(parser.feed(b"data: {\"a\":").is_empty());
        assert_eq!(
            parser.feed(b"1}\n\ndata: [DONE]\n\n"),
            vec!["{\"a\":1}", "[DONE]"]
        );
    }

    #[test]
    fn handles_crlf_and_split_utf8() {
        let mut parser = SseParser::default();
        let bytes = "data: ñ\r\n\r\n".as_bytes();
        // Cut inside the two-byte "ñ"
        assert!(parser.feed(&bytes[..7]).is_empty());
        assert_eq!(parser.feed(&bytes[7..]), vec!["ñ"]);
    }

    #[test]
    fn ignores_comments_and_other_fields() {
        let mut parser = SseParser::default();
        assert_eq!(parser.feed(b": ping\nevent: x\ndata: hi\n\n"), vec!["hi"]);
    }

    #[test]
    fn parses_content_and_timings() {
        let token = r#"{"choices":[{"delta":{"content":"Hel"},"finish_reason":null}]}"#;
        assert_eq!(
            parse_payload(token).ok(),
            Some(StreamItem::Chunk {
                content: Some("Hel".into()),
                finish_reason: None,
                timings: None
            })
        );

        let last = r#"{"choices":[{"delta":{},"finish_reason":"stop"}],"timings":{"prompt_n":12,"prompt_ms":80.0,"prompt_per_second":150.0,"predicted_n":40,"predicted_ms":4000.0,"predicted_per_second":10.0}}"#;
        assert_eq!(
            parse_payload(last).ok(),
            Some(StreamItem::Chunk {
                content: None,
                finish_reason: Some("stop".into()),
                timings: Some(Timings {
                    prompt_tokens: 12,
                    prompt_tokens_per_second: 150.0,
                    generated_tokens: 40,
                    generated_tokens_per_second: 10.0,
                }),
            })
        );
        assert_eq!(parse_payload("[DONE]").ok(), Some(StreamItem::Done));
        assert!(parse_payload("not json").is_err());
    }
}
