use std::io;
use std::path::PathBuf;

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
}
