use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PowerInfo {
    // None when no power supply is reported, as on most desktops
    pub on_ac: Option<bool>,
    // energy_performance_preference; the most saving one when CPUs differ
    pub energy_preference: Option<String>,
    pub power_saving: bool,
}

// Preferences that slow the CPU down, most saving first
const SAVING_PREFERENCES: [&str; 2] = ["power", "balance_power"];

impl PowerInfo {
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    fn new(on_ac: Option<bool>, preferences: Vec<String>) -> Self {
        let saving = saving_preference(&preferences).map(str::to_owned);
        Self {
            on_ac,
            power_saving: saving.is_some(),
            energy_preference: saving.or_else(|| preferences.into_iter().next()),
        }
    }

    pub fn saving_preference(&self) -> Option<&'static str> {
        saving_preference(self.energy_preference.as_slice())
    }
}

fn saving_preference(preferences: &[String]) -> Option<&'static str> {
    SAVING_PREFERENCES
        .into_iter()
        .find(|saving| preferences.iter().any(|p| p == saving))
}

#[cfg(target_os = "linux")]
pub fn detect() -> Option<PowerInfo> {
    linux::detect(std::path::Path::new("/sys"))
}

// No equivalent setting is read on other platforms yet
#[cfg(not(target_os = "linux"))]
pub fn detect() -> Option<PowerInfo> {
    None
}

#[cfg(target_os = "linux")]
mod linux {
    use std::path::{Path, PathBuf};

    use super::PowerInfo;
    use crate::hardware::sysfs::read_trimmed;

    // Unreadable files count as not exposed: power mode is only informative
    pub fn detect(sys: &Path) -> Option<PowerInfo> {
        let preferences: Vec<String> = entries(&sys.join("devices/system/cpu/cpufreq"))
            .iter()
            .filter_map(|policy| read(&policy.join("energy_performance_preference")))
            .collect();
        let chargers: Vec<bool> = entries(&sys.join("class/power_supply"))
            .iter()
            .filter(|supply| {
                read(&supply.join("type")).is_some_and(|kind| kind == "Mains" || kind == "USB")
            })
            .filter_map(|supply| read(&supply.join("online")))
            .map(|online| online != "0")
            .collect();
        let on_ac = (!chargers.is_empty()).then(|| chargers.contains(&true));
        (on_ac.is_some() || !preferences.is_empty()).then(|| PowerInfo::new(on_ac, preferences))
    }

    fn read(path: &Path) -> Option<String> {
        read_trimmed(path).ok().flatten()
    }

    fn entries(dir: &Path) -> Vec<PathBuf> {
        let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .collect();
        entries.sort();
        entries
    }

    #[cfg(test)]
    mod tests {
        use std::fs;

        use super::*;

        fn detect_with(name: &str, files: &[(&str, &str)]) -> Option<PowerInfo> {
            let sys = std::env::temp_dir().join(format!("power-{name}-{}", std::process::id()));
            for (path, content) in files {
                let path = sys.join(path);
                fs::create_dir_all(path.parent().expect("parent")).expect("create");
                fs::write(path, content).expect("write");
            }
            let power = detect(&sys);
            let _ = fs::remove_dir_all(&sys);
            power
        }

        const POLICY0: &str = "devices/system/cpu/cpufreq/policy0/energy_performance_preference";
        const POLICY1: &str = "devices/system/cpu/cpufreq/policy1/energy_performance_preference";

        #[test]
        fn one_saving_cpu_is_enough() {
            let power = detect_with(
                "saving",
                &[
                    (POLICY0, "balance_performance\n"),
                    (POLICY1, "balance_power\n"),
                    ("class/power_supply/AC/type", "Mains\n"),
                    ("class/power_supply/AC/online", "0\n"),
                    ("class/power_supply/BAT0/type", "Battery\n"),
                ],
            )
            .expect("power");
            assert!(power.power_saving);
            assert_eq!(power.saving_preference(), Some("balance_power"));
            assert_eq!(power.on_ac, Some(false));
        }

        #[test]
        fn performance_is_not_saving() {
            let power = detect_with(
                "performance",
                &[
                    (POLICY0, "performance\n"),
                    ("class/power_supply/AC/type", "Mains\n"),
                    ("class/power_supply/AC/online", "1\n"),
                ],
            )
            .expect("power");
            assert!(!power.power_saving);
            assert_eq!(power.saving_preference(), None);
            assert_eq!(power.energy_preference.as_deref(), Some("performance"));
            assert_eq!(power.on_ac, Some(true));
        }

        #[test]
        fn is_unknown_when_nothing_is_exposed() {
            assert_eq!(detect_with("none", &[]), None);
        }
    }
}
