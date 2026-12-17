use serde::Serialize;
use sysinfo::{CpuRefreshKind, RefreshKind, System};

use super::HardwareError;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CpuInfo {
    pub brand: Option<String>,
    pub vendor: Option<String>,
    pub architecture: String,
    pub physical_cores: Option<usize>,
    pub logical_cores: usize,
    pub base_frequency_mhz: Option<u64>,
    pub simd: Vec<SimdFeature>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum SimdFeature {
    #[serde(rename = "SSE4.2")]
    Sse42,
    #[serde(rename = "AVX")]
    Avx,
    #[serde(rename = "AVX2")]
    Avx2,
    #[serde(rename = "FMA")]
    Fma,
    #[serde(rename = "AVX-512F")]
    Avx512f,
    #[cfg_attr(not(target_arch = "aarch64"), allow(dead_code))]
    #[serde(rename = "NEON")]
    Neon,
}

pub fn detect() -> Result<CpuInfo, HardwareError> {
    let system =
        System::new_with_specifics(RefreshKind::nothing().with_cpu(CpuRefreshKind::nothing()))
            .map_err(|e| HardwareError::System(e.to_string()))?;

    let cpus = system.cpus();
    let first = cpus
        .first()
        .ok_or_else(|| HardwareError::System("no CPUs reported".into()))?;

    Ok(CpuInfo {
        brand: non_empty(first.brand()),
        vendor: non_empty(first.vendor_id()),
        architecture: System::cpu_arch(),
        physical_cores: System::physical_core_count().ok(),
        logical_cores: cpus.len(),
        base_frequency_mhz: base_frequency_mhz(),
        simd: detect_simd(),
    })
}

fn non_empty(value: &str) -> Option<String> {
    let value = value.trim();
    (!value.is_empty()).then(|| value.to_owned())
}

#[cfg(target_os = "linux")]
fn base_frequency_mhz() -> Option<u64> {
    use super::sysfs::{parse_u64, read_trimmed};
    use std::path::Path;

    let path = Path::new("/sys/devices/system/cpu/cpu0/cpufreq/base_frequency");
    read_trimmed(path)
        .ok()
        .flatten()
        .and_then(|v| parse_u64(&v))
        .map(khz_to_mhz)
}

// No reliable base-frequency source wired up for other platforms yet
#[cfg(not(target_os = "linux"))]
fn base_frequency_mhz() -> Option<u64> {
    None
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn khz_to_mhz(khz: u64) -> u64 {
    khz / 1000
}

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
fn detect_simd() -> Vec<SimdFeature> {
    let checks = [
        (is_x86_feature_detected!("sse4.2"), SimdFeature::Sse42),
        (is_x86_feature_detected!("avx"), SimdFeature::Avx),
        (is_x86_feature_detected!("avx2"), SimdFeature::Avx2),
        (is_x86_feature_detected!("fma"), SimdFeature::Fma),
        (is_x86_feature_detected!("avx512f"), SimdFeature::Avx512f),
    ];
    checks
        .into_iter()
        .filter_map(|(supported, feature)| supported.then_some(feature))
        .collect()
}

#[cfg(target_arch = "aarch64")]
fn detect_simd() -> Vec<SimdFeature> {
    if std::arch::is_aarch64_feature_detected!("neon") {
        vec![SimdFeature::Neon]
    } else {
        Vec::new()
    }
}

#[cfg(not(any(target_arch = "x86", target_arch = "x86_64", target_arch = "aarch64")))]
fn detect_simd() -> Vec<SimdFeature> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_khz_to_mhz() {
        assert_eq!(khz_to_mhz(2_400_000), 2400);
        assert_eq!(khz_to_mhz(999), 0);
    }

    #[test]
    fn treats_blank_strings_as_unknown() {
        assert_eq!(non_empty("  "), None);
        assert_eq!(non_empty(" Intel "), Some("Intel".to_owned()));
    }

    #[test]
    fn serializes_simd_names() {
        let json = serde_json::to_string(&[SimdFeature::Sse42, SimdFeature::Avx512f]).ok();
        assert_eq!(json.as_deref(), Some(r#"["SSE4.2","AVX-512F"]"#));
    }
}
