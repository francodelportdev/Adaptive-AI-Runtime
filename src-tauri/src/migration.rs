use std::path::{Path, PathBuf};
use std::{fs, io};

use tauri::{AppHandle, Manager};

use crate::backends::Registry;
use crate::runtime::RuntimeSettings;

// Misspelled identifier used before the first release
const OLD_IDENTIFIER: &str = "com.francodelport.adaptativeairuntime";

type MigrationResult = Result<(), Box<dyn std::error::Error>>;

// Must run before any window opens, because the webview creates the new data dir
pub fn migrate_old_identifier(app: &AppHandle) -> MigrationResult {
    let path = app.path();
    let config_dir = path.app_config_dir()?;
    // Some platforms use the same dir for several of these; the later ones are then no-ops
    let dirs = [
        path.app_data_dir()?,
        path.app_local_data_dir()?,
        config_dir.clone(),
    ];
    migrate(&dirs, &config_dir)
}

fn migrate(dirs: &[PathBuf], config_dir: &Path) -> MigrationResult {
    for new in dirs {
        move_dir(&old_dir(new), new)?;
    }
    // Checked on every start, so an interrupted migration is completed
    update_paths(dirs, config_dir)
}

fn old_dir(new: &Path) -> PathBuf {
    new.with_file_name(OLD_IDENTIFIER)
}

fn move_dir(old: &Path, new: &Path) -> io::Result<()> {
    if old.is_dir() && !new.exists() {
        fs::rename(old, new)?;
    }
    Ok(())
}

// Saved files hold absolute paths into the moved dirs
fn update_paths(dirs: &[PathBuf], config_dir: &Path) -> MigrationResult {
    let mut registry = Registry::load(config_dir);
    let mut changed = false;
    for backend in &mut registry.installed {
        changed |= relocate(&mut backend.dir, dirs);
        changed |= relocate(&mut backend.server_path, dirs);
    }
    if changed {
        registry.save(config_dir)?;
    }

    let mut settings = RuntimeSettings::load(config_dir);
    if let Some(path) = &mut settings.llama_server_path
        && relocate(path, dirs)
    {
        settings.save(config_dir)?;
    }
    Ok(())
}

// Only touches paths whose old dir is gone
fn relocate(path: &mut PathBuf, dirs: &[PathBuf]) -> bool {
    for new in dirs {
        let old = old_dir(new);
        if let Ok(rest) = path.strip_prefix(&old)
            && !old.exists()
        {
            *path = new.join(rest);
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    const NEW_IDENTIFIER: &str = "com.francodelport.adaptive-ai-runtime";

    struct Dirs {
        root: PathBuf,
        data: PathBuf,
        config: PathBuf,
    }

    impl Dirs {
        fn new(name: &str) -> Self {
            let root =
                std::env::temp_dir().join(format!("migration-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            let data = root.join("data").join(NEW_IDENTIFIER);
            let config = root.join("config").join(NEW_IDENTIFIER);
            fs::create_dir_all(root.join("data")).expect("create");
            fs::create_dir_all(root.join("config")).expect("create");
            Self { root, data, config }
        }

        fn run(&self) {
            let dirs = [self.data.clone(), self.data.clone(), self.config.clone()];
            migrate(&dirs, &self.config).expect("migrate");
        }

        fn server(data_dir: &Path) -> PathBuf {
            data_dir.join("backends/b1-cpu/llama-server")
        }

        fn write_old_data(&self) {
            let server = Self::server(&old_dir(&self.data));
            fs::create_dir_all(server.parent().expect("parent")).expect("create");
            fs::write(server, "server").expect("write");
        }

        fn write_config(&self, config_dir: &Path, custom_path: &Path) {
            let server = Self::server(&old_dir(&self.data));
            let registry: Registry = serde_json::from_value(serde_json::json!({
                "active": "b1-cpu",
                "installed": [{
                    "id": "b1-cpu", "build": 1, "variant": "cpu",
                    "dir": server.parent(), "serverPath": server,
                    "installedAtUnix": 0, "checksumVerified": true, "devices": []
                }]
            }))
            .expect("registry");
            registry.save(config_dir).expect("save");
            let settings = RuntimeSettings {
                llama_server_path: Some(custom_path.into()),
                health_timeout_secs: 42,
            };
            settings.save(config_dir).expect("save");
        }
    }

    impl Drop for Dirs {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn moves_both_dirs_and_keeps_the_active_backend_working() {
        let dirs = Dirs::new("moves");
        dirs.write_old_data();
        dirs.write_config(&old_dir(&dirs.config), Path::new("/opt/llama-server"));
        dirs.run();

        assert!(!old_dir(&dirs.data).exists());
        assert!(!old_dir(&dirs.config).exists());
        let registry = Registry::load(&dirs.config);
        let active = registry.active().expect("active");
        assert_eq!(active.server_path, Dirs::server(&dirs.data));
        assert_eq!(Some(active.dir.as_path()), active.server_path.parent());
        assert!(active.server_path.is_file());
        let settings = RuntimeSettings::load(&dirs.config);
        assert_eq!(settings.health_timeout_secs, 42);
        assert_eq!(settings.llama_server_path, Some("/opt/llama-server".into()));

        dirs.run();
        assert_eq!(Registry::load(&dirs.config), registry);
    }

    #[test]
    fn never_overwrites_existing_new_dirs() {
        let dirs = Dirs::new("existing");
        dirs.write_old_data();
        fs::create_dir_all(&dirs.data).expect("create");
        let old_server = Dirs::server(&old_dir(&dirs.data));
        dirs.write_config(&dirs.config, &old_server);
        dirs.run();

        // The old dir still exists, so paths into it stay valid
        assert!(old_server.is_file());
        assert_eq!(fs::read_dir(&dirs.data).expect("read").count(), 0);
        let registry = Registry::load(&dirs.config);
        assert_eq!(registry.installed[0].server_path, old_server);
    }

    #[test]
    fn completes_an_interrupted_migration() {
        let dirs = Dirs::new("interrupted");
        dirs.write_old_data();
        let old_server = Dirs::server(&old_dir(&dirs.data));
        dirs.write_config(&dirs.config, &old_server);
        fs::rename(old_dir(&dirs.data), &dirs.data).expect("rename");
        dirs.run();

        let server = Dirs::server(&dirs.data);
        let registry = Registry::load(&dirs.config);
        assert_eq!(registry.installed[0].server_path, server);
        let settings = RuntimeSettings::load(&dirs.config);
        assert_eq!(settings.llama_server_path, Some(server));
    }

    #[test]
    fn does_nothing_on_a_fresh_install() {
        let dirs = Dirs::new("fresh");
        dirs.run();
        assert!(!dirs.data.exists());
        assert!(!dirs.config.exists());
    }
}
