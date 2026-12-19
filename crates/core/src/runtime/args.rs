use std::ffi::OsString;
use std::path::Path;

use crate::recommender::Plan;

pub const LOCALHOST: &str = "127.0.0.1";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchConfig {
    pub context_size: u64,
    pub gpu_layers: u64,
    pub threads: Option<usize>,
    // Name llama-server reports as `model`; the file name when None, so its path never leaks
    pub alias: Option<String>,
}

impl From<&Plan> for LaunchConfig {
    fn from(plan: &Plan) -> Self {
        Self {
            context_size: plan.context_size,
            gpu_layers: plan.gpu_layers,
            threads: plan.threads,
            alias: None,
        }
    }
}

// -ngl is always passed, even as 0, because recent llama.cpp builds offload by default
pub fn build_args(model: &Path, config: &LaunchConfig, port: u16) -> Vec<OsString> {
    let mut args: Vec<OsString> = vec![
        "-m".into(),
        model.as_os_str().to_owned(),
        "-c".into(),
        config.context_size.to_string().into(),
        "-ngl".into(),
        config.gpu_layers.to_string().into(),
        // Single-user app: one slot gets the whole context
        "-np".into(),
        "1".into(),
    ];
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

    #[test]
    fn builds_args_from_plan() {
        let config = LaunchConfig {
            context_size: 8192,
            gpu_layers: 28,
            threads: Some(6),
            alias: None,
        };
        let args = build_args(Path::new("/models/qwen.gguf"), &config, 41234);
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
            gpu_layers: 0,
            threads: None,
            alias: Some("my-model".into()),
        };
        let args = strings(&build_args(Path::new("/models/m.gguf"), &config, 8080));
        assert!(args.windows(2).any(|w| w == ["--alias", "my-model"]));
        assert!(args.windows(2).any(|w| w == ["-ngl", "0"]));
        assert!(!args.iter().any(|a| a == "-t"));
        assert!(args.windows(2).any(|w| w == ["--host", "127.0.0.1"]));
    }
}
