use serde::Serialize;

// Lowest generation speed of each level, in tokens per second
// About as fast as most people read
pub const INTERACTIVE_MIN_SPEED: f64 = 5.0;
// Slower than reading, but a chat is still possible
pub const USABLE_MIN_SPEED: f64 = 2.0;
// Replies take minutes; anything slower is only for work left running unattended
pub const SLOW_MIN_SPEED: f64 = 0.5;
// A reply of a few paragraphs, used to turn a speed into a waiting time
pub const TYPICAL_REPLY_TOKENS: u32 = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum UsabilityLevel {
    Interactive,
    Usable,
    Slow,
    BatchOnly,
}

// What an estimated speed means in practice
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Usability {
    pub level: UsabilityLevel,
    pub reply_tokens: u32,
    // Generation only, without reading the prompt
    pub reply_seconds: f64,
}

impl Usability {
    pub fn from_speed(tokens_per_second: f64) -> Self {
        let shown = as_shown(tokens_per_second);
        let level = if shown >= INTERACTIVE_MIN_SPEED {
            UsabilityLevel::Interactive
        } else if shown >= USABLE_MIN_SPEED {
            UsabilityLevel::Usable
        } else if shown >= SLOW_MIN_SPEED {
            UsabilityLevel::Slow
        } else {
            UsabilityLevel::BatchOnly
        };
        Self {
            level,
            reply_tokens: TYPICAL_REPLY_TOKENS,
            reply_seconds: f64::from(TYPICAL_REPLY_TOKENS) / tokens_per_second,
        }
    }
}

// Rounded like the number next to the label, so the two never contradict each other
fn as_shown(speed: f64) -> f64 {
    let scale = if speed < 1.0 { 100.0 } else { 10.0 };
    (speed * scale).round() / scale
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_threshold_belongs_to_the_faster_level() {
        for (speed, level) in [
            (100.0, UsabilityLevel::Interactive),
            (5.0, UsabilityLevel::Interactive),
            // Shown as 5.0 and 4.9
            (4.96, UsabilityLevel::Interactive),
            (4.94, UsabilityLevel::Usable),
            (2.0, UsabilityLevel::Usable),
            (1.96, UsabilityLevel::Usable),
            (1.94, UsabilityLevel::Slow),
            (0.5, UsabilityLevel::Slow),
            // Shown as 0.50 and 0.49
            (0.496, UsabilityLevel::Slow),
            (0.494, UsabilityLevel::BatchOnly),
            (0.01, UsabilityLevel::BatchOnly),
        ] {
            assert_eq!(Usability::from_speed(speed).level, level, "{speed} tok/s");
        }
    }

    #[test]
    fn serializes_the_level_and_reply_time() {
        let json = serde_json::to_value(Usability::from_speed(0.4)).expect("json");
        assert_eq!(json["level"], "batchOnly");
        assert_eq!(json["replyTokens"], 200);
        assert_eq!(json["replySeconds"], 500.0);
    }
}
