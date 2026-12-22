#![no_main]

use std::io::Cursor;

use adaptive_runtime_core::model::parse_parts;
use adaptive_runtime_core::recommender::ModelProfile;
use libfuzzer_sys::fuzz_target;

// A whole file opened from disk: header parsing, then the memory profile built from it
fuzz_target!(|data: &[u8]| {
    let parts = [(Cursor::new(data), data.len() as u64)];
    if let Ok(model) = parse_parts(parts, "fuzz.gguf".into()) {
        let _ = ModelProfile::from_parsed(&model);
    }
});
