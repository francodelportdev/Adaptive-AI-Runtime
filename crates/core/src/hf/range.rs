use std::io::{self, Read, Seek, SeekFrom};

use tokio::runtime::Handle;

use super::client::HfClient;
use super::error::HfError;

const FIRST_CHUNK: u64 = 1024 * 1024;
const MAX_CHUNK: u64 = 8 * 1024 * 1024;
// Headers with large vocabularies take a few MB; anything past this is not a header
pub const MAX_HEADER_BYTES: u64 = 96 * 1024 * 1024;

// A remote file read through HTTP Range requests, fetched in growing chunks as the reader
// advances. It refuses to fetch more than `cap` bytes, so it can never pull a model's weights.
// Blocking: use it from a blocking thread, never from async code
pub struct RangeReader {
    client: HfClient,
    handle: Handle,
    repo: String,
    url: String,
    size: u64,
    position: u64,
    buffer: Vec<u8>,
    buffer_start: u64,
    next_chunk: u64,
    fetched: u64,
    cap: u64,
}

impl RangeReader {
    pub fn new(
        client: HfClient,
        handle: Handle,
        repo: &str,
        url: String,
        size: u64,
        cap: u64,
    ) -> Self {
        Self {
            client,
            handle,
            repo: repo.to_owned(),
            url,
            size,
            position: 0,
            buffer: Vec::new(),
            buffer_start: 0,
            next_chunk: FIRST_CHUNK,
            fetched: 0,
            cap,
        }
    }

    pub fn fetched_bytes(&self) -> u64 {
        self.fetched
    }

    fn fill(&mut self) -> Result<(), HfError> {
        let wanted = self.next_chunk.min(self.size - self.position);
        if self.fetched + wanted > self.cap {
            return Err(HfError::HeaderTooLarge(self.cap));
        }
        let start = self.position;
        let end = start + wanted - 1;
        let client = self.client.clone();
        let (repo, url) = (self.repo.clone(), self.url.clone());
        let bytes = self.handle.block_on(async move {
            let mut response = client.get_range(&repo, &url, start, Some(end)).await?;
            // A server that ignores Range sends the whole file from byte 0
            if response.status() != reqwest::StatusCode::PARTIAL_CONTENT && start > 0 {
                return Err(HfError::InvalidResponse(
                    "range requests are not supported".into(),
                ));
            }
            let mut bytes = Vec::with_capacity(usize::try_from(wanted).unwrap_or(0));
            while (bytes.len() as u64) < wanted {
                match response.chunk().await? {
                    Some(chunk) => bytes.extend_from_slice(&chunk),
                    None => break,
                }
            }
            bytes.truncate(usize::try_from(wanted).unwrap_or(usize::MAX));
            Ok(bytes)
        })?;
        if bytes.is_empty() {
            return Err(HfError::InvalidResponse("empty range response".into()));
        }
        self.fetched += bytes.len() as u64;
        self.buffer = bytes;
        self.buffer_start = start;
        self.next_chunk = (self.next_chunk * 2).min(MAX_CHUNK);
        Ok(())
    }
}

impl Read for RangeReader {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() || self.position >= self.size {
            return Ok(0);
        }
        let buffer_end = self.buffer_start + self.buffer.len() as u64;
        if self.position < self.buffer_start || self.position >= buffer_end {
            self.fill().map_err(io::Error::other)?;
        }
        let offset =
            usize::try_from(self.position - self.buffer_start).map_err(io::Error::other)?;
        let available = &self.buffer[offset..];
        let n = available.len().min(out.len());
        out[..n].copy_from_slice(&available[..n]);
        self.position += n as u64;
        Ok(n)
    }
}

impl Seek for RangeReader {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let target = match to {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::End(n) => self.size.checked_add_signed(n),
            SeekFrom::Current(n) => self.position.checked_add_signed(n),
        };
        self.position = target
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "seek out of range"))?;
        Ok(self.position)
    }
}
