use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::ser::SerializeStruct;
use serde::{Deserialize, Serialize};

const MODELS_DIR: &str = "models";
const REGISTRY_FILE: &str = "models.json";
const GGUF_EXTENSION: &str = "gguf";

#[derive(Debug, thiserror::Error)]
pub enum LibraryError {
    #[error("{0} does not exist")]
    NotFound(String),
    #[error("{0} is not a .gguf file")]
    NotGguf(String),
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),
}

impl Serialize for LibraryError {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let kind = match self {
            Self::NotFound(_) => "notFound",
            Self::NotGguf(_) => "notGguf",
            Self::Io(_) => "io",
        };
        let mut state = serializer.serialize_struct("LibraryError", 2)?;
        state.serialize_field("kind", kind)?;
        state.serialize_field("message", &self.to_string())?;
        state.end()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ModelSource {
    // A file in the app's models folder
    Library,
    // A file elsewhere that the user registered
    External,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelEntry {
    pub id: String,
    pub path: PathBuf,
    pub source: ModelSource,
    // None when the file is missing, e.g. on an unplugged drive
    pub size_bytes: Option<u64>,
    pub modified_unix: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct External {
    id: String,
    path: PathBuf,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct RegistryFile {
    external: Vec<External>,
}

// Models the API can serve: the models folder plus registered paths.
// Ids of registered paths are stored, so they never change; folder ids follow the file names
pub struct ModelLibrary {
    dir: PathBuf,
    file: PathBuf,
    // Serializes read-modify-write of the registry file within this process
    writing: Mutex<()>,
}

impl ModelLibrary {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            dir: data_dir.join(MODELS_DIR),
            file: data_dir.join(REGISTRY_FILE),
            writing: Mutex::new(()),
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    // An unreadable registry is treated as empty, so the library still lists its folder
    fn load(&self) -> RegistryFile {
        fs::read_to_string(&self.file)
            .ok()
            .and_then(|content| serde_json::from_str(&content).ok())
            .unwrap_or_default()
    }

    fn save(&self, registry: &RegistryFile) -> io::Result<()> {
        if let Some(dir) = self.file.parent() {
            fs::create_dir_all(dir)?;
        }
        let temporary = self
            .file
            .with_extension(format!("{}.tmp", std::process::id()));
        fs::write(&temporary, serde_json::to_string_pretty(registry)?)?;
        fs::rename(temporary, &self.file)
    }

    pub fn list(&self) -> Vec<ModelEntry> {
        let registry = self.load();
        let mut taken: HashSet<String> = registry.external.iter().map(|e| e.id.clone()).collect();
        let mut entries: Vec<ModelEntry> = library_files(&self.dir)
            .into_iter()
            .map(|path| {
                let id = unique_id(&base_id(&path), &taken);
                taken.insert(id.clone());
                entry(id, path, ModelSource::Library)
            })
            .collect();
        entries.extend(
            registry
                .external
                .into_iter()
                .map(|e| entry(e.id, e.path, ModelSource::External)),
        );
        entries
    }

    pub fn find(&self, id: &str) -> Option<ModelEntry> {
        self.list().into_iter().find(|entry| entry.id == id)
    }

    pub fn find_by_path(&self, path: &Path) -> Option<ModelEntry> {
        let path = path.canonicalize().ok()?;
        self.list()
            .into_iter()
            .find(|entry| entry.path.canonicalize().is_ok_and(|p| p == path))
    }

    // Registering a file twice returns the existing entry
    pub fn add(&self, path: &Path) -> Result<ModelEntry, LibraryError> {
        let display = path.display().to_string();
        let path = path.canonicalize().map_err(|e| match e.kind() {
            io::ErrorKind::NotFound => LibraryError::NotFound(display.clone()),
            _ => LibraryError::Io(e),
        })?;
        if !path.is_file() {
            return Err(LibraryError::NotFound(display));
        }
        if !has_gguf_extension(&path) {
            return Err(LibraryError::NotGguf(display));
        }
        if let Some(existing) = self.find_by_path(&path) {
            return Ok(existing);
        }

        let _writing = self
            .writing
            .lock()
            .map_err(|e| io::Error::other(e.to_string()))?;
        let mut registry = self.load();
        let taken: HashSet<String> = self.list().into_iter().map(|e| e.id).collect();
        let id = unique_id(&base_id(&path), &taken);
        registry.external.push(External {
            id: id.clone(),
            path: path.clone(),
        });
        self.save(&registry)?;
        Ok(entry(id, path, ModelSource::External))
    }

    // Only forgets registered paths; files are never deleted. Returns whether one was removed
    pub fn remove(&self, id: &str) -> Result<bool, LibraryError> {
        let _writing = self
            .writing
            .lock()
            .map_err(|e| io::Error::other(e.to_string()))?;
        let mut registry = self.load();
        let before = registry.external.len();
        registry.external.retain(|e| e.id != id);
        let removed = registry.external.len() != before;
        if removed {
            self.save(&registry)?;
        }
        Ok(removed)
    }
}

fn entry(id: String, path: PathBuf, source: ModelSource) -> ModelEntry {
    let metadata = fs::metadata(&path).ok();
    ModelEntry {
        id,
        source,
        size_bytes: metadata.as_ref().map(fs::Metadata::len),
        modified_unix: metadata
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs()),
        path,
    }
}

fn has_gguf_extension(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case(GGUF_EXTENSION))
}

// Sorted, so ids given to duplicate names do not depend on directory order
fn library_files(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_file() && has_gguf_extension(path))
        .collect();
    files.sort();
    files
}

// "Qwen_Qwen3-4B-Instruct-2507-Q4_K_M.gguf" becomes "qwen_qwen3-4b-instruct-2507-q4_k_m"
pub fn base_id(path: &Path) -> String {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let mut id = String::with_capacity(stem.len());
    for c in stem.chars() {
        let c = if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
            c
        } else {
            '-'
        };
        if !(c == '-' && id.ends_with('-')) {
            id.push(c);
        }
    }
    let id = id.trim_matches('-');
    if id.is_empty() {
        "model".into()
    } else {
        id.into()
    }
}

fn unique_id(base: &str, taken: &HashSet<String>) -> String {
    if !taken.contains(base) {
        return base.into();
    }
    (2..)
        .map(|n| format!("{base}-{n}"))
        .find(|id| !taken.contains(id))
        .unwrap_or_else(|| base.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("library-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create");
        dir
    }

    #[test]
    fn derives_ids_from_file_names() {
        assert_eq!(
            base_id(Path::new("/m/Qwen_Qwen3-4B-Instruct-2507-Q4_K_M.gguf")),
            "qwen_qwen3-4b-instruct-2507-q4_k_m"
        );
        assert_eq!(base_id(Path::new("/m/My Model (v2).gguf")), "my-model-v2");
        assert_eq!(base_id(Path::new("/m/ñ.gguf")), "model");
    }

    #[test]
    fn lists_folder_and_registered_models_with_stable_ids() {
        let data = temp_dir("list");
        let elsewhere = temp_dir("elsewhere");
        let library = ModelLibrary::new(&data);
        fs::create_dir_all(library.dir()).expect("dir");
        fs::write(library.dir().join("Tiny.gguf"), b"x").expect("write");
        fs::write(library.dir().join("notes.txt"), b"x").expect("write");
        fs::write(elsewhere.join("tiny.gguf"), b"xy").expect("write");
        fs::write(elsewhere.join("tiny.bin"), b"x").expect("write");

        let added = library.add(&elsewhere.join("tiny.gguf")).expect("add");
        assert_eq!(added.id, "tiny-2");
        assert_eq!(added.size_bytes, Some(2));
        assert_eq!(
            library.add(&elsewhere.join("tiny.gguf")).expect("again"),
            added
        );
        assert!(matches!(
            library.add(&elsewhere.join("tiny.bin")),
            Err(LibraryError::NotGguf(_))
        ));
        assert!(matches!(
            library.add(&elsewhere.join("missing.gguf")),
            Err(LibraryError::NotFound(_))
        ));

        let ids: Vec<String> = library.list().into_iter().map(|e| e.id).collect();
        assert_eq!(ids, ["tiny", "tiny-2"]);
        assert_eq!(
            library.find("tiny").map(|e| e.source),
            Some(ModelSource::Library)
        );

        // A registered id survives a new folder file with the same name
        fs::write(library.dir().join("tiny-2.gguf"), b"x").expect("write");
        assert_eq!(
            library.find("tiny-2").map(|e| e.path),
            Some(added.path.clone())
        );
        assert!(library.find("tiny-2-2").is_some());

        assert!(library.remove("tiny-2").expect("remove"));
        assert!(!library.remove("tiny-2").expect("remove again"));
        assert!(elsewhere.join("tiny.gguf").exists());
        fs::remove_dir_all(data).expect("clean");
        fs::remove_dir_all(elsewhere).expect("clean");
    }
}
