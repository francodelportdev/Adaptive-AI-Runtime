// A small HTTP server that serves files with Range support, for the download tests
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

#[derive(Default)]
pub struct Served {
    pub bytes: AtomicU64,
    pub requests: Mutex<Vec<String>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Behavior {
    Normal,
    // Sends only this many bytes of the body, then closes the connection
    CutAfter(usize),
    // Sends half of the body, then hangs
    Stall,
    // Answers like a gated repo
    Gated,
    // Closes every connection without answering, like a network that is down
    Down,
}

pub struct TestServer {
    pub base: String,
    pub served: Arc<Served>,
}

pub async fn serve(files: HashMap<String, Vec<u8>>, behavior: Arc<Mutex<Behavior>>) -> TestServer {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("address"));
    let served = Arc::new(Served::default());
    let stats = Arc::clone(&served);
    let files = Arc::new(files);
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let files = Arc::clone(&files);
            let stats = Arc::clone(&stats);
            let behavior = *behavior.lock().expect("lock");
            tokio::spawn(async move {
                let mut stream = BufReader::new(stream);
                let mut request = String::new();
                let mut line = String::new();
                while stream.read_line(&mut line).await.is_ok_and(|n| n > 2) {
                    request.push_str(&line);
                    line.clear();
                }
                let path = request.split_whitespace().nth(1).unwrap_or("/").to_owned();
                stats.requests.lock().expect("lock").push(request.clone());
                if behavior == Behavior::Down {
                    return;
                }
                let range = request.lines().find_map(|l| {
                    let lower = l.to_lowercase();
                    lower
                        .strip_prefix("range: bytes=")
                        .map(|r| r.trim().to_owned())
                });
                let path_only = path.split('?').next().unwrap_or("/");
                let Some(body) = files.get(path_only) else {
                    let _ = stream
                        .write_all(b"HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\nconnection: close\r\n\r\n")
                        .await;
                    return;
                };
                if behavior == Behavior::Gated {
                    let message = "Access to model is restricted.";
                    let head = format!(
                        "HTTP/1.1 401 Unauthorized\r\nx-error-code: GatedRepo\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{message}",
                        message.len()
                    );
                    let _ = stream.write_all(head.as_bytes()).await;
                    return;
                }
                let total = body.len();
                let (start, end) = match range.as_deref().and_then(|r| r.split_once('-')) {
                    Some((s, e)) => {
                        let start: usize = s.parse().unwrap_or(0);
                        let end = e.parse::<usize>().map_or(total - 1, |e| e.min(total - 1));
                        (start, end)
                    }
                    None => (0, total - 1),
                };
                let slice = &body[start..=end];
                let head = if range.is_some() {
                    format!(
                        "HTTP/1.1 206 Partial Content\r\ncontent-range: bytes {start}-{end}/{total}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                        slice.len()
                    )
                } else {
                    format!(
                        "HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                        slice.len()
                    )
                };
                let _ = stream.write_all(head.as_bytes()).await;
                let sent = match behavior {
                    Behavior::CutAfter(n) => n.min(slice.len()),
                    Behavior::Stall => slice.len() / 2,
                    _ => slice.len(),
                };
                let _ = stream.write_all(&slice[..sent]).await;
                let _ = stream.flush().await;
                stats.bytes.fetch_add(sent as u64, Ordering::SeqCst);
                if behavior == Behavior::Stall {
                    std::future::pending::<()>().await;
                }
            });
        }
    });
    TestServer { base, served }
}
