use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use super::error::RuntimeError;

const LOCK_FILE: &str = "runtime.lock";

#[derive(Default)]
struct LockState {
    file: Option<File>,
    // Holders such as a local API server, which keep the lock while no model runs
    pins: usize,
}

// Makes sure only one process on the machine manages llama-server.
// The OS releases the lock if the process dies, so a stale file never blocks
pub struct ProcessLock {
    path: PathBuf,
    state: Mutex<LockState>,
}

impl ProcessLock {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            path: data_dir.join(LOCK_FILE),
            state: Mutex::default(),
        }
    }

    fn lock(&self) -> Result<MutexGuard<'_, LockState>, RuntimeError> {
        self.state
            .lock()
            .map_err(|e| RuntimeError::Settings(e.to_string()))
    }

    // Takes the lock unless this process already holds it
    pub fn ensure(&self) -> Result<(), RuntimeError> {
        let mut state = self.lock()?;
        if state.file.is_none() {
            state.file = Some(self.acquire()?);
        }
        Ok(())
    }

    pub fn pin(&self) -> Result<(), RuntimeError> {
        let mut state = self.lock()?;
        if state.file.is_none() {
            state.file = Some(self.acquire()?);
        }
        state.pins += 1;
        Ok(())
    }

    // `model_running` keeps the lock while this process still has llama-server
    pub fn unpin(&self, model_running: bool) {
        if let Ok(mut state) = self.state.lock() {
            state.pins = state.pins.saturating_sub(1);
            if state.pins == 0 && !model_running {
                state.file = None;
            }
        }
    }

    pub fn release_if_unpinned(&self) {
        if let Ok(mut state) = self.state.lock()
            && state.pins == 0
        {
            state.file = None;
        }
    }

    fn acquire(&self) -> Result<File, RuntimeError> {
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir)?;
        }
        let mut file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&self.path)?;
        match file.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => {
                let mut owner = String::new();
                // Windows locks are mandatory, so the owner may be unreadable there
                let _ = file.read_to_string(&mut owner);
                let owner = owner.trim();
                return Err(RuntimeError::Locked(if owner.is_empty() {
                    "unknown process".into()
                } else {
                    owner.into()
                }));
            }
            Err(TryLockError::Error(e)) => return Err(e.into()),
        }
        file.set_len(0)?;
        file.seek(SeekFrom::Start(0))?;
        write!(file, "{}", owner_description())?;
        file.flush()?;
        Ok(file)
    }
}

fn owner_description() -> String {
    let name = std::env::current_exe()
        .ok()
        .and_then(|path| path.file_stem().map(|s| s.to_string_lossy().into_owned()))
        .unwrap_or_else(|| "unknown".into());
    format!("{name}, pid {}", std::process::id())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_holder_at_a_time() {
        let dir = std::env::temp_dir().join(format!("lock-{}", std::process::id()));
        let first = ProcessLock::new(&dir);
        let second = ProcessLock::new(&dir);

        first.pin().expect("free lock");
        let error = second.ensure().expect_err("held elsewhere");
        assert!(
            matches!(&error, RuntimeError::Locked(owner) if owner.contains(&std::process::id().to_string()))
        );

        // Still held while this process runs a model
        first.unpin(true);
        assert!(second.ensure().is_err());
        first.release_if_unpinned();
        // A child forked by another test may hold a copy of the lock until its exec closes it
        let mut released = second.ensure();
        for _ in 0..50 {
            if released.is_ok() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
            released = second.ensure();
        }
        released.expect("released");
        assert!(first.pin().is_err());
        let _ = fs::remove_dir_all(dir);
    }
}
