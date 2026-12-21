use std::collections::HashSet;
use std::ffi::OsString;

use crate::recommender::{Plan, PlanStatus};

// Command-line flags a llama.cpp tool accepts, read from its --help
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Flags(HashSet<String>);

impl Flags {
    // Each option starts its line with its names: "-ncmoe, --n-cpu-moe N   description"
    pub fn parse(help: &str) -> Self {
        let names = |line: &str| {
            line.split([' ', ','])
                .filter(|word| !word.is_empty())
                .take_while(|word| word.len() > 1 && word.starts_with('-'))
                .map(str::to_owned)
                .collect::<Vec<_>>()
        };
        Self(help.lines().flat_map(|line| names(line.trim())).collect())
    }

    fn has(&self, flag: &str) -> bool {
        self.0.contains(flag)
    }

    // Whether experts can stay on the CPU while the rest of their layer is on the GPU
    pub fn can_place_experts(&self) -> bool {
        self.has("--n-cpu-moe") || self.has("--override-tensor")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Server,
    Bench,
}

// Where a plan puts the weights, in the terms of llama.cpp's flags
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placement {
    pub gpu_layers: u64,
    pub total_layers: u64,
    // The first layers' experts stay on the CPU; 0 when every offloaded layer moves whole
    pub cpu_expert_layers: u64,
    pub from_disk: bool,
}

impl From<&Plan> for Placement {
    fn from(plan: &Plan) -> Self {
        let on_cpu = plan
            .gpu_expert_layers
            .map_or(0, |experts| plan.total_layers - experts);
        Self {
            gpu_layers: plan.gpu_layers,
            total_layers: plan.total_layers,
            cpu_expert_layers: if on_cpu > plan.total_layers - plan.gpu_layers {
                on_cpu
            } else {
                0
            },
            from_disk: plan.status == PlanStatus::RunsFromDisk,
        }
    }
}

impl Placement {
    // -ngl is always passed, even as 0, because recent llama.cpp builds offload by default.
    // llama.cpp counts the output projection as one more layer
    fn gpu_layers_arg(&self) -> u64 {
        if self.gpu_layers > 0 && self.gpu_layers == self.total_layers {
            self.gpu_layers + 1
        } else {
            self.gpu_layers
        }
    }

    // Whether the arguments depend on what the backend supports
    pub fn needs_flags(&self) -> bool {
        self.cpu_expert_layers > 0 || self.from_disk
    }

    pub fn args(&self, flags: &Flags, tool: Tool) -> Vec<OsString> {
        let mut args: Vec<OsString> = vec!["-ngl".into(), self.gpu_layers_arg().to_string().into()];
        if self.cpu_expert_layers > 0 {
            args.extend(self.expert_args(flags));
        }
        if self.from_disk {
            // Repacking copies the weights out of the memory map into RAM that cannot be reclaimed
            match tool {
                Tool::Server if flags.has("--no-repack") => args.push("--no-repack".into()),
                Tool::Bench if flags.has("--repack") => {
                    args.extend(["--repack".into(), "0".into()]);
                }
                _ => {}
            }
            // The default already maps the file; never mlock, which would pin it whole
            if flags.has("--load-mode") {
                args.extend(["--load-mode".into(), "mmap".into()]);
            }
            // Warming up runs every expert, which reads the whole model from disk
            if flags.has("--no-warmup") {
                args.push("--no-warmup".into());
            }
        }
        args
    }

    fn expert_args(&self, flags: &Flags) -> Vec<OsString> {
        if flags.has("--n-cpu-moe") {
            return vec![
                "--n-cpu-moe".into(),
                self.cpu_expert_layers.to_string().into(),
            ];
        }
        if self.cpu_expert_layers == self.total_layers && flags.has("--cpu-moe") {
            return vec!["--cpu-moe".into()];
        }
        let layers: Vec<String> = (0..self.cpu_expert_layers).map(|i| i.to_string()).collect();
        vec![
            "--override-tensor".into(),
            format!(r"blk\.({})\.ffn_.*_exps=CPU", layers.join("|")).into(),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SERVER_HELP: &str = "\
--repack, -nr, --no-repack              whether to enable weight repacking (default: enabled)
-lm,   --load-mode MODE                 model loading mode (default: auto)
                                        - auto: mmap, unless a device does not support it
-ot,   --override-tensor <tensor name pattern>=<buffer type>,...
-cmoe, --cpu-moe                        keep all Mixture of Experts (MoE) weights in the CPU
-ncmoe, --n-cpu-moe N                   keep the MoE weights of the first N layers in the CPU
                                        (dense models; use --n-cpu-ffn)
--warmup, --no-warmup                   whether to perform warmup with an empty run
";
    const BENCH_HELP: &str = "\
  --no-warmup                                 skip warmup runs before benchmarking
  -ncmoe, --n-cpu-moe <n>                           (default: 0)
  -lm, --load-mode <auto|none|mmap|mlock|mmap+mlock|dio> (default: auto)
  -ot --override-tensor <tensor name pattern>=<buffer type>;...
  --repack <0|1>                                    (default: 1)
";

    fn placement(gpu_layers: u64, cpu_expert_layers: u64, from_disk: bool) -> Placement {
        Placement {
            gpu_layers,
            total_layers: 4,
            cpu_expert_layers,
            from_disk,
        }
    }

    fn args(placement: Placement, help: &str, tool: Tool) -> String {
        let args = placement.args(&Flags::parse(help), tool);
        let args: Vec<_> = args.iter().map(|a| a.to_string_lossy()).collect();
        args.join(" ")
    }

    #[test]
    fn reads_flags_from_help() {
        let flags = Flags::parse(SERVER_HELP);
        for flag in ["-ot", "--override-tensor", "-ncmoe", "--n-cpu-moe", "-nr"] {
            assert!(flags.has(flag), "{flag}");
        }
        // Mentioned in a description or as a list bullet
        assert!(!flags.has("--n-cpu-ffn"));
        assert!(!flags.has("-"));
        assert!(flags.can_place_experts());
        assert!(!Flags::default().can_place_experts());
    }

    #[test]
    fn places_whole_layers_without_extra_flags() {
        let server = |p| args(p, SERVER_HELP, Tool::Server);
        assert_eq!(server(placement(0, 0, false)), "-ngl 0");
        assert_eq!(server(placement(3, 0, false)), "-ngl 3");
        // One more for the output projection
        assert_eq!(server(placement(4, 0, false)), "-ngl 5");
    }

    #[test]
    fn keeps_experts_on_the_cpu_with_what_exists() {
        let split = placement(4, 3, false);
        assert_eq!(
            args(split, SERVER_HELP, Tool::Server),
            "-ngl 5 --n-cpu-moe 3"
        );
        assert_eq!(args(split, BENCH_HELP, Tool::Bench), "-ngl 5 --n-cpu-moe 3");
        let old = "-ot, --override-tensor X\n-cmoe, --cpu-moe\n";
        assert_eq!(
            args(split, old, Tool::Server),
            r"-ngl 5 --override-tensor blk\.(0|1|2)\.ffn_.*_exps=CPU"
        );
        assert_eq!(
            args(placement(2, 4, false), old, Tool::Server),
            "-ngl 2 --cpu-moe"
        );
    }

    #[test]
    fn disk_plans_stay_memory_mapped() {
        let disk = placement(0, 0, true);
        assert_eq!(
            args(disk, SERVER_HELP, Tool::Server),
            "-ngl 0 --no-repack --load-mode mmap --no-warmup"
        );
        assert_eq!(
            args(disk, BENCH_HELP, Tool::Bench),
            "-ngl 0 --repack 0 --load-mode mmap --no-warmup"
        );
        assert_eq!(args(disk, "", Tool::Server), "-ngl 0");
        assert_eq!(
            args(placement(4, 4, true), SERVER_HELP, Tool::Server),
            "-ngl 5 --n-cpu-moe 4 --no-repack --load-mode mmap --no-warmup"
        );
    }
}
