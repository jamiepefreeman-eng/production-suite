//! SongSelect (and CCLI reporting) inside the app: a separate window showing the real CCLI website.
//! The person signs in themselves (the site keeps them signed in like a browser would); the app never
//! sees the password and never reads the site's pages. When the site downloads a file, it is saved in
//! the app's data folder ("SongSelect downloads") and:
//!   * a song file (lyrics .txt, ChordPro…) is read and handed to the main window as `song-file-found`,
//!     exactly like the Downloads watcher — it lands in the Inbox with the Add to service / Edit / Undo toast;
//!   * anything else (chord chart / lead sheet PDFs) is opened with the computer's own viewer.
//!
//! This window has no access to the app's commands: its label isn't in any capability, and it shows a
//! remote site, which Tauri never gives IPC access unless a capability lists it.

use crate::song_watch::FoundSong;
use crate::songs::{ccli_url_allowed, import_file, is_song_file, now_ms, open_with_system};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tauri::webview::{DownloadEvent, NewWindowResponse};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

pub const LABEL: &str = "ccli";

/// Runs in every page of the window: hands song downloads to the app (see the file's header).
const PAGE_SCRIPT: &str = include_str!("ccli_window.js");
/// The page script "navigates" here with the song; the app cancels the navigation and imports it.
const BRIDGE_HOST: &str = "production-suite.invalid";

/// A song handed over by the page script: `?name=…&text=…`.
fn bridge_song(url: &tauri::Url) -> Option<(String, String)> {
    if url.host_str() != Some(BRIDGE_HOST) {
        return None;
    }
    let (mut name, mut text) = (String::new(), None);
    for (k, v) in url.query_pairs() {
        match k.as_ref() {
            "name" => name = v.into_owned(),
            "text" => text = Some(v.into_owned()),
            _ => {}
        }
    }
    Some((name, text?))
}

/// Save a song the page handed over and import it like any download.
fn save_and_import(app: &AppHandle, name: &str, text: &str) {
    let Some(dir) = downloads_dir(app) else { return };
    let path = unique_path(&dir, &file_name_for(Path::new(name), ""));
    match std::fs::write(&path, text) {
        Ok(()) => finished(app, path),
        Err(e) => {
            let _ = app.emit("ccli-download", CcliDownload { file: path.display().to_string(), outcome: "failed".into(), error: Some(e.to_string()) });
        }
    }
}

/// `ccli-download` event: what happened to a file downloaded in the SongSelect window.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CcliDownload {
    pub file: String,
    /// "song" (imported — a `song-file-found` follows), "opened" (not a song: opened in its viewer) or "failed".
    pub outcome: String,
    pub error: Option<String>,
}

/// Where each download in progress is going (macOS doesn't report the path when it finishes).
static DESTINATIONS: Mutex<Option<HashMap<String, PathBuf>>> = Mutex::new(None);

fn downloads_dir(app: &AppHandle) -> Option<PathBuf> {
    let d = app.path().app_data_dir().ok()?.join("SongSelect downloads");
    std::fs::create_dir_all(&d).ok()?;
    Some(d)
}

/// A safe file name: the one the site suggested, else the last part of the URL.
fn file_name_for(suggested: &Path, url: &str) -> String {
    let from_suggest = suggested.file_name().and_then(|n| n.to_str()).map(str::to_string);
    let from_url = url.split(['?', '#']).next().and_then(|u| u.rsplit('/').next()).map(str::to_string);
    let raw = from_suggest.filter(|n| !n.is_empty()).or(from_url.filter(|n| !n.is_empty())).unwrap_or_else(|| "download".into());
    let mut name: String = raw.chars().map(|c| if c.is_control() || "/\\\\:*?\"<>|".contains(c) { '_' } else { c }).collect();
    name = name.trim().trim_start_matches('.').to_string();
    if name.is_empty() {
        name = "download".into();
    }
    if Path::new(&name).extension().is_none() {
        name.push_str(".txt"); // SongSelect's lyrics download is plain text
    }
    name
}

/// `dir/name`, or `dir/name (2).ext`… if that's taken.
fn unique_path(dir: &Path, name: &str) -> PathBuf {
    let p = dir.join(name);
    if !p.exists() {
        return p;
    }
    let path = Path::new(name);
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("download");
    let ext = path.extension().and_then(|s| s.to_str()).map(|e| format!(".{e}")).unwrap_or_default();
    (2..).map(|n| dir.join(format!("{stem} ({n}){ext}"))).find(|p| !p.exists()).unwrap()
}

fn finished(app: &AppHandle, path: PathBuf) {
    let file = path.display().to_string();
    let report = |outcome: &str, error: Option<String>| {
        let _ = app.emit("ccli-download", CcliDownload { file: file.clone(), outcome: outcome.into(), error });
    };
    if is_song_file(&path) {
        let imported = import_file(&path, 4, now_ms());
        if imported.presentation.is_some() {
            report("song", None);
            let _ = app.emit("song-file-found", FoundSong { file: imported, moved_to: None });
            return;
        }
        if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("txt")) {
            report("failed", imported.error.or(Some("couldn't read a song in this file".into())));
            return;
        }
    }
    match open_with_system(&file) {
        Ok(()) => report("opened", None),
        Err(e) => report("failed", Some(e)),
    }
}

/// Open (or bring forward) the SongSelect window at `url` (a SongSelect / CCLI address).
/// Async: window-creating commands must not run on the UI thread (CLAUDE.md rule 7).
#[tauri::command]
pub async fn open_ccli_window(app: AppHandle, url: String) -> Result<(), String> {
    if !ccli_url_allowed(&url) {
        return Err("only SongSelect / CCLI pages can be opened".into());
    }
    let parsed: tauri::Url = url.parse().map_err(|e| format!("{e}"))?;
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.navigate(parsed);
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        return Ok(());
    }
    let dl_app = app.clone();
    let nav_app = app.clone();
    let popup_app = app.clone();
    WebviewWindowBuilder::new(&app, LABEL, WebviewUrl::External(parsed))
        .initialization_script(PAGE_SCRIPT)
        .on_navigation(move |url| {
            let Some((name, text)) = bridge_song(url) else { return true };
            let app = nav_app.clone();
            std::thread::spawn(move || save_and_import(&app, &name, &text));
            false // never actually go there
        })
        // Links that would open a new window (target=_blank) open in this window instead.
        .on_new_window(move |url, _features| {
            if matches!(url.scheme(), "http" | "https") {
                if let Some(w) = popup_app.get_webview_window(LABEL) {
                    let _ = w.navigate(url);
                }
            }
            NewWindowResponse::Deny
        })
        .title("SongSelect — downloads go straight into your Library")
        .inner_size(1180.0, 860.0)
        .min_inner_size(640.0, 480.0)
        .on_download(move |_webview, event| {
            match event {
                DownloadEvent::Requested { url, destination } => {
                    let Some(dir) = downloads_dir(&dl_app) else { return false };
                    let target = unique_path(&dir, &file_name_for(destination, url.as_str()));
                    *destination = target.clone();
                    DESTINATIONS.lock().unwrap().get_or_insert_with(HashMap::new).insert(url.to_string(), target);
                }
                DownloadEvent::Finished { url, path, success } => {
                    let remembered = DESTINATIONS.lock().unwrap().get_or_insert_with(HashMap::new).remove(url.as_str());
                    match path.filter(|p| !p.as_os_str().is_empty()).or(remembered) {
                        Some(p) if success => finished(&dl_app, p),
                        p => {
                            let _ = dl_app.emit(
                                "ccli-download",
                                CcliDownload {
                                    file: p.map(|p| p.display().to_string()).unwrap_or_default(),
                                    outcome: "failed".into(),
                                    error: Some("the download didn't finish".into()),
                                },
                            );
                        }
                    }
                }
                _ => {}
            }
            true
        })
        .build()
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn songs_handed_over_by_the_page() {
        let u: tauri::Url = "https://production-suite.invalid/import?name=Song-lyrics.txt&text=Title%0A%0AVerse%201%0ALine%20%26%20more%2B".parse().unwrap();
        assert_eq!(bridge_song(&u), Some(("Song-lyrics.txt".into(), "Title\n\nVerse 1\nLine & more+".into())));
        assert_eq!(bridge_song(&"https://songselect.ccli.com/import?text=x".parse().unwrap()), None);
        assert_eq!(bridge_song(&"https://production-suite.invalid/import?name=a".parse().unwrap()), None);
        assert_eq!(file_name_for(Path::new("song.txt"), ""), "song.txt");
        assert_eq!(file_name_for(Path::new(""), ""), "download.txt");
    }

    #[test]
    fn download_names_are_safe_and_unique() {
        assert_eq!(file_name_for(Path::new("/x/What_A_Beautiful_Name-lyrics.txt"), "https://s/x"), "What_A_Beautiful_Name-lyrics.txt");
        assert_eq!(file_name_for(Path::new(""), "https://songselect.ccli.com/api/Download?id=1"), "Download.txt");
        assert_eq!(file_name_for(Path::new("a/b:c?.pdf"), ""), "b_c_.pdf");
        assert_eq!(file_name_for(Path::new(""), "https://x/"), "download.txt");
        let dir = std::env::temp_dir().join(format!("ccli-test-{}", now_ms()));
        std::fs::create_dir_all(&dir).unwrap();
        let first = unique_path(&dir, "Song.txt");
        std::fs::write(&first, "x").unwrap();
        assert_eq!(unique_path(&dir, "Song.txt").file_name().unwrap(), "Song (2).txt");
        let _ = std::fs::remove_dir_all(dir);
    }
}
