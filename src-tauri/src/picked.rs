use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::Serialize;

// What a picked file may be used for: a model file is never accepted as the server to run
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    Model,
    Backend,
}

// A file the user chose in a native dialog; the webview refers to it only by `id`
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PickedFile {
    pub id: String,
    pub name: String,
    pub path: PathBuf,
}

// Files picked in native dialogs during this session. Commands accept only these, or models
// already in the library, so a compromised webview cannot name any other path
#[derive(Debug, Default)]
pub struct PickedFiles {
    files: Mutex<HashMap<String, (FileKind, PathBuf)>>,
}

pub fn not_picked() -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        "the file was not chosen in this session; choose it again",
    )
}

impl PickedFiles {
    pub fn remember(&self, kind: FileKind, path: PathBuf) -> io::Result<PickedFile> {
        let mut files = self
            .files
            .lock()
            .map_err(|e| io::Error::other(e.to_string()))?;
        let id = format!("{}-{}", files.len() + 1, random_suffix()?);
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        files.insert(id.clone(), (kind, path.clone()));
        Ok(PickedFile { id, name, path })
    }

    pub fn resolve(&self, kind: FileKind, id: &str) -> io::Result<PathBuf> {
        let files = self
            .files
            .lock()
            .map_err(|e| io::Error::other(e.to_string()))?;
        match files.get(id) {
            Some((picked, path)) if *picked == kind => Ok(path.clone()),
            _ => Err(not_picked()),
        }
    }

    // A model path given by the webview: one the user picked, or one of `library`
    pub fn check_model<'a>(
        &self,
        path: &Path,
        library: impl IntoIterator<Item = &'a Path>,
    ) -> io::Result<PathBuf> {
        let wanted = canonical(path)?;
        let picked: Vec<PathBuf> = {
            let files = self
                .files
                .lock()
                .map_err(|e| io::Error::other(e.to_string()))?;
            files
                .values()
                .filter(|(kind, _)| *kind == FileKind::Model)
                .map(|(_, p)| p.clone())
                .collect()
        };
        let same = |p: &Path| canonical(p).is_ok_and(|p| p == wanted);
        let known = picked.iter().any(|p| same(p)) || library.into_iter().any(same);
        if known { Ok(wanted) } else { Err(not_picked()) }
    }
}

fn canonical(path: &Path) -> io::Result<PathBuf> {
    path.canonicalize().map_err(|_| not_picked())
}

// Ids are not secrets, but unguessable ones keep a stale id from naming a later pick
fn random_suffix() -> io::Result<String> {
    let mut bytes = [0u8; 8];
    getrandom::fill(&mut bytes).map_err(|e| io::Error::other(e.to_string()))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn accepts_only_picked_files_of_the_right_kind() {
        let dir = std::env::temp_dir().join(format!("picked-{}", std::process::id()));
        fs::create_dir_all(&dir).expect("dir");
        let model = dir.join("m.gguf");
        let library_model = dir.join("lib.gguf");
        let other = dir.join("other.gguf");
        for file in [&model, &library_model, &other] {
            fs::write(file, b"GGUF").expect("write");
        }

        let picked = PickedFiles::default();
        let file = picked
            .remember(FileKind::Model, model.clone())
            .expect("remember");
        assert_eq!(file.name, "m.gguf");
        assert_eq!(
            picked.resolve(FileKind::Model, &file.id).expect("resolve"),
            model
        );
        assert!(picked.resolve(FileKind::Backend, &file.id).is_err());
        assert!(picked.resolve(FileKind::Model, "1-unknown").is_err());

        let library = [library_model.as_path()];
        assert!(picked.check_model(&model, library).is_ok());
        assert!(picked.check_model(&library_model, library).is_ok());
        // Another spelling of a picked file is the same file
        assert!(
            picked
                .check_model(&dir.join(".").join("m.gguf"), library)
                .is_ok()
        );
        for path in [
            other.as_path(),
            Path::new("/etc/passwd"),
            Path::new("missing.gguf"),
        ] {
            let error = picked.check_model(path, library).expect_err("refused");
            assert_eq!(error.kind(), io::ErrorKind::PermissionDenied, "{path:?}");
        }
        let _ = fs::remove_dir_all(&dir);
    }
}
