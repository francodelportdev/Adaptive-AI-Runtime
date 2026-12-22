use serde::Serialize;

use crate::hardware::{CudaSupport, GpuInfo, GpuMemoryType, GpuVendor};

use super::variant::{Backend, Variant};

// CUDA 13 dropped GPUs older than Turing (compute capability 7.5), even on drivers that report 13
const CUDA_13_MIN_CAPABILITY: (u32, u32) = (7, 5);
const CUDA_DEFAULT_MAJOR: u32 = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ChoiceReason {
    NvidiaCuda,
    NvidiaVulkanFallback,
    DedicatedGpuVulkan,
    AppleMetal,
    IntegratedGpuCpu,
    NoGpuCpu,
    GpuBuildUnavailable,
}

fn is_nvidia_with_vram(gpu: &GpuInfo) -> bool {
    gpu.vendor == GpuVendor::Nvidia
        && gpu.memory_type == GpuMemoryType::Dedicated
        && gpu.vram_total_bytes.is_some()
}

fn runs_cuda(support: Option<&CudaSupport>, major: u32) -> bool {
    let driver_major = support.and_then(|s| s.driver_major);
    if major <= CUDA_DEFAULT_MAJOR {
        // With an unknown driver, CUDA 12 is the safe default
        return driver_major.map_or(major == CUDA_DEFAULT_MAJOR, |driver| driver >= major);
    }
    driver_major.is_some_and(|driver| driver >= major)
        && support
            .and_then(|s| s.compute_capability)
            .is_some_and(|capability| capability >= CUDA_13_MIN_CAPABILITY)
}

pub fn is_compatible(backend: &Backend, gpus: &[GpuInfo]) -> bool {
    let has = |vendor| gpus.iter().any(|gpu| gpu.vendor == vendor);
    match backend {
        Backend::Cpu | Backend::Metal => true,
        Backend::Vulkan => !gpus.is_empty(),
        Backend::Cuda { major, .. } => gpus
            .iter()
            .filter(|gpu| is_nvidia_with_vram(gpu))
            .any(|gpu| runs_cuda(gpu.cuda.as_ref(), *major)),
        Backend::Rocm(_) => has(GpuVendor::Amd),
        Backend::Sycl(_) | Backend::Openvino(_) => has(GpuVendor::Intel),
        // Only published for Adreno GPUs, which are not detected
        Backend::Opencl(_) => false,
    }
}

pub fn choose<'a>(
    variants: &'a [Variant],
    gpus: &[GpuInfo],
) -> Option<(&'a Variant, ChoiceReason)> {
    let find = |wanted: &Backend| variants.iter().find(|v| v.backend == *wanted);
    let cpu = |reason| find(&Backend::Cpu).map(|v| (v, reason));

    if let Some(metal) = find(&Backend::Metal) {
        return Some((metal, ChoiceReason::AppleMetal));
    }

    let has_dedicated = gpus
        .iter()
        .any(|gpu| gpu.memory_type == GpuMemoryType::Dedicated);
    if !has_dedicated {
        return cpu(if gpus.is_empty() {
            ChoiceReason::NoGpuCpu
        } else {
            ChoiceReason::IntegratedGpuCpu
        });
    }

    let cuda = variants
        .iter()
        .filter(|v| is_compatible(&v.backend, gpus))
        .filter_map(|v| match v.backend {
            Backend::Cuda { major, minor } => Some(((major, minor), v)),
            _ => None,
        })
        .max_by_key(|(version, _)| *version);
    if let Some((_, variant)) = cuda {
        return Some((variant, ChoiceReason::NvidiaCuda));
    }

    let nvidia = gpus.iter().any(|gpu| gpu.vendor == GpuVendor::Nvidia);
    match find(&Backend::Vulkan) {
        Some(vulkan) if nvidia => Some((vulkan, ChoiceReason::NvidiaVulkanFallback)),
        Some(vulkan) => Some((vulkan, ChoiceReason::DedicatedGpuVulkan)),
        None => cpu(ChoiceReason::GpuBuildUnavailable),
    }
}

// The recommended variant first, then the ones most likely to help on this hardware.
// Those that may need extra vendor software go last
pub fn sort_by_relevance(variants: &mut [&Variant], recommended: &Backend) {
    variants.sort_by_key(|v| {
        let (rank, version) = match &v.backend {
            Backend::Metal => (0, None),
            Backend::Cuda { major, minor } => (1, Some((*major, *minor))),
            Backend::Vulkan => (2, None),
            Backend::Cpu => (3, None),
            Backend::Rocm(_) => (4, None),
            Backend::Sycl(_) => (5, None),
            Backend::Openvino(_) => (6, None),
            Backend::Opencl(_) => (7, None),
        };
        (v.backend != *recommended, rank, std::cmp::Reverse(version))
    });
}

// Display name of the variant that would enable a dedicated GPU, known without the release list
pub fn suggested_gpu_variant(gpus: &[GpuInfo]) -> &'static str {
    let cuda = Backend::Cuda {
        major: CUDA_DEFAULT_MAJOR,
        minor: 0,
    };
    if is_compatible(&cuda, gpus) {
        "CUDA"
    } else {
        "Vulkan"
    }
}

#[cfg(test)]
mod tests {
    use super::super::release::fixtures::binaries_release;
    use super::super::variant::{Arch, Os, Platform, variants_for};
    use super::*;
    use crate::hardware::GpuSource;

    fn linux() -> Vec<Variant> {
        variants_for(
            &binaries_release(),
            Platform {
                os: Os::Linux,
                arch: Arch::X64,
            },
        )
    }

    fn gpu(vendor: GpuVendor, memory_type: GpuMemoryType) -> GpuInfo {
        GpuInfo {
            vendor,
            name: None,
            memory_type,
            vram_total_bytes: (memory_type == GpuMemoryType::Dedicated).then_some(8 << 30),
            vram_available_bytes: None,
            source: GpuSource::Sysfs,
            cuda: None,
        }
    }

    fn nvidia(driver_major: Option<u32>, compute_capability: Option<(u32, u32)>) -> GpuInfo {
        GpuInfo {
            cuda: Some(CudaSupport {
                driver_major,
                compute_capability,
            }),
            ..gpu(GpuVendor::Nvidia, GpuMemoryType::Dedicated)
        }
    }

    fn chosen(variants: &[Variant], gpus: &[GpuInfo]) -> (String, ChoiceReason) {
        let (variant, reason) = choose(variants, gpus).expect("choice");
        (variant.backend.to_string(), reason)
    }

    #[test]
    fn integrated_or_missing_gpu_uses_cpu() {
        let intel = gpu(GpuVendor::Intel, GpuMemoryType::Shared);
        assert_eq!(
            chosen(&linux(), &[intel]),
            ("cpu".into(), ChoiceReason::IntegratedGpuCpu)
        );
        assert_eq!(
            chosen(&linux(), &[]),
            ("cpu".into(), ChoiceReason::NoGpuCpu)
        );
    }

    #[test]
    fn dedicated_amd_and_intel_use_vulkan() {
        for vendor in [GpuVendor::Amd, GpuVendor::Intel] {
            assert_eq!(
                chosen(&linux(), &[gpu(vendor, GpuMemoryType::Dedicated)]),
                ("vulkan".into(), ChoiceReason::DedicatedGpuVulkan)
            );
        }
    }

    #[test]
    fn nvidia_cuda_version_follows_driver_and_gpu() {
        let cases = [
            (nvidia(Some(13), Some((8, 9))), "cuda-13.5"),
            // Pascal on a CUDA 13 driver
            (nvidia(Some(13), Some((6, 1))), "cuda-12.8"),
            (nvidia(Some(13), None), "cuda-12.8"),
            (nvidia(Some(12), Some((8, 9))), "cuda-12.8"),
            (nvidia(None, None), "cuda-12.8"),
        ];
        for (gpu, expected) in cases {
            assert_eq!(
                chosen(&linux(), &[gpu]),
                (expected.into(), ChoiceReason::NvidiaCuda)
            );
        }
    }

    #[test]
    fn nvidia_without_usable_cuda_falls_back_to_vulkan() {
        let no_driver = GpuInfo {
            vram_total_bytes: None,
            ..gpu(GpuVendor::Nvidia, GpuMemoryType::Dedicated)
        };
        for gpu in [nvidia(Some(11), Some((7, 5))), no_driver] {
            assert_eq!(
                chosen(&linux(), &[gpu]),
                ("vulkan".into(), ChoiceReason::NvidiaVulkanFallback)
            );
        }
    }

    #[test]
    fn falls_back_to_cpu_when_no_gpu_build_exists() {
        let cpu_only: Vec<Variant> = linux()
            .into_iter()
            .filter(|v| v.backend == Backend::Cpu)
            .collect();
        assert_eq!(
            chosen(&cpu_only, &[nvidia(Some(13), Some((8, 9)))]),
            ("cpu".into(), ChoiceReason::GpuBuildUnavailable)
        );
        assert!(choose(&[], &[]).is_none());
    }

    #[test]
    fn vendor_specific_variants_go_last() {
        let sorted = |gpus: &[GpuInfo]| -> Vec<String> {
            let variants = linux();
            let (recommended, _) = choose(&variants, gpus).expect("choice");
            let mut compatible: Vec<&Variant> = variants
                .iter()
                .filter(|v| is_compatible(&v.backend, gpus))
                .collect();
            sort_by_relevance(&mut compatible, &recommended.backend);
            compatible.iter().map(|v| v.backend.to_string()).collect()
        };
        assert_eq!(
            sorted(&[gpu(GpuVendor::Intel, GpuMemoryType::Shared)]),
            ["cpu", "vulkan", "sycl-fp16", "sycl-fp32", "openvino-2026.5"]
        );
        assert_eq!(
            sorted(&[nvidia(Some(13), Some((8, 9)))]),
            ["cuda-13.5", "cuda-12.8", "vulkan", "cpu"]
        );
        assert_eq!(
            sorted(&[gpu(GpuVendor::Amd, GpuMemoryType::Dedicated)]),
            ["vulkan", "cpu", "rocm-10.0"]
        );
    }

    #[test]
    fn suggests_the_gpu_variant_for_the_hardware() {
        let amd = gpu(GpuVendor::Amd, GpuMemoryType::Dedicated);
        assert_eq!(suggested_gpu_variant(&[amd]), "Vulkan");
        assert_eq!(
            suggested_gpu_variant(&[nvidia(Some(13), Some((8, 9)))]),
            "CUDA"
        );
        assert_eq!(
            suggested_gpu_variant(&[nvidia(Some(11), Some((7, 5)))]),
            "Vulkan"
        );
    }

    #[test]
    fn apple_silicon_uses_metal() {
        let mac = variants_for(
            &binaries_release(),
            Platform {
                os: Os::Macos,
                arch: Arch::Arm64,
            },
        );
        assert_eq!(
            chosen(&mac, &[]),
            ("metal".into(), ChoiceReason::AppleMetal)
        );
    }

    #[test]
    fn cpu_is_always_compatible() {
        assert!(is_compatible(&Backend::Cpu, &[]));
        assert!(!is_compatible(&Backend::Vulkan, &[]));
        assert!(!is_compatible(
            &Backend::Cuda {
                major: 12,
                minor: 8
            },
            &[gpu(GpuVendor::Amd, GpuMemoryType::Dedicated)]
        ));
    }
}
