use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::sync::watch;

use super::error::BenchmarkError;
use super::output::{BenchmarkResult, parse_progress, parse_results};
use crate::runtime::{Flags, Placement, Spawner, Tool, probe_flags};

#[cfg(windows)]
const BENCH_NAME: &str = "llama-bench.exe";
#[cfg(not(windows))]
const BENCH_NAME: &str = "llama-bench";

const PROMPT_TOKENS: &str = "32";
const GENERATED_TOKENS: &str = "16";
// With two, a single disturbed run already leaves nothing to compare it with
const REPETITIONS: &str = "3";
// Longest silence allowed: some backends take minutes per run on unsuitable hardware
const STALL_LIMIT: Duration = Duration::from_secs(120);
const MAX_ERROR_CHARS: usize = 300;

#[derive(Debug, Clone)]
pub struct BenchmarkRequest {
    pub server: PathBuf,
    pub model: PathBuf,
    pub threads: Vec<usize>,
    pub placement: Placement,
    pub stall_limit: Duration,
}

impl BenchmarkRequest {
    pub fn new(server: PathBuf, model: &Path, threads: Vec<usize>, placement: Placement) -> Self {
        Self {
            server,
            model: model.to_path_buf(),
            threads,
            placement,
            stall_limit: STALL_LIMIT,
        }
    }
}

fn bench_path(server: &Path) -> Option<PathBuf> {
    let beside = |server: &Path| Some(server.with_file_name(BENCH_NAME)).filter(|p| p.is_file());
    // The server may be a link into the folder that holds the other tools
    beside(server).or_else(|| beside(&server.canonicalize().ok()?))
}

fn command(bench: &Path, request: &BenchmarkRequest, flags: &Flags) -> Command {
    let threads: Vec<String> = request.threads.iter().map(usize::to_string).collect();
    let mut command = Command::new(bench);
    command
        .arg("-m")
        .arg(&request.model)
        .args(["-p", PROMPT_TOKENS, "-n", GENERATED_TOKENS])
        .args(["-r", REPETITIONS, "-t", &threads.join(",")])
        .args(request.placement.args(flags, Tool::Bench))
        .args(["-o", "json", "--progress"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

// `on_progress` gets the completed and total number of runs
pub async fn run(
    spawner: &Spawner,
    request: &BenchmarkRequest,
    cancel: &mut watch::Receiver<bool>,
    mut on_progress: impl FnMut(u32, u32),
) -> Result<Vec<BenchmarkResult>, BenchmarkError> {
    let bench = bench_path(&request.server)
        .ok_or_else(|| BenchmarkError::Unavailable(request.server.display().to_string()))?;
    if *cancel.borrow() {
        return Err(BenchmarkError::Cancelled);
    }
    let flags = if request.placement.needs_flags() {
        probe_flags(&bench).await
    } else {
        Flags::default()
    };
    let mut managed = spawner.spawn(command(&bench, request, &flags)).await?;
    let child = &mut managed.child;
    let (Some(mut stdout), Some(stderr)) = (child.stdout.take(), child.stderr.take()) else {
        return Err(BenchmarkError::Failed("no output".into()));
    };

    let mut last_line = String::new();
    let finished = async {
        let mut json = Vec::new();
        let read_errors = async {
            let mut lines = BufReader::new(stderr).lines();
            while let Ok(Some(line)) =
                tokio::time::timeout(request.stall_limit, lines.next_line()).await?
            {
                if let Some((completed, total)) = parse_progress(&line) {
                    on_progress(completed, total);
                } else if !line.trim().is_empty() {
                    last_line = line;
                }
            }
            Ok::<_, std::io::Error>(())
        };
        tokio::try_join!(stdout.read_to_end(&mut json), read_errors)?;
        Ok::<_, std::io::Error>((child.wait().await?, json))
    };
    // Drops the guard returned by `wait_for`, which must not be held across an await
    let cancelled = async {
        let _ = cancel.wait_for(|cancelled| *cancelled).await;
    };
    let outcome = tokio::select! {
        finished = finished => finished,
        () = cancelled => {
            let _ = managed.child.kill().await;
            return Err(BenchmarkError::Cancelled);
        }
    };

    let (status, json) = match outcome {
        Err(e) if e.kind() == std::io::ErrorKind::TimedOut => {
            let _ = managed.child.kill().await;
            return Err(BenchmarkError::TimedOut(bench.display().to_string()));
        }
        outcome => outcome?,
    };

    let failed = |reason: &str| {
        BenchmarkError::Failed(reason.trim().chars().take(MAX_ERROR_CHARS).collect())
    };
    if !status.success() {
        return Err(failed(&last_line));
    }
    let results =
        parse_results(&String::from_utf8_lossy(&json)).map_err(|e| failed(&e.to_string()))?;
    if results.is_empty() {
        return Err(failed("no results"));
    }
    Ok(results)
}

#[cfg(all(test, unix))]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::time::Duration;

    use super::*;

    struct FakeBackend(PathBuf);

    impl FakeBackend {
        fn new(name: &str, script: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("bench-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).expect("create");
            let bench = dir.join(BENCH_NAME);
            fs::write(&bench, format!("#!/bin/sh\n{script}\n")).expect("write");
            fs::set_permissions(&bench, fs::Permissions::from_mode(0o755)).expect("chmod");
            Self(dir)
        }

        async fn run(
            &self,
            cancel: &mut watch::Receiver<bool>,
            on_progress: impl FnMut(u32, u32),
        ) -> Result<Vec<BenchmarkResult>, BenchmarkError> {
            self.run_with_limit(STALL_LIMIT, cancel, on_progress).await
        }

        async fn run_with_limit(
            &self,
            stall_limit: Duration,
            cancel: &mut watch::Receiver<bool>,
            on_progress: impl FnMut(u32, u32),
        ) -> Result<Vec<BenchmarkResult>, BenchmarkError> {
            let spawner = Spawner::new(tokio::runtime::Handle::current()).expect("spawner");
            let request = BenchmarkRequest {
                server: self.0.join("llama-server"),
                model: "/models/a b.gguf".into(),
                threads: vec![2, 4],
                placement: Placement {
                    gpu_layers: 0,
                    total_layers: 36,
                    cpu_expert_layers: 0,
                    from_disk: false,
                },
                stall_limit,
            };
            tokio::time::timeout(
                Duration::from_secs(20),
                run(&spawner, &request, cancel, on_progress),
            )
            .await
            .expect("benchmark hung")
        }
    }

    impl Drop for FakeBackend {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[tokio::test]
    async fn runs_llama_bench_and_reports_progress() {
        let fixture = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/benchmark/fixtures/llama-bench-b13368.json"
        );
        let backend = FakeBackend::new(
            "success",
            &format!(
                "[ \"$*\" = '-m /models/a b.gguf -p 32 -n 16 -r 3 -t 2,4 -ngl 0 -o json --progress' ] || exit 1
echo 'llama-bench: benchmark 1/4: prompt run 1/2' >&2
echo 'llama-bench: benchmark 4/4: generation run 2/2' >&2
cat '{fixture}'"
            ),
        );
        let (_sender, mut cancel) = watch::channel(false);
        let mut progress = Vec::new();
        let results = backend
            .run(&mut cancel, |completed, total| {
                progress.push((completed, total));
            })
            .await
            .expect("results");
        assert_eq!(results.len(), 2);
        assert_eq!(progress, [(0, 8), (7, 8)]);
    }

    #[tokio::test]
    async fn reports_why_llama_bench_failed() {
        let backend = FakeBackend::new("failure", "echo 'failed to load model' >&2; exit 1");
        let (_sender, mut cancel) = watch::channel(false);
        let result = backend.run(&mut cancel, |_, _| {}).await;
        assert!(
            matches!(&result, Err(BenchmarkError::Failed(reason)) if reason == "failed to load model"),
            "{result:?}"
        );
    }

    #[tokio::test]
    async fn cancels_a_running_benchmark() {
        let backend = FakeBackend::new(
            "cancel",
            "echo 'llama-bench: benchmark 1/4: prompt run 1/2' >&2; exec sleep 60",
        );
        let (sender, mut cancel) = watch::channel(false);
        let result = backend
            .run(&mut cancel, |_, _| {
                sender.send_replace(true);
            })
            .await;
        assert!(matches!(result, Err(BenchmarkError::Cancelled)));
    }

    #[tokio::test]
    async fn gives_up_on_a_stalled_benchmark() {
        let backend = FakeBackend::new("stalled", "exec sleep 60");
        let (_sender, mut cancel) = watch::channel(false);
        let result = backend
            .run_with_limit(Duration::from_millis(200), &mut cancel, |_, _| {})
            .await;
        assert!(matches!(result, Err(BenchmarkError::TimedOut(_))));
    }

    #[tokio::test]
    async fn needs_llama_bench_next_to_the_server() {
        let backend = FakeBackend::new("missing", "");
        fs::remove_file(backend.0.join(BENCH_NAME)).expect("remove");
        let (_sender, mut cancel) = watch::channel(false);
        let result = backend.run(&mut cancel, |_, _| {}).await;
        assert!(matches!(result, Err(BenchmarkError::Unavailable(_))));
    }
}
