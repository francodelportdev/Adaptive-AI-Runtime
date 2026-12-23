use std::error::Error;
use std::io::{self, Write};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Arc, OnceLock};

use adaptive_runtime_core::benchmark::{DiskBenchmark, ThreadBenchmark};
use adaptive_runtime_core::hardware::HardwareInfo;
use adaptive_runtime_core::hf::{HfError, QuantPriority};
use adaptive_runtime_core::privacy::Redactor;
use adaptive_runtime_core::recommender::Plan;
use adaptive_runtime_core::{AppPaths, Engine, Event};
use adaptive_runtime_server::{DEFAULT_HOST, DEFAULT_PORT, LocalServer, ServerConfig};
use clap::{Parser, Subcommand, ValueEnum};
use serde::Serialize;
use tokio::runtime::Runtime;

#[derive(Debug, Parser)]
#[command(name = "adaptive-runtime", version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
    /// Print full paths and device names; by default the home folder shows as ~ and disk
    /// encryption ids are hidden, so the output can be shared
    #[arg(long, global = true)]
    show_paths: bool,
}

// Set once in main; None prints everything as is
static REDACTOR: OnceLock<Option<Redactor>> = OnceLock::new();

fn redactor() -> Option<&'static Redactor> {
    REDACTOR.get().and_then(Option::as_ref)
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Print the detected hardware as JSON
    Hardware,
    /// Print the run plan for a GGUF model as JSON
    Plan {
        model: PathBuf,
        /// Context size in tokens; the recommended size when omitted
        #[arg(long, value_name = "N")]
        context: Option<u64>,
    },
    /// Measure the speed of a GGUF model and print the results as JSON
    Bench {
        model: PathBuf,
        /// Thread counts to compare. When omitted, compares the physical and logical
        /// core counts and saves the best one for later plans
        #[arg(long, value_name = "N,N", value_delimiter = ',')]
        threads: Option<Vec<usize>>,
    },
    /// Measure how fast the disk that holds a file is read, for plans that run from disk
    BenchDisk {
        /// Any large file on that disk, such as a GGUF model; it is only read
        file: PathBuf,
    },
    /// Serve the local HTTP API (OpenAI-compatible chat plus runtime endpoints) until Ctrl+C
    Serve {
        #[arg(long, default_value_t = DEFAULT_HOST)]
        host: IpAddr,
        #[arg(long, default_value_t = DEFAULT_PORT)]
        port: u16,
        /// Read the API key from the first line of stdin. Otherwise it comes from
        /// ADAPTIVE_RUNTIME_API_KEY, or from the app with --saved-api-key. A key is required
        /// for any address other than loopback
        #[arg(long, conflicts_with = "saved_api_key")]
        api_key_stdin: bool,
        /// Use the API key saved in the app (OS keyring)
        #[arg(long)]
        saved_api_key: bool,
        // Removed: a key given as an argument is visible to every user in the process list
        #[arg(long, hide = true)]
        api_key: Option<String>,
        /// Browser origin allowed to call the API; repeat for several
        #[arg(long = "cors-origin", value_name = "ORIGIN")]
        cors_origins: Vec<String>,
    },
    /// Find, plan and download GGUF models from Hugging Face
    Hf {
        #[command(subcommand)]
        command: HfCommand,
        /// Read the token for gated repos from the first line of stdin. Otherwise it comes
        /// from HF_TOKEN, or the one saved in the app (OS keyring) is used
        #[arg(long, global = true)]
        token_stdin: bool,
        // Removed, like --api-key
        #[arg(long, global = true, hide = true)]
        token: Option<String>,
    },
    /// Manage the models the local API can serve
    Models {
        #[command(subcommand)]
        command: ModelsCommand,
    },
}

#[derive(Debug, Subcommand)]
enum ModelsCommand {
    /// Print the models in the app's models folder and the registered files as JSON
    List,
    /// Register a GGUF file stored elsewhere, without copying it
    Add { path: PathBuf },
}

#[derive(Debug, Subcommand)]
enum HfCommand {
    /// Search text-generation GGUF repos, most downloaded first, and print them as JSON
    Search {
        #[arg(required = true, num_args = 1..)]
        query: Vec<String>,
    },
    /// Read each quantization's header (not the weights) and print its plan for this machine,
    /// with a recommendation for each priority
    Plan {
        repo: String,
        /// Which recommendation to mark; the one saved in the app when omitted
        #[arg(long, value_enum)]
        priority: Option<Priority>,
    },
    /// Download a quantization into the models folder; the recommended one when omitted.
    /// Ctrl+C pauses it, and running the command again resumes it
    Pull {
        repo: String,
        #[arg(long, value_name = "QUANT")]
        quant: Option<String>,
        /// Picks the quantization when --quant is omitted
        #[arg(long, value_enum, conflicts_with = "quant")]
        priority: Option<Priority>,
    },
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum Priority {
    Speed,
    Balanced,
    Quality,
    Context,
}

impl From<Priority> for QuantPriority {
    fn from(priority: Priority) -> Self {
        match priority {
            Priority::Speed => Self::Speed,
            Priority::Balanced => Self::Balanced,
            Priority::Quality => Self::Quality,
            Priority::Context => Self::Context,
        }
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let _ = REDACTOR.set((!cli.show_paths).then(Redactor::new));
    match run(cli.command, cli.show_paths) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            let error = error.to_string();
            eprintln!(
                "error: {}",
                redactor().map_or(error.clone(), |r| r.text(&error))
            );
            ExitCode::FAILURE
        }
    }
}

fn run(command: Command, show_paths: bool) -> Result<(), Box<dyn Error>> {
    match command {
        Command::Hardware => print_json(&HardwareInfo::collect()),
        Command::Plan { model, context } => print_json(&plan(&model, context)?),
        Command::Bench { model, threads } => print_json(&bench(&model, threads)?),
        Command::BenchDisk { file } => print_json(&bench_disk(&file)?),
        Command::Serve {
            host,
            port,
            api_key_stdin,
            saved_api_key,
            api_key,
            cors_origins,
        } => {
            refuse_argument(
                "--api-key",
                api_key.is_some(),
                API_KEY_ENV,
                "--api-key-stdin",
            )?;
            let source = if api_key_stdin {
                KeySource::Stdin
            } else if saved_api_key {
                KeySource::Saved
            } else {
                KeySource::Env
            };
            serve(
                ServerConfig {
                    host,
                    port,
                    api_key: None,
                    cors_origins,
                    show_paths,
                    ..ServerConfig::default()
                },
                source,
            )
        }
        Command::Hf {
            command,
            token_stdin,
            token,
        } => {
            refuse_argument("--token", token.is_some(), HF_TOKEN_ENV, "--token-stdin")?;
            let token = if token_stdin {
                Some(read_stdin_secret()?)
            } else {
                env_secret(HF_TOKEN_ENV)
            };
            hf(command, token)
        }
        Command::Models { command } => {
            let (_tokio, engine) = engine()?;
            match command {
                ModelsCommand::List => print_json(&engine.models()),
                ModelsCommand::Add { path } => print_json(&engine.add_model(&path)?),
            }
        }
    }
}

fn engine() -> Result<(Runtime, Engine), Box<dyn Error>> {
    let tokio = Runtime::new()?;
    let engine = Engine::new(
        &AppPaths::resolve()?,
        Arc::new(print_progress),
        tokio.handle().clone(),
    )?;
    Ok((tokio, engine))
}

// Goes to stderr, so stdout stays valid JSON
fn print_progress(event: Event<'_>) {
    match event {
        Event::BenchmarkProgress(progress) => {
            eprintln!("run {} of {}", progress.completed + 1, progress.total);
        }
        Event::DownloadProgress(progress) => {
            let percent = progress
                .received_bytes
                .saturating_mul(100)
                .checked_div(progress.total_bytes)
                .unwrap_or(0);
            let attempt = progress
                .reconnect
                .map(|r| format!(" ({}/{})", r.attempt, r.max_attempts))
                .unwrap_or_default();
            eprint!(
                "\r{:?}{attempt}: {percent}% ({} of {} MB)   ",
                progress.phase,
                progress.received_bytes / 1_000_000,
                progress.total_bytes / 1_000_000
            );
        }
        _ => {}
    }
}

fn hf(command: HfCommand, token: Option<String>) -> Result<(), Box<dyn Error>> {
    let (tokio, engine) = engine()?;
    engine.override_hf_token(token);
    tokio.block_on(async {
        match command {
            HfCommand::Search { query } => print_json(
                &engine
                    .hf_search(&query.join(" "), &Default::default())
                    .await?,
            ),
            HfCommand::Plan { repo, priority } => {
                print_json(&engine.hf_plans(&repo, priority.map(Into::into)).await?)
            }
            HfCommand::Pull {
                repo,
                quant,
                priority,
            } => {
                let quant = match quant {
                    Some(quant) => quant,
                    None => {
                        let plans = engine.hf_plans(&repo, priority.map(Into::into)).await?;
                        if let Some(error) = plans.access_error {
                            return Err(error.into());
                        }
                        let quant = plans
                            .recommended
                            .ok_or("no quantization fits this machine; pick one with --quant")?;
                        eprintln!("Recommended quantization: {quant}");
                        quant
                    }
                };
                let download = engine.hf_download(&repo, &quant);
                tokio::pin!(download);
                let entry = tokio::select! {
                    entry = &mut download => entry,
                    _ = tokio::signal::ctrl_c() => {
                        engine.hf_cancel_download();
                        download.await
                    }
                };
                eprintln!();
                match entry {
                    Err(HfError::Cancelled) => {
                        Err("paused; run the same command again to resume".into())
                    }
                    entry => print_json(&entry?),
                }
            }
        }
    })
}

const API_KEY_ENV: &str = "ADAPTIVE_RUNTIME_API_KEY";
const HF_TOKEN_ENV: &str = "HF_TOKEN";

enum KeySource {
    Env,
    Stdin,
    Saved,
}

// Secrets never come from arguments: the process list shows those to every user
fn refuse_argument(flag: &str, given: bool, env: &str, stdin_flag: &str) -> Result<(), String> {
    if given {
        return Err(format!(
            "{flag} no longer takes a value on the command line, where other users can see it; \
             set {env} or pipe it with {stdin_flag}"
        ));
    }
    Ok(())
}

fn env_secret(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.trim().is_empty())
}

fn read_stdin_secret() -> Result<String, Box<dyn Error>> {
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    parse_secret(&line)
        .ok_or_else(|| "stdin was empty; expected the secret on its first line".into())
}

fn parse_secret(line: &str) -> Option<String> {
    let secret = line.trim();
    (!secret.is_empty()).then(|| secret.to_owned())
}

fn serve(mut config: ServerConfig, source: KeySource) -> Result<(), Box<dyn Error>> {
    let (tokio, engine) = engine()?;
    config.api_key = match source {
        KeySource::Env => env_secret(API_KEY_ENV),
        KeySource::Stdin => Some(read_stdin_secret()?),
        KeySource::Saved => Some(
            tokio
                .block_on(engine.local_api_settings())?
                .api_key
                .ok_or("no API key is saved in the app")?,
        ),
    };
    let engine = Arc::new(engine);
    tokio.block_on(async {
        let server = LocalServer::start(Arc::clone(&engine), config).await?;
        eprintln!("Local API listening on {}", server.base_url());
        eprintln!("Press Ctrl+C to stop");
        let stopped = tokio::signal::ctrl_c().await;
        server.stop().await;
        engine.shutdown().await;
        stopped.map_err(Box::<dyn Error>::from)
    })
}

fn bench(model: &Path, threads: Option<Vec<usize>>) -> Result<ThreadBenchmark, Box<dyn Error>> {
    let (tokio, engine) = engine()?;
    Ok(tokio.block_on(engine.benchmark_threads(model, threads))?)
}

fn bench_disk(file: &Path) -> Result<DiskBenchmark, Box<dyn Error>> {
    let (tokio, engine) = engine()?;
    Ok(tokio.block_on(engine.benchmark_disk(file))?)
}

fn plan(model: &Path, context: Option<u64>) -> Result<Plan, Box<dyn Error>> {
    let (tokio, engine) = engine()?;
    let plan = tokio.block_on(async {
        match context {
            Some(context) => engine.evaluate_plan(model, context).await,
            None => engine.recommend_plan(model).await,
        }
    })?;
    Ok(plan)
}

fn print_json(value: &impl Serialize) -> Result<(), Box<dyn Error>> {
    let mut value = serde_json::to_value(value)?;
    if let Some(redactor) = redactor() {
        redactor.json(&mut value);
    }
    let json = serde_json::to_string_pretty(&value)?;
    match writeln!(io::stdout(), "{json}") {
        // The reader closed early, e.g. `| head`
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        result => Ok(result?),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_secrets_given_as_arguments() {
        for args in [
            vec!["adaptive-runtime", "serve", "--api-key", "sk-secret"],
            vec![
                "adaptive-runtime",
                "hf",
                "search",
                "q",
                "--token",
                "hf_secret",
            ],
        ] {
            let cli = Cli::try_parse_from(args).expect("parse");
            let error = run(cli.command, false).expect_err("refused").to_string();
            assert!(!error.contains("secret"), "{error}");
            assert!(error.contains("stdin"), "{error}");
        }
        assert!(
            Cli::try_parse_from([
                "adaptive-runtime",
                "serve",
                "--api-key-stdin",
                "--saved-api-key"
            ])
            .is_err()
        );
        assert_eq!(parse_secret("  sk-1\n").as_deref(), Some("sk-1"));
        assert_eq!(parse_secret("\n"), None);
    }

    #[test]
    fn parses_every_command() {
        let parse = |args: &[&str]| {
            Cli::try_parse_from([&["adaptive-runtime"], args].concat()).map(|cli| cli.command)
        };
        assert!(matches!(parse(&["hardware"]), Ok(Command::Hardware)));
        assert!(matches!(
            parse(&["plan", "m.gguf"]),
            Ok(Command::Plan { context: None, .. })
        ));
        assert!(matches!(
            parse(&["plan", "m.gguf", "--context", "4096"]),
            Ok(Command::Plan {
                context: Some(4096),
                ..
            })
        ));
        assert!(parse(&["plan"]).is_err());
        assert!(matches!(
            parse(&["bench-disk", "m.gguf"]),
            Ok(Command::BenchDisk { .. })
        ));
        assert!(matches!(
            parse(&["bench", "m.gguf", "--threads", "2,4"]),
            Ok(Command::Bench { threads: Some(threads), .. }) if threads == [2, 4]
        ));
        assert!(matches!(
            parse(&["serve", "--port", "9000", "--cors-origin", "http://a", "--cors-origin", "http://b"]),
            Ok(Command::Serve { port: 9000, cors_origins, .. }) if cors_origins.len() == 2
        ));
        assert!(matches!(
            parse(&["serve"]),
            Ok(Command::Serve { port: DEFAULT_PORT, host, .. }) if host.is_loopback()
        ));
        assert!(matches!(
            parse(&["models", "add", "m.gguf"]),
            Ok(Command::Models {
                command: ModelsCommand::Add { .. }
            })
        ));
        assert!(matches!(
            parse(&["bench", "m.gguf"]),
            Ok(Command::Bench { threads: None, .. })
        ));
        assert!(matches!(
            parse(&["hf", "search", "Qwen3", "4B", "GGUF"]),
            Ok(Command::Hf { command: HfCommand::Search { query }, .. }) if query.len() == 3
        ));
        assert!(matches!(
            parse(&["hf", "pull", "Qwen/Qwen3-4B-GGUF", "--quant", "Q4_K_M"]),
            Ok(Command::Hf {
                command: HfCommand::Pull { quant: Some(_), .. },
                ..
            })
        ));
        assert!(matches!(
            parse(&["hf", "plan", "org/model", "--priority", "context"]),
            Ok(Command::Hf {
                command: HfCommand::Plan {
                    priority: Some(Priority::Context),
                    ..
                },
                ..
            })
        ));
        assert!(
            parse(&[
                "hf",
                "pull",
                "org/model",
                "--quant",
                "Q8_0",
                "--priority",
                "speed"
            ])
            .is_err()
        );
        assert!(matches!(
            parse(&["hf", "plan", "org/model"]),
            Ok(Command::Hf {
                command: HfCommand::Plan { .. },
                ..
            })
        ));
    }
}
