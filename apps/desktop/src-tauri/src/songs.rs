//! Song import (SongSelect / ChordPro / OpenLyrics / ProPresenter 6 files, whole folders) and the CCLI usage log.
//!
//! Usage log: every time a song's slide goes live the song is noted once per service (a new entry only if
//! the same song wasn't logged in the last 6 hours), once for the room and — when a Stream output window is
//! open — once more for streaming. Kept per computer in the app data folder (`ccli-usage.json`), so it covers
//! every show file. The Presenter's CCLI report reads it.

use crate::state::AppState;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use suite_core::presenter::song_import::{parse_song, to_presentation};
use suite_core::presenter::{ImportedSong, Presentation, PresentationKind, SongSource};
use suite_core::show::ScreenKind;
use tauri::{AppHandle, Manager, State};

type S<'a> = State<'a, Arc<AppState>>;

/// File types the importer reads (`.pro` only when it is ChordPro text; ProPresenter 7 `.pro` is binary).
pub const SONG_EXTENSIONS: &[&str] = &["txt", "cho", "chordpro", "chopro", "crd", "pro", "xml", "pro6"];

/// One file read by the importer.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct ImportedFile {
    pub path: String,
    /// What was read (for the review screen: sections, key, BPM, licence #…).
    pub song: Option<ImportedSong>,
    /// Slides built from it with the chosen lines per slide (id is a placeholder; the UI gives a real one).
    pub presentation: Option<Presentation>,
    pub error: Option<String>,
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn file_title(path: &Path) -> String {
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("Song").replace('_', " ");
    // SongSelect names downloads "Song_Title-lyrics.txt" / "…-chordpro.cho".
    let stem = ["-lyrics", "-chordpro", "-chords", "-lead-sheet"].iter().fold(stem, |s, suffix| s.strip_suffix(suffix).map(str::to_string).unwrap_or(s));
    stem.trim().to_string()
}

pub fn is_song_file(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| SONG_EXTENSIONS.contains(&e.to_lowercase().as_str()))
}

/// Files and folders → song files (folders searched up to 3 levels deep, hidden files skipped, sorted).
pub fn expand_paths(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    fn walk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        let mut entries: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).collect();
        entries.sort();
        for p in entries {
            if p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with('.')) {
                continue;
            }
            if p.is_dir() {
                if depth < 3 {
                    walk(&p, depth + 1, out);
                }
            } else if is_song_file(&p) {
                out.push(p);
            }
        }
    }
    let mut out = vec![];
    for p in paths {
        if p.is_dir() {
            walk(&p, 1, &mut out);
        } else {
            out.push(p);
        }
    }
    out
}

/// Read and parse one file.
pub fn import_file(p: &Path, max_lines: usize, at: u64) -> ImportedFile {
    let path = p.display().to_string();
    let fail = |e: String| ImportedFile { path: path.clone(), song: None, presentation: None, error: Some(e) };
    let bytes = match std::fs::read(p) {
        Ok(b) => b,
        Err(e) => return fail(e.to_string()),
    };
    let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    // UTF-8 (± BOM), UTF-16 with BOM, else Windows-1252 — older SongSelect files can be 1252.
    let text = suite_core::lighting::patch_import::decode_text(&bytes);
    if text.contains('\0') || (ext == "pro" && text.chars().take(200).filter(|c| c.is_control() && !c.is_whitespace()).count() > 3) {
        return fail(if ext == "pro" {
            "ProPresenter 7 song files are a binary format this app can't read — in ProPresenter use File › Export › ProPresenter 6 or Text".into()
        } else {
            "not a text file".into()
        });
    }
    let song = parse_song(&text, &file_title(p));
    if song.sections.is_empty() {
        return fail("no lyrics found in this file".into());
    }
    let mut pres = to_presentation(&song, 0, max_lines);
    pres.source = Some(SongSource { format: song.format, file: p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string(), imported_at: at });
    ImportedFile { path, song: Some(song), presentation: Some(pres), error: None }
}

/// Read song files and folders. The UI reviews them and files them into the Library.
#[tauri::command]
pub async fn import_song_files(paths: Vec<PathBuf>, max_lines: Option<usize>) -> Vec<ImportedFile> {
    tauri::async_runtime::spawn_blocking(move || {
        let at = now_ms();
        expand_paths(paths).iter().map(|p| import_file(p, max_lines.unwrap_or(4), at)).collect()
    })
    .await
    .unwrap_or_default()
}

/// Pasted text from SongSelect ("Copy lyrics"), a ChordPro chart or plain lyrics, read like a file.
#[tauri::command]
pub fn parse_song_text(text: String, title: String) -> ImportedSong {
    parse_song(&text, if title.trim().is_empty() { "Untitled" } else { &title })
}

/// Slides for a (reviewed) song with `max_lines` per slide — the review screen's live preview.
#[tauri::command]
pub fn build_song(state: S<'_>, song: ImportedSong, max_lines: Option<usize>, file: Option<String>) -> Presentation {
    let id = state.engine.lock().unwrap().show.next_presentation_id();
    let mut p = to_presentation(&song, id, max_lines.unwrap_or(4));
    p.source = Some(SongSource { format: song.format, file: file.unwrap_or_default(), imported_at: now_ms() });
    p
}

/// Pasted text straight to slides (kept for older callers).
#[tauri::command]
pub fn import_song_text(state: S<'_>, text: String, title: String, max_lines: Option<usize>) -> Presentation {
    let id = state.engine.lock().unwrap().show.next_presentation_id();
    suite_core::presenter::songselect::import_song(id, &text, if title.trim().is_empty() { "Untitled" } else { &title }, max_lines.unwrap_or(4))
}

/// Write a text file the user picked in a Save dialog (CCLI report CSV).
#[tauri::command]
pub fn write_text_file(path: PathBuf, text: String) -> Result<(), String> {
    std::fs::write(path, text).map_err(|e| e.to_string())
}

/// Sites the app may open in the system browser.
pub(crate) const OPEN_ALLOWED: &[&str] = &["https://songselect.ccli.com", "https://reporting.ccli.com", "https://ccli.com", "https://uk.ccli.com", "https://www.ccli.com"];

pub(crate) fn open_with_system(target: &str) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    let r = std::process::Command::new("open").arg(target).spawn();
    #[cfg(target_os = "windows")]
    let r = std::process::Command::new("explorer").arg(target).spawn();
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let r = std::process::Command::new("xdg-open").arg(target).spawn();
    r.map(|_| ()).map_err(|e| e.to_string())
}

pub(crate) fn ccli_url_allowed(url: &str) -> bool {
    OPEN_ALLOWED.iter().any(|a| url == *a || url.starts_with(&format!("{a}/")))
}

/// Open SongSelect / CCLI in the system browser (the in-app window is `ccli_window::open_ccli_window`).
#[tauri::command]
pub fn open_ccli_site(url: String) -> Result<(), String> {
    if !ccli_url_allowed(&url) {
        return Err("only SongSelect / CCLI pages can be opened".into());
    }
    open_with_system(&url)
}

/// Save the printable CCLI report (HTML) in the app's data folder and open it in the browser to print.
#[tauri::command]
pub fn open_ccli_report(app: AppHandle, html: String) -> Result<String, String> {
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join("ccli-report.html");
    std::fs::write(&path, html).map_err(|e| e.to_string())?;
    open_with_system(&path.display().to_string())?;
    Ok(path.display().to_string())
}

// ───────────────────────────────────────────── CCLI usage log

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct UsageEntry {
    /// Unix ms when it was first shown.
    pub at: u64,
    pub title: String,
    pub ccli: Option<String>,
    pub authors: String,
    pub copyright: String,
    /// The show (service) it was in.
    pub show: String,
    /// Shown on the stream output (counted under the Streaming licence) rather than in the room.
    #[serde(default)]
    pub stream: bool,
}

static LOCK: Mutex<()> = Mutex::new(());
const SAME_SERVICE_MS: u64 = 6 * 3600 * 1000;
const MAX_ENTRIES: usize = 20_000;

fn usage_path(app: &AppHandle) -> Option<PathBuf> {
    app.path().app_data_dir().ok().map(|d| d.join("ccli-usage.json"))
}

fn read(path: &Path) -> Vec<UsageEntry> {
    std::fs::read_to_string(path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

/// Add `song` to `log` unless it was already logged for this service (room and stream counted apart).
/// Returns true if added.
pub fn log_use(log: &mut Vec<UsageEntry>, song: &Presentation, show: &str, at: u64, stream: bool) -> bool {
    let key = |e: &UsageEntry| (e.ccli.clone().filter(|c| !c.is_empty()).unwrap_or_else(|| e.title.to_lowercase()), e.stream);
    let entry = UsageEntry { at, title: song.title.clone(), ccli: song.ccli.clone(), authors: song.authors.clone(), copyright: song.copyright.clone(), show: show.to_string(), stream };
    let k = key(&entry);
    if log.iter().rev().take_while(|e| at.saturating_sub(e.at) < SAME_SERVICE_MS).any(|e| key(e) == k) {
        return false;
    }
    log.push(entry);
    if log.len() > MAX_ENTRIES {
        let extra = log.len() - MAX_ENTRIES;
        log.drain(..extra);
    }
    true
}

/// Is a Stream output window open? (`output-stream`, or `output-<id>` of a screen whose kind is Stream.)
fn stream_open(app: &AppHandle, screens: &[suite_core::show::ScreenOutput]) -> bool {
    app.webview_windows().keys().any(|l| {
        let Some(rest) = l.strip_prefix("output-") else { return false };
        rest == "stream" || rest.parse::<u32>().ok().and_then(|id| screens.iter().find(|s| s.id == id)).is_some_and(|s| s.kind == ScreenKind::Stream)
    })
}

/// Events thread: a slide went live.
pub fn on_slide_live(state: &AppState, app: &AppHandle, presentation: u32) {
    let (song, show_name, screens) = {
        let e = state.engine.lock().unwrap();
        (e.show.presentation(presentation).cloned(), e.show.name.clone(), e.show.screens.clone())
    };
    let Some(song) = song.filter(|p| p.kind == PresentationKind::Song) else { return };
    let Some(path) = usage_path(app) else { return };
    let streaming = stream_open(app, &screens);
    let _g = LOCK.lock().unwrap();
    let mut log = read(&path);
    let now = now_ms();
    let mut changed = log_use(&mut log, &song, &show_name, now, false);
    if streaming {
        changed |= log_use(&mut log, &song, &show_name, now, true);
    }
    if changed {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(&path, serde_json::to_string(&log).unwrap_or_default());
    }
}

/// Every logged song use (oldest first). The UI filters by date and groups for the report.
#[tauri::command]
pub fn ccli_usage(app: AppHandle) -> Vec<UsageEntry> {
    let _g = LOCK.lock().unwrap();
    usage_path(&app).map(|p| read(&p)).unwrap_or_default()
}

/// Forget uses before `before_ms` (after they've been reported).
#[tauri::command]
pub fn ccli_usage_clear(app: AppHandle, before_ms: u64) -> Result<usize, String> {
    let _g = LOCK.lock().unwrap();
    let path = usage_path(&app).ok_or("no data folder")?;
    let mut log = read(&path);
    let n = log.len();
    log.retain(|e| e.at >= before_ms);
    std::fs::write(&path, serde_json::to_string(&log).unwrap_or_default()).map_err(|e| e.to_string())?;
    Ok(n - log.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_entry_per_song_per_service() {
        let mut song = suite_core::presenter::parse_lyrics(1, "Way Maker", "a", 2);
        song.ccli = Some("7115744".into());
        let mut log = vec![];
        let t = 1_800_000_000_000;
        assert!(log_use(&mut log, &song, "Sunday", t, false));
        assert!(!log_use(&mut log, &song, "Sunday", t + 60_000, false), "same service");
        assert!(log_use(&mut log, &song, "Sunday", t + 60_000, true), "streaming is counted on its own");
        assert!(!log_use(&mut log, &song, "Sunday", t + 90_000, true));
        let other = suite_core::presenter::parse_lyrics(2, "Goodness of God", "a", 2);
        assert!(log_use(&mut log, &other, "Sunday", t + 120_000, false));
        assert!(!log_use(&mut log, &song, "Sunday", t + 3_600_000, false), "song still in this service");
        assert!(log_use(&mut log, &song, "Next Sunday", t + 7 * 86_400_000, false));
        assert_eq!(log.len(), 4);
    }

    #[test]
    fn real_files_folders_and_names() {
        let dir = std::env::temp_dir().join(format!("songs-test-{}", std::process::id()));
        let sub = dir.join("Christmas");
        std::fs::create_dir_all(&sub).unwrap();
        let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../crates/suite-core/tests/data");
        std::fs::copy(data.join("Holy_Forever_Christmas-lyrics.txt"), sub.join("Holy_Forever_Christmas-lyrics.txt")).unwrap();
        std::fs::copy(data.join("Goodness_Of_God-lyrics.txt"), dir.join("Goodness_Of_God-lyrics.txt")).unwrap();
        std::fs::write(dir.join("cover.jpg"), b"x").unwrap();
        std::fs::write(dir.join("song7.pro"), b"\x0a\x12\x08\x01\x02\x03\x04\x05\x06\x07binary").unwrap();
        let files = expand_paths(vec![dir.clone()]);
        assert_eq!(files.len(), 3, "jpg skipped, sub-folder searched: {files:?}");
        let res: Vec<ImportedFile> = files.iter().map(|p| import_file(p, 4, 5)).collect();
        let ok: Vec<&str> = res.iter().filter_map(|r| r.presentation.as_ref().map(|p| p.title.as_str())).collect();
        assert_eq!(ok, vec!["Holy Forever (Christmas)", "Goodness Of God"], "in path order (Christmas/… sorts first)");
        let pro7 = res.iter().find(|r| r.path.ends_with("song7.pro")).unwrap();
        assert!(pro7.error.as_deref().unwrap().contains("ProPresenter 7"));
        let src = res[1].presentation.as_ref().unwrap().source.as_ref().unwrap();
        assert_eq!((src.file.as_str(), src.imported_at), ("Goodness_Of_God-lyrics.txt", 5));
        assert_eq!(file_title(Path::new("/d/What_A_Beautiful_Name-lyrics.txt")), "What A Beautiful Name");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
