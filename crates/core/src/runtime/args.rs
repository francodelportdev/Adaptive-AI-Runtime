use std::ffi::OsString;
use std::path::Path;

use super::placement::{Flags, Placement, Tool};
use crate::recommender::Plan;

pub const LOCALHOST: &str = "127.0.0.1";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchConfig {
    pub context_size: u64,
    pub placement: Placement,
    pub threads: Option<usize>,
    // Name llama-server reports as `model`; the file name when None, so its path never leaks
    pub alias: Option<String>,
}

impl From<&Plan> for LaunchConfig {
    fn from(plan: &Plan) -> Self {
        Self {
            context_size: plan.context_size,
            placement: Placement::from(plan),
            threads: plan.threads,
            alias: None,
        }
    }
}

pub fn build_args(model: &Path, config: &LaunchConfig, flags: &Flags, port: u16) -> Vec<OsString> {
    let mut args: Vec<OsString> = vec![
        "-m".into(),
        model.as_os_str().to_owned(),
        "-c".into(),
        config.context_size.to_string().into(),
    ];
    args.extend(config.placement.args(flags, Tool::Server));
    // Single-user app: one slot gets the whole context
    args.extend(["-np".into(), "1".into()]);
    if let Some(threads) = config.threads {
        args.extend(["-t".into(), threads.to_string().into()]);
    }
    let alias = config.alias.clone().map_or_else(
        || model.file_name().map(ToOwned::to_owned).unwrap_or_default(),
        OsString::from,
    );
    args.extend([
        "--alias".into(),
        alias,
        "--host".into(),
        LOCALHOST.into(),
        "--port".into(),
        port.to_string().into(),
    ]);
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(args: &[OsString]) -> Vec<String> {
        args.iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect()
    }

    fn placement(gpu_layers: u64, cpu_expert_layers: u64) -> Placement {
        Placement {
            gpu_layers,
            total_layers: 36,
            cpu_expert_layers,
            from_disk: false,
        }
    }

    #[test]
    fn passes_the_expert_placement() {
        let config = LaunchConfig {
            context_size: 4096,
            placement: placement(36, 30),
            threads: None,
            alias: None,
        };
        let flags = Flags::parse("-ncmoe, --n-cpu-moe N");
        let args = strings(&build_args(Path::new("m.gguf"), &config, &flags, 1));
        assert!(args.windows(2).any(|w| w == ["-ngl", "37"]));
        assert!(args.windows(2).any(|w| w == ["--n-cpu-moe", "30"]));
        assert!(!args.iter().any(|a| a.contains("mlock")));
    }

    #[test]
    fn builds_args_from_plan() {
        let config = LaunchConfig {
            context_size: 8192,
            placement: placement(28, 0),
            threads: Some(6),
            alias: None,
        };
        let args = build_args(
            Path::new("/models/qwen.gguf"),
            &config,
            &Flags::default(),
            41234,
        );
        assert_eq!(
            strings(&args),
            [
                "-m",
                "/models/qwen.gguf",
                "-c",
                "8192",
                "-ngl",
                "28",
                "-np",
                "1",
                "-t",
                "6",
                "--alias",
                "qwen.gguf",
                "--host",
                "127.0.0.1",
                "--port",
                "41234"
            ]
        );
    }

    #[test]
    fn passes_zero_gpu_layers_and_omits_unknown_threads() {
        let config = LaunchConfig {
            context_size: 2048,
            placement: placement(0, 0),
            threads: None,
            alias: Some("my-model".into()),
        };
        let args = strings(&build_args(
            Path::new("/models/m.gguf"),
            &config,
            &Flags::default(),
            8080,
        ));
        assert!(args.windows(2).any(|w| w == ["--alias", "my-model"]));
        assert!(args.windows(2).any(|w| w == ["-ngl", "0"]));
        assert!(!args.iter().any(|a| a == "-t"));
        assert!(args.windows(2).any(|w| w == ["--host", "127.0.0.1"]));
    }
}
