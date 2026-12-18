//! Reading and writing files, and where they live.
//!     let text = files::read(files::asset_path("levels/1.txt"));
//!     files::write(files::save_path("notes.txt"), "hello");   // atomic: never a half-written file
//!
//!     files::watch(files::asset_path("shaders"));            // recursive, checked twice per second
//!     let reload = events::on(|e: &FileChanged| reload(&e.path));

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Sent (at the end of a frame) when a watched file is modified or created.
#[derive(Clone, Debug)]
pub struct FileChanged {
    pub path: PathBuf,
}

struct Watched {
    root: PathBuf,
    times: BTreeMap<PathBuf, SystemTime>,
}

struct State {
    source_dir: Option<PathBuf>,
    organization: String,
    application: String,
    save_folder: Option<PathBuf>,
    watches: Vec<Watched>,
    watch_clock: f64,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State {
        source_dir: None,
        organization: "BitMotor".into(),
        application: "Game".into(),
        save_folder: None,
        watches: Vec::new(),
        watch_clock: 0.0,
    });
}

/// Whole file, byte by byte (no newline conversion). None if it cannot be read (or is not UTF-8).
pub fn read(path: impl AsRef<Path>) -> Option<String> {
    std::fs::read_to_string(path).ok()
}

pub fn read_bytes(path: impl AsRef<Path>) -> Option<Vec<u8>> {
    std::fs::read(path).ok()
}

/// Writes the whole file, creating the folders it needs. Atomic: the data goes to a temporary file that
/// then replaces the old one, so a crash halfway keeps the previous version. false (and a log error) if
/// it fails.
pub fn write(path: impl AsRef<Path>, text: &str) -> bool {
    write_bytes(path, text.as_bytes())
}

pub fn write_bytes(path: impl AsRef<Path>, bytes: &[u8]) -> bool {
    let path = path.as_ref();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(".tmp");
    let temporary = PathBuf::from(temporary);
    if let Err(e) = std::fs::write(&temporary, bytes) {
        crate::error!("cannot write '{}': {e}", path.display());
        let _ = std::fs::remove_file(&temporary);
        return false;
    }
    if let Err(e) = std::fs::rename(&temporary, path) {
        crate::error!("cannot replace '{}': {e}", path.display());
        let _ = std::fs::remove_file(&temporary);
        return false;
    }
    true
}

pub fn exists(path: impl AsRef<Path>) -> bool {
    path.as_ref().exists()
}

fn executable_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_default())
}

/// A game resource. During development (a `source_dir` in the Config, which `bitmotor::source_dir!()`
/// fills in debug builds) it is looked for first in the game's source folder, so edits are seen without
/// building; otherwise next to the executable.
pub fn asset_path(relative: impl AsRef<Path>) -> PathBuf {
    let relative = relative.as_ref();
    let source = STATE.with(|s| s.borrow().source_dir.clone());
    if let Some(source) = source {
        let in_source = source.join(relative);
        if relative.as_os_str().is_empty() || in_source.exists() {
            return in_source;
        }
    }
    executable_dir().join(relative)
}

/// The player's writable folder for saves and settings (per user and per game, from the Config's
/// organization and title). The folder is created if needed.
pub fn save_path(relative: impl AsRef<Path>) -> PathBuf {
    let folder = STATE.with(|s| {
        let mut s = s.borrow_mut();
        if s.save_folder.is_none() {
            s.save_folder = Some(match dirs::data_dir() {
                Some(base) => base.join(&s.organization).join(&s.application),
                None => {
                    crate::error!("no save folder, using the executable's folder");
                    executable_dir().join("saves")
                }
            });
        }
        s.save_folder.clone().unwrap_or_default()
    });
    let _ = std::fs::create_dir_all(&folder);
    folder.join(relative)
}

/// Watches a file or a folder (recursively) and sends FileChanged when something changes.
pub fn watch(path: impl AsRef<Path>) {
    let path = path.as_ref().to_path_buf();
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        if !s.watches.iter().any(|w| w.root == path) {
            let times = scan(&path);
            s.watches.push(Watched { root: path, times });
        }
    });
}

pub fn unwatch(path: impl AsRef<Path>) {
    let path = path.as_ref();
    STATE.with(|s| s.borrow_mut().watches.retain(|w| w.root != path));
}

fn scan(root: &Path) -> BTreeMap<PathBuf, SystemTime> {
    let mut times = BTreeMap::new();
    if root.is_file() {
        if let Ok(time) = root.metadata().and_then(|m| m.modified()) {
            times.insert(root.to_path_buf(), time);
        }
        return times;
    }
    let mut stack = vec![root.to_path_buf()];
    while let Some(folder) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            match entry.file_type() {
                Ok(t) if t.is_dir() => stack.push(path),
                Ok(t) if t.is_file() => {
                    if let Ok(time) = entry.metadata().and_then(|m| m.modified()) {
                        times.insert(path, time);
                    }
                }
                _ => {}
            }
        }
    }
    times
}

/// Internal: setup and per-frame work for the game loop and tests.
pub mod detail {
    use super::*;

    pub fn set_source_dir(folder: Option<PathBuf>) {
        STATE.with(|s| s.borrow_mut().source_dir = folder);
    }
    pub fn set_identity(organization: &str, application: &str) {
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.organization = organization.to_string();
            s.application = application.to_string();
            s.save_folder = None;
        });
    }
    pub fn set_save_path(folder: PathBuf) {
        STATE.with(|s| s.borrow_mut().save_folder = Some(folder));
    }
    /// Checks the watched files twice per second (or now, with `force`).
    pub fn update_watches(dt: f64, force: bool) {
        let changed = STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.watch_clock += dt;
            if !force && s.watch_clock < 0.5 {
                return Vec::new();
            }
            s.watch_clock = 0.0;
            let mut changed = Vec::new();
            for watch in &mut s.watches {
                let now = scan(&watch.root);
                for (path, time) in &now {
                    if watch.times.get(path) != Some(time) {
                        changed.push(path.clone());
                    }
                }
                watch.times = now;
            }
            changed
        });
        for path in changed {
            crate::events::queue(FileChanged { path });
        }
    }
}
