use std::collections::HashMap;
use std::io::{BufReader, Read};

use super::error::ModelError;

const MAGIC: [u8; 4] = *b"GGUF";
const SUPPORTED_VERSIONS: [u32; 2] = [2, 3];

// Sanity limits so a corrupt header cannot trigger huge allocations
const MAX_STRING_LEN: u64 = 64 * 1024 * 1024;
const MAX_COUNT: u64 = 10_000_000;
const MAX_DIMS: u32 = 8;
// llama.cpp writes flat arrays; each nested one costs stack, so a crafted file could abort the
// whole process with a few MB of one-item arrays
const MAX_ARRAY_DEPTH: u32 = 4;
// Arrays longer than this keep only their length (e.g. tokenizer vocab)
const MAX_STORED_ARRAY_LEN: u64 = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueType {
    U8,
    I8,
    U16,
    I16,
    U32,
    I32,
    F32,
    Bool,
    String,
    Array,
    U64,
    I64,
    F64,
}

impl ValueType {
    fn from_id(id: u32) -> Result<Self, ModelError> {
        Ok(match id {
            0 => Self::U8,
            1 => Self::I8,
            2 => Self::U16,
            3 => Self::I16,
            4 => Self::U32,
            5 => Self::I32,
            6 => Self::F32,
            7 => Self::Bool,
            8 => Self::String,
            9 => Self::Array,
            10 => Self::U64,
            11 => Self::I64,
            12 => Self::F64,
            _ => return Err(ModelError::Corrupt(format!("unknown value type {id}"))),
        })
    }

    fn fixed_size(self) -> Option<u64> {
        match self {
            Self::U8 | Self::I8 | Self::Bool => Some(1),
            Self::U16 | Self::I16 => Some(2),
            Self::U32 | Self::I32 | Self::F32 => Some(4),
            Self::U64 | Self::I64 | Self::F64 => Some(8),
            Self::String | Self::Array => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum MetadataValue {
    U8(u8),
    I8(i8),
    U16(u16),
    I16(i16),
    U32(u32),
    I32(i32),
    F32(f32),
    Bool(bool),
    String(String),
    U64(u64),
    I64(i64),
    F64(f64),
    Array {
        item_type: ValueType,
        len: u64,
        // None when the array was too large to keep
        items: Option<Vec<MetadataValue>>,
    },
}

impl MetadataValue {
    pub fn as_u64(&self) -> Option<u64> {
        match *self {
            Self::U8(v) => Some(v.into()),
            Self::U16(v) => Some(v.into()),
            Self::U32(v) => Some(v.into()),
            Self::U64(v) => Some(v),
            Self::I8(v) => u64::try_from(v).ok(),
            Self::I16(v) => u64::try_from(v).ok(),
            Self::I32(v) => u64::try_from(v).ok(),
            Self::I64(v) => u64::try_from(v).ok(),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(s) => Some(s),
            _ => None,
        }
    }

    pub fn array_len(&self) -> Option<u64> {
        match self {
            Self::Array { len, .. } => Some(*len),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TensorInfo {
    pub name: String,
    pub shape: Vec<u64>,
    pub ggml_type: u32,
}

impl TensorInfo {
    pub fn element_count(&self) -> Option<u64> {
        self.shape
            .iter()
            .try_fold(1u64, |acc, &d| acc.checked_mul(d))
    }
}

#[derive(Debug)]
pub struct GgufHeader {
    pub version: u32,
    pub metadata: HashMap<String, MetadataValue>,
    pub tensors: Vec<TensorInfo>,
}

impl GgufHeader {
    pub fn get(&self, key: &str) -> Option<&MetadataValue> {
        self.metadata.get(key)
    }
}

pub fn read_header<R: Read>(reader: R) -> Result<GgufHeader, ModelError> {
    let mut r = GgufReader {
        inner: BufReader::new(reader),
        depth: 0,
    };

    let mut magic = [0u8; 4];
    r.inner.read_exact(&mut magic).map_err(|e| match e.kind() {
        std::io::ErrorKind::UnexpectedEof => ModelError::NotGguf,
        _ => e.into(),
    })?;
    if magic != MAGIC {
        return Err(ModelError::NotGguf);
    }

    let version = r.u32()?;
    if !SUPPORTED_VERSIONS.contains(&version) {
        return Err(ModelError::UnsupportedVersion(version));
    }

    let tensor_count = r.count("tensor count")?;
    let kv_count = r.count("metadata count")?;

    let mut metadata = HashMap::new();
    for _ in 0..kv_count {
        let key = r.string()?;
        let value_type = ValueType::from_id(r.u32()?)?;
        let value = r.value(value_type)?;
        metadata.insert(key, value);
    }

    let mut tensors = Vec::new();
    for _ in 0..tensor_count {
        let name = r.string()?;
        let n_dims = r.u32()?;
        if n_dims > MAX_DIMS {
            return Err(ModelError::Corrupt(format!(
                "tensor {name} has {n_dims} dimensions"
            )));
        }
        let shape = (0..n_dims).map(|_| r.u64()).collect::<Result<_, _>>()?;
        let ggml_type = r.u32()?;
        let _offset = r.u64()?;
        tensors.push(TensorInfo {
            name,
            shape,
            ggml_type,
        });
    }

    Ok(GgufHeader {
        version,
        metadata,
        tensors,
    })
}

struct GgufReader<R> {
    inner: BufReader<R>,
    // Arrays open around the value being read
    depth: u32,
}

impl<R: Read> GgufReader<R> {
    fn bytes<const N: usize>(&mut self) -> Result<[u8; N], ModelError> {
        let mut buf = [0u8; N];
        self.inner.read_exact(&mut buf)?;
        Ok(buf)
    }

    fn u32(&mut self) -> Result<u32, ModelError> {
        Ok(u32::from_le_bytes(self.bytes()?))
    }

    fn u64(&mut self) -> Result<u64, ModelError> {
        Ok(u64::from_le_bytes(self.bytes()?))
    }

    fn count(&mut self, what: &str) -> Result<u64, ModelError> {
        let value = self.u64()?;
        if value > MAX_COUNT {
            return Err(ModelError::Corrupt(format!("{what} {value} is too large")));
        }
        Ok(value)
    }

    fn string_len(&mut self) -> Result<u64, ModelError> {
        let len = self.u64()?;
        if len > MAX_STRING_LEN {
            return Err(ModelError::Corrupt(format!(
                "string length {len} is too large"
            )));
        }
        Ok(len)
    }

    fn string(&mut self) -> Result<String, ModelError> {
        let len = self.string_len()?;
        let mut buf = Vec::new();
        let read = (&mut self.inner).take(len).read_to_end(&mut buf)?;
        if (read as u64) < len {
            return Err(ModelError::Truncated);
        }
        Ok(String::from_utf8_lossy(&buf).into_owned())
    }

    fn skip(&mut self, bytes: u64) -> Result<(), ModelError> {
        // Skipping through the buffer keeps EOF detection for truncated files
        let copied = std::io::copy(&mut (&mut self.inner).take(bytes), &mut std::io::sink())?;
        if copied < bytes {
            return Err(ModelError::Truncated);
        }
        Ok(())
    }

    fn value(&mut self, value_type: ValueType) -> Result<MetadataValue, ModelError> {
        Ok(match value_type {
            ValueType::U8 => MetadataValue::U8(u8::from_le_bytes(self.bytes()?)),
            ValueType::I8 => MetadataValue::I8(i8::from_le_bytes(self.bytes()?)),
            ValueType::U16 => MetadataValue::U16(u16::from_le_bytes(self.bytes()?)),
            ValueType::I16 => MetadataValue::I16(i16::from_le_bytes(self.bytes()?)),
            ValueType::U32 => MetadataValue::U32(self.u32()?),
            ValueType::I32 => MetadataValue::I32(i32::from_le_bytes(self.bytes()?)),
            ValueType::F32 => MetadataValue::F32(f32::from_le_bytes(self.bytes()?)),
            ValueType::Bool => MetadataValue::Bool(self.bytes::<1>()?[0] != 0),
            ValueType::String => MetadataValue::String(self.string()?),
            ValueType::U64 => MetadataValue::U64(self.u64()?),
            ValueType::I64 => MetadataValue::I64(i64::from_le_bytes(self.bytes()?)),
            ValueType::F64 => MetadataValue::F64(f64::from_le_bytes(self.bytes()?)),
            ValueType::Array => self.array()?,
        })
    }

    fn array(&mut self) -> Result<MetadataValue, ModelError> {
        if self.depth >= MAX_ARRAY_DEPTH {
            return Err(ModelError::Corrupt(format!(
                "arrays nested more than {MAX_ARRAY_DEPTH} deep"
            )));
        }
        self.depth += 1;
        let array = self.array_items();
        self.depth -= 1;
        array
    }

    fn array_items(&mut self) -> Result<MetadataValue, ModelError> {
        let item_type = ValueType::from_id(self.u32()?)?;
        let len = self.u64()?;

        if len <= MAX_STORED_ARRAY_LEN {
            let items = (0..len)
                .map(|_| self.value(item_type))
                .collect::<Result<_, _>>()?;
            return Ok(MetadataValue::Array {
                item_type,
                len,
                items: Some(items),
            });
        }

        match item_type.fixed_size() {
            Some(size) => {
                let bytes = len
                    .checked_mul(size)
                    .ok_or_else(|| ModelError::Corrupt("array size overflows".into()))?;
                self.skip(bytes)?;
            }
            None => {
                if len > MAX_COUNT {
                    return Err(ModelError::Corrupt(format!(
                        "array length {len} is too large"
                    )));
                }
                for _ in 0..len {
                    self.skip_value(item_type)?;
                }
            }
        }
        Ok(MetadataValue::Array {
            item_type,
            len,
            items: None,
        })
    }

    fn skip_value(&mut self, value_type: ValueType) -> Result<(), ModelError> {
        match value_type.fixed_size() {
            Some(size) => self.skip(size),
            None if value_type == ValueType::String => {
                let len = self.string_len()?;
                self.skip(len)
            }
            None => self.array().map(|_| ()),
        }
    }
}

#[cfg(any(test, feature = "test-support"))]
pub mod test_support {
    // Builds minimal GGUF files in memory for tests
    pub struct GgufBuilder {
        version: u32,
        metadata: Vec<u8>,
        kv_count: u64,
        tensors: Vec<u8>,
        tensor_count: u64,
    }

    impl GgufBuilder {
        pub fn new(version: u32) -> Self {
            Self {
                version,
                metadata: Vec::new(),
                kv_count: 0,
                tensors: Vec::new(),
                tensor_count: 0,
            }
        }

        fn key(&mut self, key: &str, type_id: u32) {
            write_string(&mut self.metadata, key);
            self.metadata.extend(type_id.to_le_bytes());
            self.kv_count += 1;
        }

        pub fn string(mut self, key: &str, value: &str) -> Self {
            self.key(key, 8);
            write_string(&mut self.metadata, value);
            self
        }

        pub fn u32(mut self, key: &str, value: u32) -> Self {
            self.key(key, 4);
            self.metadata.extend(value.to_le_bytes());
            self
        }

        pub fn u64(mut self, key: &str, value: u64) -> Self {
            self.key(key, 10);
            self.metadata.extend(value.to_le_bytes());
            self
        }

        pub fn f32(mut self, key: &str, value: f32) -> Self {
            self.key(key, 6);
            self.metadata.extend(value.to_le_bytes());
            self
        }

        pub fn bool(mut self, key: &str, value: bool) -> Self {
            self.key(key, 7);
            self.metadata.push(u8::from(value));
            self
        }

        pub fn string_array(mut self, key: &str, values: &[&str]) -> Self {
            self.key(key, 9);
            self.metadata.extend(8u32.to_le_bytes());
            self.metadata.extend((values.len() as u64).to_le_bytes());
            for value in values {
                write_string(&mut self.metadata, value);
            }
            self
        }

        pub fn i32_array(mut self, key: &str, values: &[i32]) -> Self {
            self.key(key, 9);
            self.metadata.extend(5u32.to_le_bytes());
            self.metadata.extend((values.len() as u64).to_le_bytes());
            for value in values {
                self.metadata.extend(value.to_le_bytes());
            }
            self
        }

        // A small mixture-of-experts model: 2 layers of 8 experts, 2 used per token. Each layer
        // holds 64 KiB of attention and 3 × 512 KiB of experts, all F32
        pub fn moe() -> Self {
            let mut builder = Self::new(3)
                .string("general.architecture", "qwen3moe")
                .u32("qwen3moe.block_count", 2)
                .u32("qwen3moe.context_length", 4096)
                .u32("qwen3moe.embedding_length", 128)
                .u32("qwen3moe.attention.head_count", 4)
                .u32("qwen3moe.attention.head_count_kv", 4)
                .u32("qwen3moe.expert_count", 8)
                .u32("qwen3moe.expert_used_count", 2)
                .tensor("token_embd.weight", &[128, 256], 0);
            for layer in 0..2 {
                builder = builder.tensor(&format!("blk.{layer}.attn_q.weight"), &[128, 128], 0);
                for kind in ["gate", "up", "down"] {
                    builder = builder.tensor(
                        &format!("blk.{layer}.ffn_{kind}_exps.weight"),
                        &[128, 128, 8],
                        0,
                    );
                }
            }
            builder
        }

        pub fn tensor(mut self, name: &str, shape: &[u64], ggml_type: u32) -> Self {
            write_string(&mut self.tensors, name);
            self.tensors.extend((shape.len() as u32).to_le_bytes());
            for dim in shape {
                self.tensors.extend(dim.to_le_bytes());
            }
            self.tensors.extend(ggml_type.to_le_bytes());
            self.tensors.extend(0u64.to_le_bytes());
            self.tensor_count += 1;
            self
        }

        pub fn build(self) -> Vec<u8> {
            let mut out = b"GGUF".to_vec();
            out.extend(self.version.to_le_bytes());
            out.extend(self.tensor_count.to_le_bytes());
            out.extend(self.kv_count.to_le_bytes());
            out.extend(self.metadata);
            out.extend(self.tensors);
            out
        }
    }

    fn write_string(out: &mut Vec<u8>, value: &str) {
        out.extend((value.len() as u64).to_le_bytes());
        out.extend(value.as_bytes());
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::test_support::GgufBuilder;
    use super::*;

    fn parse(bytes: Vec<u8>) -> Result<GgufHeader, ModelError> {
        read_header(Cursor::new(bytes))
    }

    #[test]
    fn parses_metadata_and_tensors() {
        let bytes = GgufBuilder::new(3)
            .string("general.architecture", "llama")
            .u32("llama.block_count", 32)
            .u64("big", u64::MAX)
            .f32("rope", 1.5)
            .bool("flag", true)
            .i32_array("small", &[1, -2, 3])
            .tensor("token_embd.weight", &[4096, 32000], 12)
            .build();

        let header = parse(bytes).expect("valid file");
        assert_eq!(header.version, 3);
        assert_eq!(
            header
                .get("general.architecture")
                .and_then(MetadataValue::as_str),
            Some("llama")
        );
        assert_eq!(
            header
                .get("llama.block_count")
                .and_then(MetadataValue::as_u64),
            Some(32)
        );
        assert_eq!(
            header.get("big").and_then(MetadataValue::as_u64),
            Some(u64::MAX)
        );
        assert_eq!(header.get("rope"), Some(&MetadataValue::F32(1.5)));
        assert_eq!(header.get("flag"), Some(&MetadataValue::Bool(true)));
        assert_eq!(
            header.get("small"),
            Some(&MetadataValue::Array {
                item_type: ValueType::I32,
                len: 3,
                items: Some(vec![
                    MetadataValue::I32(1),
                    MetadataValue::I32(-2),
                    MetadataValue::I32(3)
                ]),
            })
        );
        assert_eq!(header.tensors.len(), 1);
        assert_eq!(header.tensors[0].shape, vec![4096, 32000]);
        assert_eq!(header.tensors[0].element_count(), Some(4096 * 32000));
    }

    #[test]
    fn keeps_only_length_of_large_arrays() {
        let vocab: Vec<String> = (0..1000).map(|i| format!("tok{i}")).collect();
        let refs: Vec<&str> = vocab.iter().map(String::as_str).collect();
        let large_ints: Vec<i32> = (0..500).collect();
        let bytes = GgufBuilder::new(3)
            .string_array("tokenizer.ggml.tokens", &refs)
            .i32_array("tokenizer.ggml.token_type", &large_ints)
            .string("after", "still parsed")
            .build();

        let header = parse(bytes).expect("valid file");
        assert_eq!(
            header.get("tokenizer.ggml.tokens"),
            Some(&MetadataValue::Array {
                item_type: ValueType::String,
                len: 1000,
                items: None
            })
        );
        assert_eq!(
            header
                .get("tokenizer.ggml.token_type")
                .and_then(MetadataValue::array_len),
            Some(500)
        );
        assert_eq!(
            header.get("after").and_then(MetadataValue::as_str),
            Some("still parsed")
        );
    }

    #[test]
    fn accepts_version_2() {
        let bytes = GgufBuilder::new(2).string("general.name", "x").build();
        assert_eq!(parse(bytes).expect("valid file").version, 2);
    }

    #[test]
    fn rejects_other_versions() {
        let bytes = GgufBuilder::new(1).build();
        assert!(matches!(
            parse(bytes),
            Err(ModelError::UnsupportedVersion(1))
        ));
    }

    #[test]
    fn rejects_non_gguf_files() {
        assert!(matches!(
            parse(b"PK\x03\x04 zip data".to_vec()),
            Err(ModelError::NotGguf)
        ));
        assert!(matches!(parse(b"GG".to_vec()), Err(ModelError::NotGguf)));
    }

    #[test]
    fn reports_truncated_files() {
        let bytes = GgufBuilder::new(3)
            .string("general.name", "model")
            .string_array("tokenizer.ggml.tokens", &["a"; 100])
            .tensor("w", &[16, 16], 0)
            .build();

        for cut in [10, 30, bytes.len() / 2, bytes.len() - 1] {
            let result = parse(bytes[..cut].to_vec());
            assert!(
                matches!(result, Err(ModelError::Truncated)),
                "cut at {cut}: {result:?}"
            );
        }
    }

    #[test]
    fn reports_corrupt_values() {
        let mut bytes = GgufBuilder::new(3).u32("key", 1).build();
        // Overwrite the value type id of the only key with an invalid one
        let type_offset = 4 + 4 + 8 + 8 + 8 + 3;
        bytes[type_offset..type_offset + 4].copy_from_slice(&99u32.to_le_bytes());
        assert!(matches!(parse(bytes), Err(ModelError::Corrupt(_))));

        let bytes = GgufBuilder::new(3).tensor("w", &[1; 9], 0).build();
        assert!(matches!(parse(bytes), Err(ModelError::Corrupt(_))));

        let mut bytes = GgufBuilder::new(3).build();
        bytes[8..16].copy_from_slice(&u64::MAX.to_le_bytes());
        assert!(matches!(parse(bytes), Err(ModelError::Corrupt(_))));
    }

    // A header of nested one-item arrays, `depth` deep
    fn nested_arrays(depth: usize) -> Vec<u8> {
        let mut bytes = b"GGUF".to_vec();
        bytes.extend(3u32.to_le_bytes());
        bytes.extend(0u64.to_le_bytes());
        bytes.extend(1u64.to_le_bytes());
        bytes.extend(1u64.to_le_bytes());
        bytes.push(b'k');
        bytes.extend(9u32.to_le_bytes());
        for _ in 0..depth {
            bytes.extend(9u32.to_le_bytes());
            bytes.extend(1u64.to_le_bytes());
        }
        bytes.extend(4u32.to_le_bytes());
        bytes.extend(1u64.to_le_bytes());
        bytes.extend(7u32.to_le_bytes());
        bytes
    }

    #[test]
    fn deep_nesting_does_not_overflow_the_stack() {
        // About 2.4 MB, well under the 96 MB read for a remote header; parsed on a thread
        // with a small stack, like the blocking pool that analyzes remote files
        let bytes = nested_arrays(200_000);
        let result = std::thread::Builder::new()
            .stack_size(2 * 1024 * 1024)
            .spawn(move || parse(bytes).map(|_| ()))
            .expect("thread")
            .join()
            .expect("no panic");
        assert!(matches!(result, Err(ModelError::Corrupt(_))), "{result:?}");
    }
}
