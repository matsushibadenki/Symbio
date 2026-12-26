//! Recovery journals are separate from project files and owned by one live process.
use super::{FileOperation, Freeze, no_drafts, prepare, publish_switch};
use crate::{Shared, UiError, authorize, error};
use serde::{Deserialize, Serialize};
use std::{
    cmp::Reverse,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    time::SystemTime,
};
use symbio_core::Project;
use tauri::Manager;

const VERSION: u32 = 1;
const MAX_BYTES: u64 = 9 * 1024 * 1024;
const OWNER: &str = "owner.lock";

#[derive(Serialize, Deserialize)]
pub(super) struct Record {
    version: u32,
    original: Option<String>,
    pub project: Project,
}

#[derive(Serialize)]
pub struct Entry {
    pub(super) journal: String,
    pub(super) document: u64,
    name: String,
    original: Option<String>,
    revision: u64,
    updated: Option<u64>,
}

pub(super) struct Journal {
    dir: PathBuf,
    _owner: File,
}

pub(super) struct Claim {
    path: PathBuf,
    _owner: File,
}

impl Journal {
    pub fn create(root: &Path) -> io::Result<Self> {
        fs::create_dir_all(root)?;
        let dir = tempfile::Builder::new()
            .prefix("session-")
            .tempdir_in(root)?;
        let owner = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(dir.path().join(OWNER))?;
        lock(&owner)?;
        sync_dir(root)?;
        Ok(Self {
            dir: dir.keep(),
            _owner: owner,
        })
    }

    pub fn write(
        &self,
        document: u64,
        original: Option<&Path>,
        project: &Project,
    ) -> io::Result<()> {
        #[derive(Serialize)]
        struct Snapshot<'a> {
            version: u32,
            original: Option<std::borrow::Cow<'a, str>>,
            project: &'a Project,
        }
        let bytes = serde_json::to_vec(&Snapshot {
            version: VERSION,
            original: original.map(Path::to_string_lossy),
            project,
        })?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "recovery snapshot size",
            ));
        }
        let mut temp = tempfile::NamedTempFile::new_in(&self.dir)?;
        temp.write_all(&bytes)?;
        temp.as_file().sync_all()?;
        temp.persist(self.dir.join(format!("{document}.json")))?;
        sync_dir(&self.dir)
    }

    pub fn clear(&self, document: u64) -> io::Result<()> {
        remove(&self.dir.join(format!("{document}.json")))
    }
}

// Retire a session directory if all its documents were saved. The lock stays
// held until after this function returns.
impl Drop for Journal {
    fn drop(&mut self) {
        retire_empty(&self.dir);
    }
}

impl Claim {
    pub fn open(root: &Path, journal: &str, document: u64) -> io::Result<(Self, Record)> {
        let dir = journal_path(root, journal)?;
        let owner = offline(&dir)?;
        let path = dir.join(format!("{document}.json"));
        let record = read(&path)?;
        Ok((
            Self {
                path,
                _owner: owner,
            },
            record,
        ))
    }

    pub fn clear(self) -> io::Result<()> {
        remove(&self.path)?;
        if let Some(dir) = self.path.parent() {
            retire_empty(dir);
        }
        Ok(())
    }
}

pub(super) fn entries(root: &Path) -> io::Result<Vec<Entry>> {
    let dirs = match fs::read_dir(root) {
        Ok(dirs) => dirs,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(e),
    };
    let mut entries = Vec::new();
    for dir in dirs {
        let dir = dir?;
        let journal = dir.file_name();
        let Some(journal) = journal.to_str().filter(|name| valid_journal(name)) else {
            continue;
        };
        let path = dir.path();
        let Ok(_owner) = offline(&path) else { continue };
        for file in fs::read_dir(&path)? {
            let file = file?;
            let path = file.path();
            let Some(document) = path
                .file_stem()
                .and_then(|name| name.to_str())
                .and_then(|name| name.parse().ok())
                .filter(|id: &u64| file.file_name() == std::ffi::OsStr::new(&format!("{id}.json")))
            else {
                continue;
            };
            let Ok(record) = read(&path) else { continue };
            let updated = file.metadata()?.modified().ok().and_then(|time| {
                time.duration_since(SystemTime::UNIX_EPOCH)
                    .ok()
                    .map(|age| age.as_secs())
            });
            entries.push(Entry {
                journal: journal.into(),
                document,
                name: record.project.name,
                original: record.original,
                revision: record.project.revision,
                updated,
            });
        }
    }
    entries.sort_by_key(|entry| Reverse(entry.updated));
    Ok(entries)
}

fn valid_journal(name: &str) -> bool {
    name.strip_prefix("session-").is_some_and(|suffix| {
        !suffix.is_empty() && suffix.bytes().all(|byte| byte.is_ascii_alphanumeric())
    })
}

fn journal_path(root: &Path, journal: &str) -> io::Result<PathBuf> {
    if !valid_journal(journal) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid journal ID",
        ));
    }
    Ok(root.join(journal))
}

fn offline(dir: &Path) -> io::Result<File> {
    if !dir.symlink_metadata()?.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid journal directory",
        ));
    }
    let path = dir.join(OWNER);
    if !path.symlink_metadata()?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid journal lock",
        ));
    }
    let file = OpenOptions::new().read(true).write(true).open(path)?;
    lock(&file)?;
    Ok(file)
}

fn lock(file: &File) -> io::Result<()> {
    file.try_lock().map_err(io::Error::from)
}

fn read(path: &Path) -> io::Result<Record> {
    if !path.symlink_metadata()?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid journal file",
        ));
    }
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "recovery snapshot size",
        ));
    }
    let record: Record = serde_json::from_slice(&bytes)?;
    if record.version != VERSION {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "unsupported recovery version",
        ));
    }
    Ok(record)
}

fn remove(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Ok(()) => path.parent().map_or(Ok(()), sync_dir),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

fn retire_empty(dir: &Path) {
    if fs::read_dir(dir).is_ok_and(|mut entries| {
        entries.all(|entry| entry.is_ok_and(|entry| entry.file_name() == OWNER))
    }) {
        let _ = fs::remove_file(dir.join(OWNER));
        let _ = fs::remove_dir(dir);
    }
}

fn sync_dir(dir: &Path) -> io::Result<()> {
    #[cfg(unix)]
    File::open(dir)?.sync_all()?;
    #[cfg(not(unix))]
    let _ = dir;
    Ok(())
}

pub fn root(app: &tauri::AppHandle) -> tauri::Result<PathBuf> {
    if let Some(path) = std::env::var_os("SYMBIO_RECOVERY_PATH") {
        return Ok(path.into());
    }
    Ok(app.path().app_local_data_dir()?.join("recovery"))
}
pub(super) fn ui_error(code: &str, failure: std::io::Error) -> UiError {
    UiError {
        code: code.into(),
        detail: failure.to_string(),
    }
}
#[tauri::command]
pub async fn show_recovery(
    webview: tauri::Webview,
    only_if_available: bool,
) -> Result<(), UiError> {
    authorize(&webview)?;
    let app = webview.app_handle().clone();
    if only_if_available {
        let root = root(&app).map_err(|_| error("io_error"))?;
        let entries = tauri::async_runtime::spawn_blocking(move || entries(&root))
            .await
            .map_err(|_| error("internal_error"))?
            .map_err(|e| ui_error("recovery_unavailable", e))?;
        if entries.is_empty() {
            return Ok(());
        }
    }
    if let Some(window) = app.get_webview_window("recovery") {
        window.show().map_err(|_| error("panel_error"))?;
        window.set_focus().map_err(|_| error("panel_error"))?;
    } else {
        let locale = app.state::<crate::workspace::Workspace>().snapshot().locale;
        let title = match locale.as_str() {
            "ja" => "Symbio · 文書の復旧",
            "zh-CN" => "Symbio · 文档恢复",
            _ => "Symbio · Document Recovery",
        };
        tauri::WebviewWindowBuilder::new(
            &app,
            "recovery",
            tauri::WebviewUrl::App("recovery.html".into()),
        )
        .title(title)
        .inner_size(620., 380.)
        .min_inner_size(360., 240.)
        .center()
        .build()
        .map_err(|_| error("panel_error"))?;
    }
    Ok(())
}
#[derive(Serialize)]
pub struct RecoveryCatalog {
    entries: Vec<Entry>,
    generation: u64,
    locale: String,
}
#[tauri::command]
pub async fn recovery_documents(webview: tauri::Webview) -> Result<RecoveryCatalog, UiError> {
    if webview.label() != "recovery" {
        return Err(error("forbidden"));
    }
    let app = webview.app_handle().clone();
    let root = root(&app).map_err(|_| error("io_error"))?;
    tauri::async_runtime::spawn_blocking(move || {
        let entries = entries(&root).map_err(|e| ui_error("recovery_unavailable", e))?;
        let generation = app
            .state::<Shared>()
            .0
            .lock()
            .map_err(|_| error("internal_error"))?
            .generation();
        let locale = app.state::<crate::workspace::Workspace>().snapshot().locale;
        Ok(RecoveryCatalog {
            entries,
            generation,
            locale,
        })
    })
    .await
    .map_err(|_| error("internal_error"))?
}
#[tauri::command]
pub async fn restore_document(
    webview: tauri::Webview,
    generation: u64,
    journal: String,
    document: u64,
) -> Result<super::DocumentSnapshot, UiError> {
    if webview.label() != "recovery" {
        return Err(error("forbidden"));
    }
    let app = webview.app_handle().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let op = app.state::<FileOperation>();
        let _guard = op.acquire()?;
        prepare(&app)?;
        let _freeze = Freeze::new(&app);
        let out = {
            let state = app.state::<Shared>();
            let mut session = state.0.lock().map_err(|_| error("internal_error"))?;
            session.check_generation(generation)?;
            no_drafts(&app)?;
            session.restore(&journal, document)?;
            session.snapshot()
        };
        publish_switch(&app, &out);
        Ok(out)
    })
    .await
    .map_err(|_| error("internal_error"))?
}
