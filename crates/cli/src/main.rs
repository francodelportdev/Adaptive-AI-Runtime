use std::error::Error;
use std::io::{self, Write};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use adaptive_runtime_core::benchmark::ThreadBenchmark;
use adaptive_runtime_core::hardware::HardwareInfo;
use adaptive_runtime_core::recommender::Plan;
use adaptive_runtime_core::{AppPaths, Engine, Event};
use adaptive_runtime_server::{DEFAULT_HOST, DEFAULT_PORT, LocalServer, ServerConfig};
use clap::{Parser, Subcommand};
use serde::Serialize;
use tokio::runtime::Runtime;

#[derive(Debug, Parser)]
#[command(name = "adaptive-runtime", version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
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
    /// Serve the local HTTP API (OpenAI-compatible chat plus runtime endpoints) until Ctrl+C
    Serve {
        #[arg(long, default_value_t = DEFAULT_HOST)]
        host: IpAddr,
        #[arg(long, default_value_t = DEFAULT_PORT)]
        port: u16,
        /// Required for any address other than loopback; prefer the environment variable,
        /// which other users cannot see in the process list
        #[arg(long, env = "ADAPTIVE_RUNTIME_API_KEY", hide_env_values = true)]
        api_key: Option<String>,
        /// Browser origin allowed to call the API; repeat for several
        #[arg(long = "cors-origin", value_name = "ORIGIN")]
        cors_origins: Vec<String>,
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

fn main() -> ExitCode {
    match run(Cli::parse().command) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(command: Command) -> Result<(), Box<dyn Error>> {
    match command {
        Command::Hardware => print_json(&HardwareInfo::collect()),
        Command::Plan { model, context } => print_json(&plan(&model, context)?),
        Command::Bench { model, threads } => print_json(&bench(&model, threads)?),
        Command::Serve {
            host,
            port,
            api_key,
            cors_origins,
        } => serve(ServerConfig {
            host,
            port,
            api_key,
            cors_origins,
        }),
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
    if let Event::BenchmarkProgress(progress) = event {
        eprintln!("run {} of {}", progress.completed + 1, progress.total);
    }
}

fn serve(config: ServerConfig) -> Result<(), Box<dyn Error>> {
    let (tokio, engine) = engine()?;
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
    let json = serde_json::to_string_pretty(value)?;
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
    }
}
