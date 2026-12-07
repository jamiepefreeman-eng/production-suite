//! "Watch my Downloads folder for SongSelect files": when a SongSelect lyrics .txt (or a ChordPro chart with
//! a CCLI number) lands in the folder, read it and tell the main window (`song-file-found`), which files it
//! in the Library's Inbox and shows a toast. The app never logs into or reads the SongSelect website.
//!
//! Browsers write downloads in pieces (and often under a temporary name first), so a file is read only
//! once its size and modified time have stayed the same for `SETTLE`. Files already in the folder when
//! watching starts are left alone. Optionally the file is moved into an "Imported" sub-folder afterwards.

use crate::settings::Settings;
use crate::songs::{import_file, is_song_file, now_ms, ImportedFile};
use notify::{RecursiveMode, Watcher};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};
use tauri::{AppHandle, Emitter, Manager};

const SETTLE: Duration = Duration::from_millis(1500);

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct SongWatch {
    pub enabled: bool,
    /// Folder to watch; `None` = this computer's Downloads folder.
    pub folder: Option<PathBuf>,
    /// After importing, move the file into "<folder>/Imported".
    pub move_imported: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct SongWatchStatus {
    pub config: SongWatch,
    /// The folder actually watched (Downloads resolved).
    pub folder: String,
    pub active: bool,
    pub error: Option<String>,
}

/// Payload of the `song-file-found` event.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FoundSong {
    pub file: ImportedFile,
    /// Where the file was moved to ("Imported" sub-folder), if it was.
    pub moved_to: Option<String>,
}

struct Running {
    _watcher: notify::RecommendedWatcher,
}

static RUNNING: Mutex<Option<Running>> = Mutex::new(None);
static STATUS: Mutex<Option<SongWatchStatus>> = Mutex::new(None);

fn folder_for(app: &AppHandle, cfg: &SongWatch) -> Option<PathBuf> {
    cfg.folder.clone().filter(|f| !f.as_os_str().is_empty()).or_else(|| app.path().download_dir().ok())
}

/// (Re)start watching from the saved settings. Called at start-up and when the setting changes.
pub fn restart(app: &AppHandle) -> SongWatchStatus {
    let cfg = Settings::load(app).song_watch;
    // Dropping the old watcher ends its thread (its channel disconnects).
    *RUNNING.lock().unwrap() = None;
    let folder = folder_for(app, &cfg);
    let mut status = SongWatchStatus { config: cfg.clone(), folder: folder.as_ref().map(|f| f.display().to_string()).unwrap_or_default(), active: false, error: None };
    if cfg.enabled {
        match folder {
            None => status.error = Some("couldn't find the Downloads folder — choose a folder".into()),
            Some(f) if !f.is_dir() => status.error = Some(format!("folder not found: {}", f.display())),
            Some(f) => match start(app.clone(), f, cfg.move_imported) {
                Ok(r) => {
                    *RUNNING.lock().unwrap() = Some(r);
                    status.active = true;
                }
                Err(e) => status.error = Some(e),
            },
        }
    }
    *STATUS.lock().unwrap() = Some(status.clone());
    status
}

fn start(app: AppHandle, folder: PathBuf, move_imported: bool) -> Result<Running, String> {
    let (tx, rx) = channel::<PathBuf>();
    let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        if let Ok(ev) = res {
            for p in ev.paths {
                let _ = tx.send(p);
            }
        }
    })
    .map_err(|e| e.to_string())?;
    watcher.watch(&folder, RecursiveMode::NonRecursive).map_err(|e| e.to_string())?;
    let started = SystemTime::now() - Duration::from_secs(2);
    std::thread::Builder::new()
        .name("song-watch".into())
        .spawn(move || {
            let mut tracker = Tracker::new(started);
            loop {
                match rx.recv_timeout(Duration::from_millis(400)) {
                    Ok(p) => tracker.touched(p),
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => break,
                }
                for p in tracker.ready(Instant::now(), stat) {
                    handle(&app, &folder, &p, move_imported);
                }
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(Running { _watcher: watcher })
}

fn stat(p: &Path) -> Option<(u64, SystemTime)> {
    let m = std::fs::metadata(p).ok()?;
    m.is_file().then(|| (m.len(), m.modified().unwrap_or(SystemTime::UNIX_EPOCH)))
}

/// Decides when a touched file has finished downloading. Pure apart from the `stat` it is given (tested).
struct Tracker {
    started: SystemTime,
    pending: HashMap<PathBuf, (Option<(u64, SystemTime)>, Instant)>,
    done: HashSet<(PathBuf, u64, SystemTime)>,
}

impl Tracker {
    fn new(started: SystemTime) -> Self {
        Tracker { started, pending: HashMap::new(), done: HashSet::new() }
    }
    fn touched(&mut self, p: PathBuf) {
        if is_song_file(&p) && !p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with('.')) {
            self.pending.entry(p).or_insert((None, Instant::now()));
        }
    }
    /// Files whose size + modified time haven't changed for `SETTLE`, new since watching started, not seen before.
    fn ready(&mut self, now: Instant, stat: impl Fn(&Path) -> Option<(u64, SystemTime)>) -> Vec<PathBuf> {
        let mut out = vec![];
        self.pending.retain(|p, (last, since)| {
            let Some(cur) = stat(p) else { return false }; // deleted / renamed away
            if *last != Some(cur) {
                *last = Some(cur);
                *since = now;
                return true;
            }
            if now.duration_since(*since) < SETTLE || cur.0 == 0 {
                return true;
            }
            if cur.1 >= self.started && self.done.insert((p.clone(), cur.0, cur.1)) {
                out.push(p.clone());
            }
            false
        });
        out
    }
}

fn handle(app: &AppHandle, folder: &Path, p: &Path, move_imported: bool) {
    let Ok(bytes) = std::fs::read(p) else { return };
    let text = suite_core::lighting::patch_import::decode_text(&bytes);
    if !suite_core::presenter::song_import::is_songselect_download(&text) {
        return; // some other .txt
    }
    let file = import_file(p, 4, now_ms());
    if file.presentation.is_none() {
        return;
    }
    let mut moved_to = None;
    if move_imported {
        let dest_dir = folder.join("Imported");
        if std::fs::create_dir_all(&dest_dir).is_ok() {
            if let Some(name) = p.file_name() {
                let dest = dest_dir.join(name);
                if !dest.exists() && std::fs::rename(p, &dest).is_ok() {
                    moved_to = Some(dest.display().to_string());
                }
            }
        }
    }
    let _ = app.emit("song-file-found", FoundSong { file, moved_to });
}

#[tauri::command]
pub fn song_watch_status(app: AppHandle) -> SongWatchStatus {
    let cached = STATUS.lock().unwrap().clone();
    cached.unwrap_or_else(|| {
        let cfg = Settings::load(&app).song_watch;
        SongWatchStatus { folder: folder_for(&app, &cfg).map(|f| f.display().to_string()).unwrap_or_default(), config: cfg, active: false, error: None }
    })
}

#[tauri::command]
pub fn song_watch_set(app: AppHandle, config: SongWatch) -> Result<SongWatchStatus, String> {
    let mut s = Settings::load(&app);
    s.song_watch = config;
    s.save(&app)?;
    Ok(restart(&app))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[test]
    fn waits_for_the_download_to_settle() {
        let t0 = Instant::now();
        let start = SystemTime::UNIX_EPOCH + Duration::from_secs(1000);
        let new = start + Duration::from_secs(5);
        let mut tr = Tracker::new(start);
        let size = RefCell::new(10u64);
        let st = |_: &Path| Some((*size.borrow(), new));
        tr.touched(PathBuf::from("/dl/Song-lyrics.txt"));
        tr.touched(PathBuf::from("/dl/photo.jpg")); // not a song file
        tr.touched(PathBuf::from("/dl/.Song.txt.part"));
        assert!(tr.ready(t0, st).is_empty(), "first look only records the size");
        *size.borrow_mut() = 2000; // still downloading
        assert!(tr.ready(t0 + Duration::from_millis(1000), st).is_empty());
        assert!(tr.ready(t0 + Duration::from_millis(2000), st).is_empty(), "changed 1 s ago");
        assert_eq!(tr.ready(t0 + Duration::from_millis(2600), st), vec![PathBuf::from("/dl/Song-lyrics.txt")]);
        // A second event for the same finished file doesn't import it twice.
        tr.touched(PathBuf::from("/dl/Song-lyrics.txt"));
        assert!(tr.ready(t0 + Duration::from_millis(3000), st).is_empty());
        assert!(tr.ready(t0 + Duration::from_millis(5000), st).is_empty());
    }

    #[test]
    fn old_files_and_deleted_files_are_ignored() {
        let t0 = Instant::now();
        let start = SystemTime::UNIX_EPOCH + Duration::from_secs(1000);
        let mut tr = Tracker::new(start);
        tr.touched(PathBuf::from("/dl/old.txt"));
        let old = |_: &Path| Some((50, start - Duration::from_secs(60)));
        tr.ready(t0, old);
        assert!(tr.ready(t0 + Duration::from_secs(3), old).is_empty(), "was there before watching started");
        tr.touched(PathBuf::from("/dl/gone.txt"));
        assert!(tr.ready(t0, |_| None).is_empty());
        assert!(tr.pending.is_empty());
    }
}
