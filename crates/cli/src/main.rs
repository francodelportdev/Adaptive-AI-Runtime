use std::error::Error;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use adaptive_runtime_core::hardware::HardwareInfo;
use adaptive_runtime_core::recommender::Plan;
use adaptive_runtime_core::{AppPaths, Engine};
use clap::{Parser, Subcommand};
use serde::Serialize;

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
    }
}

fn plan(model: &Path, context: Option<u64>) -> Result<Plan, Box<dyn Error>> {
    let tokio = tokio::runtime::Runtime::new()?;
    let engine = Engine::new(
        &AppPaths::resolve()?,
        Arc::new(|_| {}),
        tokio.handle().clone(),
    )?;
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
    fn parses_both_commands() {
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
    }
}
