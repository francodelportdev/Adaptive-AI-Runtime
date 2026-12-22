use std::fs;
use std::io;
use std::path::{Path, PathBuf};

// Must match `identifier` in tauri.conf.json, so every frontend shares the same directories
pub const APP_IDENTIFIER: &str = "com.francodelport.adaptive-ai-runtime";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppPaths {
    pub config: PathBuf,
    pub data: PathBuf,
    // Holds the webview data; differs from `data` only on Windows
    pub local_data: PathBuf,
}

impl AppPaths {
    pub fn resolve() -> io::Result<Self> {
        let app_dir = |base: Option<PathBuf>| {
            base.map(|dir| dir.join(APP_IDENTIFIER)).ok_or_else(|| {
                io::Error::new(io::ErrorKind::NotFound, "no home directory was found")
            })
        };
        Ok(Self {
            config: app_dir(dirs::config_dir())?,
            data: app_dir(dirs::data_dir())?,
            local_data: app_dir(dirs::data_local_dir())?,
        })
    }

    pub fn backends(&self) -> PathBuf {
        self.data.join("backends")
    }

    // Creates the app's folders readable only by this user: they hold the settings, chat
    // history in the webview storage and the list of model files
    pub fn create_private(&self) -> io::Result<()> {
        for dir in [&self.config, &self.data, &self.local_data] {
            fs::create_dir_all(dir)?;
            restrict(dir)?;
        }
        Ok(())
    }
}

#[cfg(unix)]
fn restrict(dir: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
}

// Folders under the user profile are already private on Windows
#[cfg(not(unix))]
fn restrict(_dir: &Path) -> io::Result<()> {
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    #[test]
    fn app_folders_are_private() {
        let root = std::env::temp_dir().join(format!("paths-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let paths = AppPaths {
            config: root.join("config"),
            data: root.join("data"),
            local_data: root.join("local"),
        };
        fs::create_dir_all(&paths.data).expect("dir");
        fs::set_permissions(&paths.data, fs::Permissions::from_mode(0o755)).expect("chmod");
        paths.create_private().expect("create");
        for dir in [&paths.config, &paths.data, &paths.local_data] {
            let mode = fs::metadata(dir).expect("metadata").permissions().mode();
            assert_eq!(mode & 0o777, 0o700, "{}", dir.display());
        }
        let _ = fs::remove_dir_all(&root);
    }
}
