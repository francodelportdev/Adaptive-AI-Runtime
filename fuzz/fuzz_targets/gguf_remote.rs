#![no_main]

use std::io::{Cursor, Read};

use adaptive_runtime_core::hf::MAX_HEADER_BYTES;
use adaptive_runtime_core::model::parse_parts;
use adaptive_runtime_core::recommender::ModelProfile;
use libfuzzer_sys::fuzz_target;

// Remote analysis reads at most MAX_HEADER_BYTES of each part over Range requests and may
// get a split model; the first byte picks where the input is split into two parts
fuzz_target!(|data: &[u8]| {
    let Some((&split, rest)) = data.split_first() else {
        return;
    };
    let at = (rest.len() * usize::from(split) / 255).min(rest.len());
    let (first, second) = rest.split_at(at);
    let part = |bytes: &[u8]| (Cursor::new(bytes.to_vec()).take(MAX_HEADER_BYTES), bytes.len() as u64);
    let mut parts = vec![part(first)];
    if !second.is_empty() {
        parts.push(part(second));
    }
    if let Ok(model) = parse_parts(parts, "org/repo/fuzz.gguf".into()) {
        let _ = ModelProfile::from_parsed(&model);
    }
});
