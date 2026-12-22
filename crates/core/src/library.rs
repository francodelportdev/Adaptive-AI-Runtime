use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::ser::SerializeStruct;

use crate::model::{split_part, split_paths};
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
    #[error("{0} is loaded; stop it first")]
    Loaded(String),
    #[error("another process is managing models: {0}")]
    Locked(String),
    #[error("a benchmark or a download is using the models")]
    Busy,
    #[error("{0} was not downloaded by the app, so the app does not delete it")]
    NotDownloaded(String),
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),
}

impl Serialize for LibraryError {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let kind = match self {
            Self::NotFound(_) => "notFound",
            Self::NotGguf(_) => "notGguf",
            Self::Loaded(_) => "loaded",
            Self::Locked(_) => "locked",
            Self::Busy => "busy",
            Self::NotDownloaded(_) => "notDownloaded",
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
    // Set for models downloaded from Hugging Face
    pub origin: Option<Origin>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Origin {
    pub repo: String,
    pub revision: String,
    pub quant: String,
}

// What removing a model did
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemovedModel {
    // False for registered files, which are only forgotten
    pub file_deleted: bool,
    pub freed_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Downloaded {
    path: PathBuf,
    #[serde(flatten)]
    origin: Origin,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct External {
    id: String,
    path: PathBuf,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct RegistryFile {
    external: Vec<External>,
    downloaded: Vec<Downloaded>,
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
        let origin = |path: &Path| {
            registry
                .downloaded
                .iter()
                .find(|d| d.path == path)
                .map(|d| d.origin.clone())
        };
        let mut entries: Vec<ModelEntry> = library_files(&self.dir)
            .into_iter()
            .map(|path| {
                let id = unique_id(&base_id(&path), &taken);
                taken.insert(id.clone());
                let origin = origin(&path);
                ModelEntry {
                    origin,
                    ..entry(id, path, ModelSource::Library)
                }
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

    // Remembers where a downloaded model came from; the file is already in the models folder
    pub fn record_download(&self, path: &Path, origin: Origin) -> Result<ModelEntry, LibraryError> {
        let _writing = self
            .writing
            .lock()
            .map_err(|e| io::Error::other(e.to_string()))?;
        let mut registry = self.load();
        registry.downloaded.retain(|d| d.path != path);
        registry.downloaded.push(Downloaded {
            path: path.to_path_buf(),
            origin,
        });
        self.save(&registry)?;
        drop(_writing);
        self.list()
            .into_iter()
            .find(|e| e.path == path)
            .ok_or_else(|| LibraryError::NotFound(path.display().to_string()))
    }

    // Forgets a registered file without touching it, or deletes a model the app downloaded.
    // Files the user put in the models folder are neither, so they are left alone
    pub fn remove(&self, id: &str) -> Result<RemovedModel, LibraryError> {
        let _writing = self
            .writing
            .lock()
            .map_err(|e| io::Error::other(e.to_string()))?;
        let entry = self
            .find(id)
            .ok_or_else(|| LibraryError::NotFound(id.to_owned()))?;
        let mut registry = self.load();
        if entry.source == ModelSource::External {
            registry.external.retain(|e| e.id != id);
            self.save(&registry)?;
            return Ok(RemovedModel {
                file_deleted: false,
                freed_bytes: 0,
            });
        }
        if entry.origin.is_none() {
            return Err(LibraryError::NotDownloaded(id.to_owned()));
        }
        let freed_bytes = delete_files(&entry.path)?;
        registry.downloaded.retain(|d| d.path != entry.path);
        self.save(&registry)?;
        // The repo's folder, which stays when it holds anything else
        if let Some(folder) = entry.path.parent().filter(|p| *p != self.dir) {
            let _ = fs::remove_dir(folder);
        }
        Ok(RemovedModel {
            file_deleted: true,
            freed_bytes,
        })
    }
}

// Deletes every part of a model. The first one goes last, so a failure leaves it listed
fn delete_files(first: &Path) -> io::Result<u64> {
    let parts = split_paths(first).unwrap_or_else(|| vec![first.to_path_buf()]);
    let mut freed = 0;
    for part in parts.iter().rev() {
        let size = fs::metadata(part).map_or(0, |m| m.len());
        match fs::remove_file(part) {
            Ok(()) => freed += size,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    Ok(freed)
}

fn entry(id: String, path: PathBuf, source: ModelSource) -> ModelEntry {
    let metadata = fs::metadata(&path).ok();
    // A split model counts all of its parts
    let size_bytes = match split_paths(&path) {
        Some(parts) => parts
            .iter()
            .map(|p| fs::metadata(p).map(|m| m.len()).ok())
            .sum::<Option<u64>>(),
        None => metadata.as_ref().map(fs::Metadata::len),
    };
    ModelEntry {
        id,
        source,
        origin: None,
        size_bytes,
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

// The folder and its direct subfolders, where downloads go. Hidden folders hold unfinished
// downloads, later parts of a split model are part of its first one, and vision projectors
// are not models on their own. Sorted, so ids do not depend on directory order
fn library_files(dir: &Path) -> Vec<PathBuf> {
    let entries = |dir: &Path| -> Vec<PathBuf> {
        fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| !is_hidden(path))
            .collect()
    };
    let mut files: Vec<PathBuf> = Vec::new();
    for path in entries(dir) {
        if path.is_dir() {
            files.extend(entries(&path).into_iter().filter(|p| is_model_file(p)));
        } else if is_model_file(&path) {
            files.push(path);
        }
    }
    files.sort();
    files
}

fn is_hidden(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|name| name.to_string_lossy().starts_with('.'))
}

fn is_model_file(path: &Path) -> bool {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    path.is_file()
        && has_gguf_extension(path)
        && !name.contains("mmproj")
        && split_part(&name).is_none_or(|part| part.index == 1)
}

// "Qwen_Qwen3-4B-Instruct-2507-Q4_K_M.gguf" becomes "qwen_qwen3-4b-instruct-2507-q4_k_m"
pub fn base_id(path: &Path) -> String {
    let name = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let stem = match split_part(&name) {
        Some(part) => part.prefix,
        None => path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default(),
    }
    .to_lowercase();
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

        let removed = library.remove("tiny-2").expect("remove");
        assert!(!removed.file_deleted);
        assert_eq!(removed.freed_bytes, 0);
        assert!(elsewhere.join("tiny.gguf").exists());
        fs::remove_dir_all(data).expect("clean");
        fs::remove_dir_all(elsewhere).expect("clean");
    }

    #[test]
    fn lists_downloads_in_subfolders_once_per_model() {
        let data = temp_dir("downloads");
        let library = ModelLibrary::new(&data);
        let repo = library.dir().join("Qwen--Big-GGUF");
        fs::create_dir_all(&repo).expect("dir");
        fs::create_dir_all(library.dir().join(".partial/x")).expect("dir");
        fs::write(repo.join("Big-Q4_K_M-00001-of-00002.gguf"), b"ab").expect("write");
        fs::write(repo.join("Big-Q4_K_M-00002-of-00002.gguf"), b"cde").expect("write");
        fs::write(repo.join("mmproj-F16.gguf"), b"x").expect("write");
        fs::write(library.dir().join(".partial/x/a.gguf"), b"x").expect("write");

        let first = repo.join("Big-Q4_K_M-00001-of-00002.gguf");
        let origin = Origin {
            repo: "Qwen/Big-GGUF".into(),
            revision: "abc".into(),
            quant: "Q4_K_M".into(),
        };
        let entry = library
            .record_download(&first, origin.clone())
            .expect("record");
        assert_eq!(entry.id, "big-q4_k_m");
        assert_eq!(entry.size_bytes, Some(5));
        assert_eq!(entry.origin, Some(origin));
        assert_eq!(library.list().len(), 1);
        fs::remove_dir_all(data).expect("clean");
    }
    #[test]
    fn deletes_only_what_the_app_downloaded() {
        let data = temp_dir("delete");
        let library = ModelLibrary::new(&data);
        let repo = library.dir().join("Qwen--Big-GGUF");
        fs::create_dir_all(&repo).expect("dir");
        let parts = [1, 2].map(|i| repo.join(format!("Big-Q4_K_M-0000{i}-of-00002.gguf")));
        for part in &parts {
            fs::write(part, b"abc").expect("write");
        }
        fs::write(repo.join("Big-Q8_0.gguf"), b"copied by hand").expect("write");
        let origin = |quant: &str| Origin {
            repo: "Qwen/Big-GGUF".into(),
            revision: "abc".into(),
            quant: quant.into(),
        };
        library
            .record_download(&parts[0], origin("Q4_K_M"))
            .expect("record");

        assert!(matches!(
            library.remove("big-q8_0"),
            Err(LibraryError::NotDownloaded(_))
        ));
        assert!(matches!(
            library.remove("missing"),
            Err(LibraryError::NotFound(_))
        ));
        assert_eq!(
            library.remove("big-q4_k_m").expect("remove"),
            RemovedModel {
                file_deleted: true,
                freed_bytes: 6
            }
        );
        assert!(parts.iter().all(|part| !part.exists()));
        assert!(repo.join("Big-Q8_0.gguf").exists());
        assert!(library.load().downloaded.is_empty());

        // The last model of a repo takes its empty folder with it
        library
            .record_download(&repo.join("Big-Q8_0.gguf"), origin("Q8_0"))
            .expect("record");
        library.remove("big-q8_0").expect("remove");
        assert!(!repo.exists());
        assert!(library.dir().exists());
        fs::remove_dir_all(data).expect("clean");
    }
}
