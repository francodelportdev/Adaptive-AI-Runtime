use std::fmt;

use super::release::{Asset, Release};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    Linux,
    Windows,
    Macos,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arch {
    X64,
    Arm64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Platform {
    pub os: Os,
    pub arch: Arch,
}

impl Platform {
    pub fn current() -> Option<Self> {
        let os = match std::env::consts::OS {
            "linux" => Os::Linux,
            "windows" => Os::Windows,
            "macos" => Os::Macos,
            _ => return None,
        };
        Some(Self {
            os,
            arch: parse_arch(std::env::consts::ARCH)?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Backend {
    Cpu,
    Metal,
    Vulkan,
    Cuda { major: u32, minor: u32 },
    Rocm(String),
    Sycl(String),
    Openvino(String),
    Opencl(String),
}

impl Backend {
    // These builds may rely on vendor runtimes that the archive does not include
    pub fn needs_vendor_runtime(&self) -> bool {
        matches!(
            self,
            Self::Rocm(_) | Self::Sycl(_) | Self::Openvino(_) | Self::Opencl(_)
        )
    }

    pub fn uses_gpu(&self) -> bool {
        // OpenVINO can legitimately run on the CPU alone
        !matches!(self, Self::Cpu | Self::Openvino(_))
    }
}

// The variant id, also used in directory names
impl fmt::Display for Backend {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (name, detail) = match self {
            Self::Cpu => ("cpu", ""),
            Self::Metal => ("metal", ""),
            Self::Vulkan => ("vulkan", ""),
            Self::Cuda { major, minor } => return write!(f, "cuda-{major}.{minor}"),
            Self::Rocm(detail) => ("rocm", detail.as_str()),
            Self::Sycl(detail) => ("sycl", detail.as_str()),
            Self::Openvino(detail) => ("openvino", detail.as_str()),
            Self::Opencl(detail) => ("opencl", detail.as_str()),
        };
        f.write_str(name)?;
        if !detail.is_empty() {
            write!(f, "-{detail}")?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssetKind {
    Binaries,
    CudaRuntime,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssetClass {
    pub kind: AssetKind,
    pub platform: Platform,
    pub backend: Backend,
}

fn parse_arch(token: &str) -> Option<Arch> {
    match token {
        "x64" | "x86_64" | "amd64" => Some(Arch::X64),
        "arm64" | "aarch64" => Some(Arch::Arm64),
        _ => None,
    }
}

// Reads "<kind>-...-bin-<os>[-<backend>]-<arch>"; anything unrecognized is skipped, not guessed
pub fn classify(name: &str) -> Option<AssetClass> {
    let stem = name
        .strip_suffix(".tar.gz")
        .or_else(|| name.strip_suffix(".zip"))?;
    if !stem
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_'))
    {
        return None;
    }
    let (prefix, target) = stem.split_once("-bin-")?;
    let kind = if prefix.starts_with("cudart-") {
        AssetKind::CudaRuntime
    } else if prefix.starts_with("llama-") {
        AssetKind::Binaries
    } else {
        return None;
    };

    let tokens: Vec<&str> = target.split('-').collect();
    let (os, middle, arch) = match tokens.as_slice() {
        [os, middle @ .., arch] => (*os, middle, parse_arch(arch)?),
        _ => return None,
    };
    let os = match os {
        "ubuntu" | "linux" => Os::Linux,
        "win" | "windows" => Os::Windows,
        "macos" => Os::Macos,
        _ => return None,
    };
    let backend = match middle {
        [] if os == Os::Macos && arch == Arch::Arm64 => Backend::Metal,
        [] | ["cpu"] => Backend::Cpu,
        ["metal"] => Backend::Metal,
        ["vulkan"] => Backend::Vulkan,
        ["cuda", version] => {
            let (major, minor) = version.split_once('.').unwrap_or((version, "0"));
            Backend::Cuda {
                major: major.parse().ok()?,
                minor: minor.parse().ok()?,
            }
        }
        ["rocm" | "hip", detail @ ..] => Backend::Rocm(detail.join("-")),
        ["sycl", detail @ ..] => Backend::Sycl(detail.join("-")),
        ["openvino", detail @ ..] => Backend::Openvino(detail.join("-")),
        ["opencl", detail @ ..] => Backend::Opencl(detail.join("-")),
        _ => return None,
    };
    if kind == AssetKind::CudaRuntime && !matches!(backend, Backend::Cuda { .. }) {
        return None;
    }
    Some(AssetClass {
        kind,
        platform: Platform { os, arch },
        backend,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Variant {
    pub backend: Backend,
    // The binaries, followed by the CUDA runtime when there is one
    pub assets: Vec<Asset>,
}

pub fn variants_for(release: &Release, platform: Platform) -> Vec<Variant> {
    let classified: Vec<(AssetClass, &Asset)> = release
        .assets
        .iter()
        .filter_map(|asset| Some((classify(&asset.name)?, asset)))
        .filter(|(class, _)| class.platform == platform)
        .collect();

    classified
        .iter()
        .filter(|(class, _)| class.kind == AssetKind::Binaries)
        .map(|(class, asset)| Variant {
            backend: class.backend.clone(),
            assets: std::iter::once((*asset).clone())
                .chain(
                    classified
                        .iter()
                        .filter(|(other, _)| {
                            other.kind == AssetKind::CudaRuntime && other.backend == class.backend
                        })
                        .map(|(_, runtime)| (*runtime).clone()),
                )
                .collect(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::release::fixtures::binaries_release;
    use super::*;

    fn ids(os: Os, arch: Arch) -> Vec<String> {
        variants_for(&binaries_release(), Platform { os, arch })
            .iter()
            .map(|v| v.backend.to_string())
            .collect()
    }

    #[test]
    fn classifies_the_real_release() {
        assert_eq!(
            ids(Os::Linux, Arch::X64),
            [
                "cuda-12.8",
                "cuda-13.5",
                "openvino-2026.5",
                "rocm-10.0",
                "sycl-fp16",
                "sycl-fp32",
                "vulkan",
                "cpu"
            ]
        );
        assert_eq!(ids(Os::Linux, Arch::Arm64), ["cpu", "cuda-13.5", "vulkan"]);
        assert_eq!(
            ids(Os::Windows, Arch::X64),
            [
                "cpu",
                "cuda-12.4",
                "cuda-13.5",
                "openvino-2026.5",
                "rocm-10.0",
                "sycl",
                "vulkan"
            ]
        );
        assert_eq!(
            ids(Os::Windows, Arch::Arm64),
            ["cpu", "cuda-13.5", "opencl-adreno", "vulkan"]
        );
        assert_eq!(ids(Os::Macos, Arch::Arm64), ["metal"]);
        assert_eq!(ids(Os::Macos, Arch::X64), ["cpu"]);
    }

    #[test]
    fn skips_assets_for_other_targets() {
        for name in [
            "llama-b12977-bin-android-arm64.tar.gz",
            "llama-b12977-bin-linux-arm64-snapdragon.tar.gz",
            "llama-b12977-bin-ubuntu-26.04-s390x.tar.gz",
            "llama-b12977-ui.tar.gz",
            "llama-b12977-xcframework.zip",
            "nightly-tag.txt",
            "llama-b1-bin-ubuntu-rocm-../../x-x64.zip",
        ] {
            assert_eq!(classify(name), None, "{name}");
        }
    }

    #[test]
    fn pairs_cuda_builds_with_their_runtime() {
        for os in [Os::Linux, Os::Windows] {
            let platform = Platform {
                os,
                arch: Arch::X64,
            };
            for variant in variants_for(&binaries_release(), platform) {
                let is_cuda = matches!(variant.backend, Backend::Cuda { .. });
                assert_eq!(variant.assets.len(), if is_cuda { 2 } else { 1 });
                assert!(variant.assets[0].name.starts_with("llama-"));
                if is_cuda {
                    assert!(variant.assets[1].name.starts_with("cudart-"));
                    assert!(
                        variant.assets[1]
                            .name
                            .contains(&variant.backend.to_string())
                    );
                }
            }
        }
    }
}
