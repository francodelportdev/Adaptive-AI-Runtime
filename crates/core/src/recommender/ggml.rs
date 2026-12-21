// Storage layout of ggml tensor types: elements per block and bytes per block
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlockLayout {
    pub block_size: u64,
    pub bytes_per_block: u64,
}

const fn layout(block_size: u64, bytes_per_block: u64) -> Option<BlockLayout> {
    Some(BlockLayout {
        block_size,
        bytes_per_block,
    })
}

// Values follow ggml's `ggml_type` enum and `type_traits` table
pub fn block_layout(ggml_type: u32) -> Option<BlockLayout> {
    match ggml_type {
        0 => layout(1, 4),      // F32
        1 => layout(1, 2),      // F16
        2 => layout(32, 18),    // Q4_0
        3 => layout(32, 20),    // Q4_1
        6 => layout(32, 22),    // Q5_0
        7 => layout(32, 24),    // Q5_1
        8 => layout(32, 34),    // Q8_0
        9 => layout(32, 36),    // Q8_1
        10 => layout(256, 84),  // Q2_K
        11 => layout(256, 110), // Q3_K
        12 => layout(256, 144), // Q4_K
        13 => layout(256, 176), // Q5_K
        14 => layout(256, 210), // Q6_K
        15 => layout(256, 292), // Q8_K
        16 => layout(256, 66),  // IQ2_XXS
        17 => layout(256, 74),  // IQ2_XS
        18 => layout(256, 98),  // IQ3_XXS
        19 => layout(256, 50),  // IQ1_S
        20 => layout(32, 18),   // IQ4_NL
        21 => layout(256, 110), // IQ3_S
        22 => layout(256, 82),  // IQ2_S
        23 => layout(256, 136), // IQ4_XS
        24 => layout(1, 1),     // I8
        25 => layout(1, 2),     // I16
        26 => layout(1, 4),     // I32
        27 => layout(1, 8),     // I64
        28 => layout(1, 8),     // F64
        29 => layout(256, 56),  // IQ1_M
        30 => layout(1, 2),     // BF16
        34 => layout(256, 54),  // TQ1_0
        35 => layout(256, 66),  // TQ2_0
        39 => layout(32, 17),   // MXFP4
        _ => None,
    }
}

// Types llama.cpp dropped from GGUF files: current builds refuse to load them
pub fn removed_type_name(ggml_type: u32) -> Option<&'static str> {
    Some(match ggml_type {
        4 => "Q4_2",
        5 => "Q4_3",
        31 => "Q4_0_4_4",
        32 => "Q4_0_4_8",
        33 => "Q4_0_8_8",
        36 => "IQ4_NL_4_4",
        37 => "IQ4_NL_4_8",
        38 => "IQ4_NL_8_8",
        _ => return None,
    })
}

pub fn tensor_bytes(ggml_type: u32, elements: u64) -> Option<u64> {
    let layout = block_layout(ggml_type)?;
    elements
        .div_ceil(layout.block_size)
        .checked_mul(layout.bytes_per_block)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_sizes_for_float_and_quantized_types() {
        assert_eq!(tensor_bytes(0, 1000), Some(4000));
        assert_eq!(tensor_bytes(1, 1000), Some(2000));
        assert_eq!(tensor_bytes(30, 1000), Some(2000));
        // 4096 * 4096 Q4_K: 65536 blocks of 144 bytes (4.5 bits per weight)
        assert_eq!(tensor_bytes(12, 4096 * 4096), Some(65_536 * 144));
        assert_eq!(tensor_bytes(8, 64), Some(2 * 34));
        assert_eq!(tensor_bytes(14, 256), Some(210));
    }

    #[test]
    fn rejects_unknown_types() {
        assert_eq!(tensor_bytes(4, 32), None);
        assert_eq!(tensor_bytes(999, 32), None);
        assert_eq!(removed_type_name(31), Some("Q4_0_4_4"));
        assert_eq!(removed_type_name(12), None);
    }
}
