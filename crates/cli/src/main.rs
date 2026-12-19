use std::error::Error;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use adaptive_runtime_core::benchmark::ThreadBenchmark;
use adaptive_runtime_core::hardware::HardwareInfo;
use adaptive_runtime_core::recommender::Plan;
use adaptive_runtime_core::{AppPaths, Engine, Event};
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
            parse(&["bench", "m.gguf"]),
            Ok(Command::Bench { threads: None, .. })
        ));
    }
}
