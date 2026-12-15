//! Shared folder (Presenter › Library › ☁ Shared): presentations made on one computer, used on another.
//!
//! The church picks a folder that Dropbox / iCloud Drive / OneDrive / Google Drive keeps in step on every
//! computer (`Settings.shared_folder`). Sharing a presentation writes `Presentations/<name>.pcshare.json`
//! (`suite_core::presenter::shared`) and copies its pictures / videos into `Media/`. Another computer adds it
//! to its service; from then on the `shared-sync` thread keeps the two in step every 2 s:
//! * only the file changed: read it in (not while that presentation is live, not while someone is typing);
//! * only this copy changed: write it out once it has been still for 3 s;
//! * both changed: keep this copy, add the other as "<title> (from <computer>)", write ours out.
//!
//! What was last in step ("base" fingerprints) is kept in app data `shared-sync.json`, NOT in the show: the UI
//! sends the whole show while someone types, which could otherwise put old bookkeeping back.

use crate::state::AppState;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use suite_core::engine::Command;
use suite_core::presenter::shared::{self, fnv64, SharedLink, SharedPresentation, MEDIA_DIR, PRESENTATIONS_DIR};
use suite_core::presenter::{MediaItem, Presentation};
use tauri::{AppHandle, Emitter, Manager, State};

const TICK: Duration = Duration::from_secs(2);
/// A local edit is written out once the presentation hasn't changed for this long.
const SETTLE_MS: u64 = 3000;
/// Updates from the other computer wait until nobody has edited the show for this long.
const UI_QUIET_MS: u64 = 4000;
/// After reading an update in, an old copy coming back within this time is the UI's stale echo, not an edit.
const ECHO_MS: u64 = 15_000;

fn mono_ms() -> u64 {
    static T0: OnceLock<Instant> = OnceLock::new();
    T0.get_or_init(Instant::now).elapsed().as_millis() as u64
}
fn epoch_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

static LAST_UI_EDIT: AtomicU64 = AtomicU64::new(0);

/// Called for every engine command from the UI: whole-show replaces mean someone is editing.
pub fn note_command(cmd: &Command) {
    if matches!(cmd, Command::ReplaceShow { .. }) {
        LAST_UI_EDIT.store(mono_ms(), Ordering::Relaxed);
    }
}

/// This computer's name for "updated by".
pub fn computer_name() -> String {
    static NAME: OnceLock<String> = OnceLock::new();
    NAME.get_or_init(|| {
        if let Ok(n) = std::env::var("COMPUTERNAME") {
            return n;
        }
        #[cfg(target_os = "macos")]
        if let Ok(o) = std::process::Command::new("scutil").args(["--get", "ComputerName"]).output() {
            let n = String::from_utf8_lossy(&o.stdout).trim().to_string();
            if !n.is_empty() {
                return n;
            }
        }
        std::env::var("HOSTNAME").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "another computer".into())
    })
    .clone()
}

/// Fingerprint of a presentation's content (the link itself doesn't count).
pub fn fingerprint(p: &Presentation) -> u64 {
    let mut p = p.clone();
    p.shared = None;
    fnv64(&serde_json::to_vec(&p).unwrap_or_default())
}

// ───────────────────────────────────────────── files

fn presentations_dir(folder: &Path) -> PathBuf {
    folder.join(PRESENTATIONS_DIR)
}

/// Path of a media item inside the shared folder ("Media/1a2b3c4d-logo.png"), copying the file there when needed.
/// Media already inside the folder (it came from another computer) keeps its place.
fn share_media(folder: &Path, m: &MediaItem) -> Result<String, String> {
    let src = Path::new(&m.path);
    if let Ok(rel) = src.strip_prefix(folder) {
        return Ok(rel.to_string_lossy().replace('\\', "/"));
    }
    let size = std::fs::metadata(src).map(|x| x.len()).map_err(|e| format!("“{}” can't be read ({e}) — is it still on this computer?", m.name))?;
    let name = src.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "media".into());
    let rel = format!("{MEDIA_DIR}/{:08x}-{name}", fnv64(format!("{}|{size}", m.path).as_bytes()) as u32);
    let dest = folder.join(&rel);
    if std::fs::metadata(&dest).map(|x| x.len()).ok() != Some(size) {
        std::fs::create_dir_all(folder.join(MEDIA_DIR)).map_err(|e| e.to_string())?;
        let tmp = dest.with_extension("partial");
        std::fs::copy(src, &tmp).map_err(|e| format!("Couldn't copy “{}”: {e}", m.name))?;
        std::fs::rename(&tmp, &dest).map_err(|e| e.to_string())?;
    }
    Ok(rel)
}

/// Write presentation `id` of `show` to `file` (copying its media). Returns the bytes' fingerprint.
fn write_package(folder: &Path, show: &suite_core::show::Show, id: u32, file: &str) -> Result<u64, String> {
    let mut failed: Option<String> = None;
    let pkg = shared::package(
        show,
        id,
        |m| {
            share_media(folder, m).unwrap_or_else(|e| {
                failed.get_or_insert(e);
                m.path.clone()
            })
        },
        epoch_ms(),
        &computer_name(),
    )
    .ok_or("That presentation no longer exists")?;
    if let Some(e) = failed {
        return Err(e);
    }
    let bytes = serde_json::to_vec_pretty(&pkg).map_err(|e| e.to_string())?;
    let dir = presentations_dir(folder);
    std::fs::create_dir_all(&dir).map_err(|e| format!("Couldn't use the shared folder: {e}"))?;
    let path = dir.join(file);
    let tmp = path.with_extension("partial");
    std::fs::write(&tmp, &bytes).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
    Ok(fnv64(&bytes))
}

fn read_package(folder: &Path, file: &str) -> Result<(SharedPresentation, u64), String> {
    let bytes = std::fs::read(presentations_dir(folder).join(file)).map_err(|e| e.to_string())?;
    let pkg: SharedPresentation = serde_json::from_slice(&bytes).map_err(|e| format!("{file} isn't a shared presentation ({e})"))?;
    Ok((pkg, fnv64(&bytes)))
}

// ───────────────────────────────────────────── sync bookkeeping (app data)

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq)]
struct Base {
    local: u64,
    disk: u64,
}

#[derive(Default)]
pub struct SyncState {
    bases: HashMap<String, Base>,
    loaded: bool,
    /// presentation id → (fingerprint, since): local edits settle before being written.
    pending: HashMap<u32, (u64, u64)>,
    /// presentation id → (fingerprint before the last read-in, when).
    pulled: HashMap<u32, (u64, u64)>,
}

fn sync_state() -> &'static Mutex<SyncState> {
    static S: OnceLock<Mutex<SyncState>> = OnceLock::new();
    S.get_or_init(Default::default)
}

fn bases_path(app: &AppHandle) -> Option<PathBuf> {
    app.path().app_data_dir().ok().map(|d| d.join("shared-sync.json"))
}

fn key(state: &AppState, file: &str) -> String {
    let show = state.show_path.lock().unwrap().clone().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
    format!("{show}|{file}")
}

fn with_bases<R>(app: &AppHandle, f: impl FnOnce(&mut HashMap<String, Base>) -> R) -> R {
    let mut s = sync_state().lock().unwrap();
    if !s.loaded {
        s.loaded = true;
        if let Some(b) = bases_path(app).and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice(&b).ok()) {
            s.bases = b;
        }
    }
    let before = s.bases.clone();
    let r = f(&mut s.bases);
    if s.bases != before {
        if let (Some(p), Ok(b)) = (bases_path(app), serde_json::to_vec(&s.bases)) {
            let _ = std::fs::write(p, b);
        }
    }
    r
}

fn folder(state: &AppState) -> Option<PathBuf> {
    state.settings.lock().unwrap().shared_folder.clone().filter(|f| f.is_dir())
}

#[derive(Debug, Clone, Serialize)]
pub struct SyncNote {
    pub title: String,
    /// "in" (read the other computer's changes), "out" (wrote ours), "conflict", "error".
    pub direction: String,
    pub by: String,
    pub message: Option<String>,
}

// ───────────────────────────────────────────── commands

#[derive(Debug, Clone, Serialize)]
pub struct SharedItem {
    pub file: String,
    pub title: String,
    pub kind: suite_core::presenter::PresentationKind,
    pub slides: usize,
    pub updated_ms: u64,
    pub updated_by: String,
    /// The presentation in the open show that is linked to this file.
    pub in_show: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct SharedStatus {
    pub folder: Option<String>,
    pub items: Vec<SharedItem>,
    pub error: Option<String>,
    pub computer: String,
}

fn status_of(state: &AppState) -> SharedStatus {
    let mut st = SharedStatus { computer: computer_name(), ..Default::default() };
    let Some(dir) = state.settings.lock().unwrap().shared_folder.clone() else { return st };
    st.folder = Some(dir.to_string_lossy().to_string());
    if !dir.is_dir() {
        st.error = Some("The shared folder isn't there on this computer — is Dropbox / iCloud / OneDrive / Google Drive set up?".into());
        return st;
    }
    let show = state.show();
    let linked = |file: &str| show.presentations.iter().find(|p| p.shared.as_ref().is_some_and(|l| l.file == file)).map(|p| p.id);
    if let Ok(rd) = std::fs::read_dir(presentations_dir(&dir)) {
        for e in rd.flatten() {
            let file = e.file_name().to_string_lossy().to_string();
            if !file.ends_with(shared::EXTENSION) {
                continue;
            }
            if let Ok((pkg, _)) = read_package(&dir, &file) {
                st.items.push(SharedItem {
                    in_show: linked(&file),
                    title: pkg.presentation.title,
                    kind: pkg.presentation.kind,
                    slides: pkg.presentation.slides.len(),
                    updated_ms: pkg.updated_ms,
                    updated_by: pkg.updated_by,
                    file,
                });
            }
        }
    }
    st.items.sort_by_key(|i| std::cmp::Reverse(i.updated_ms));
    st
}

#[tauri::command]
pub fn shared_status(state: State<'_, Arc<AppState>>) -> SharedStatus {
    status_of(&state)
}

#[tauri::command]
pub fn shared_set_folder(app: AppHandle, state: State<'_, Arc<AppState>>, folder: Option<String>) -> Result<SharedStatus, String> {
    let dir = folder.map(PathBuf::from);
    if let Some(d) = &dir {
        if !d.is_dir() {
            return Err("That folder doesn't exist".into());
        }
        std::fs::create_dir_all(presentations_dir(d)).map_err(|e| format!("Couldn't use that folder: {e}"))?;
        std::fs::create_dir_all(d.join(MEDIA_DIR)).map_err(|e| e.to_string())?;
    }
    {
        let mut s = state.settings.lock().unwrap();
        s.shared_folder = dir;
        s.save(&app)?;
    }
    Ok(status_of(&state))
}

/// Share a presentation (or write a linked one out now). Returns its file name.
#[tauri::command]
pub async fn shared_publish(app: AppHandle, state: State<'_, Arc<AppState>>, presentation: u32) -> Result<String, String> {
    let st: Arc<AppState> = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let dir = folder(&st).ok_or("Choose the shared folder first")?;
        let show = st.show();
        let p = show.presentations.iter().find(|p| p.id == presentation).ok_or("That presentation no longer exists")?;
        let file = p.shared.as_ref().map(|l| l.file.clone()).unwrap_or_else(|| shared::file_name(&p.title, epoch_ms()));
        let disk = write_package(&dir, &show, presentation, &file)?;
        let local = fingerprint(p);
        if p.shared.is_none() {
            st.dispatch(Command::SetSharedLink { presentation, link: Some(SharedLink { file: file.clone() }) });
        }
        with_bases(&app, |b| b.insert(key(&st, &file), Base { local, disk }));
        Ok(file)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Add a shared presentation to the open show (or find the one already linked). Returns its id.
#[tauri::command]
pub async fn shared_add(app: AppHandle, state: State<'_, Arc<AppState>>, file: String) -> Result<u32, String> {
    let st: Arc<AppState> = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        if let Some(id) = st.show().presentations.iter().find(|p| p.shared.as_ref().is_some_and(|l| l.file == file)).map(|p| p.id) {
            return Ok(id);
        }
        let dir = folder(&st).ok_or("Choose the shared folder first")?;
        let (pkg, disk) = read_package(&dir, &file)?;
        st.dispatch(Command::AddSharedPresentation { package: pkg, base: dir.to_string_lossy().to_string(), file: file.clone(), replace: None });
        let show = st.show();
        let p = show
            .presentations
            .iter()
            .filter(|p| p.shared.as_ref().is_some_and(|l| l.file == file))
            .max_by_key(|p| p.id)
            .ok_or("Couldn't add it")?;
        let local = fingerprint(p);
        with_bases(&app, |b| b.insert(key(&st, &file), Base { local, disk }));
        Ok(p.id)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Stop keeping a presentation in step (it stays in the show and in the folder).
#[tauri::command]
pub fn shared_unlink(app: AppHandle, state: State<'_, Arc<AppState>>, presentation: u32) {
    let file = state.show().presentations.iter().find(|p| p.id == presentation).and_then(|p| p.shared.clone()).map(|l| l.file);
    state.dispatch(Command::SetSharedLink { presentation, link: None });
    if let Some(f) = file {
        let k = key(&state, &f);
        with_bases(&app, |b| b.remove(&k));
    }
}

#[tauri::command]
pub fn shared_open_folder(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    let dir = folder(&state).ok_or("Choose the shared folder first")?;
    crate::songs::open_with_system(&dir.to_string_lossy())
}

// ───────────────────────────────────────────── the sync thread

pub fn spawn(state: Arc<AppState>, app: AppHandle) {
    let _ = std::thread::Builder::new().name("shared-sync".into()).spawn(move || loop {
        std::thread::sleep(TICK);
        if let Some(dir) = folder(&state) {
            sync_once(&state, &app, &dir);
        }
    });
}

fn note(app: &AppHandle, title: &str, direction: &str, by: &str, message: Option<String>) {
    let _ = app.emit("shared-sync", SyncNote { title: title.into(), direction: direction.into(), by: by.into(), message });
}

fn pull(state: &AppState, dir: &Path, pkg: SharedPresentation, file: &str, id: u32) -> u64 {
    state.dispatch(Command::AddSharedPresentation { package: pkg, base: dir.to_string_lossy().to_string(), file: file.into(), replace: Some(id) });
    state.show().presentations.iter().find(|p| p.id == id).map(fingerprint).unwrap_or(0)
}

/// What to do with one linked presentation this tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Nothing,
    /// Read the file in (the other computer changed it, or the UI put an old copy back).
    Pull,
    /// Wait (it's on screen, someone is typing, or our edit hasn't settled).
    Wait,
    /// Write ours out.
    Push,
    /// Both changed: keep ours, add theirs as a copy, write ours out.
    Conflict,
}

fn decide(local_changed: bool, disk_changed: bool, echo: bool, live: bool, quiet: bool, settled: bool) -> Step {
    if (disk_changed || echo) && (!local_changed || echo) {
        return if live || !quiet { Step::Wait } else { Step::Pull };
    }
    if !local_changed {
        return Step::Nothing;
    }
    if !settled {
        return Step::Wait;
    }
    if disk_changed {
        Step::Conflict
    } else {
        Step::Push
    }
}

fn sync_once(state: &AppState, app: &AppHandle, dir: &Path) {
    let (linked, live) = {
        let e = state.engine.lock().unwrap();
        let linked: Vec<Presentation> = e.show.presentations.iter().filter(|p| p.shared.is_some()).cloned().collect();
        (linked, e.live_slide().map(|(p, _)| p))
    };
    let now = mono_ms();
    let quiet = now.saturating_sub(LAST_UI_EDIT.load(Ordering::Relaxed)) >= UI_QUIET_MS;
    for p in linked {
        let file = p.shared.as_ref().map(|l| l.file.clone()).unwrap_or_default();
        let Ok((pkg, disk)) = read_package(dir, &file) else { continue }; // not synced here yet / removed
        let local = fingerprint(&p);
        let k = key(state, &file);
        let base = with_bases(app, |b| *b.entry(k.clone()).or_insert(Base { local, disk }));
        let local_changed = local != base.local;
        let disk_changed = disk != base.disk;
        // The UI's copy from before a read-in coming back: read it in again rather than writing old slides out.
        let echo = {
            let s = sync_state().lock().unwrap();
            s.pulled.get(&p.id).is_some_and(|(old, at)| *old == local && now.saturating_sub(*at) < ECHO_MS)
        };
        // Has our edit been still long enough to write out?
        let settled = local_changed && {
            let mut s = sync_state().lock().unwrap();
            let e = s.pending.entry(p.id).or_insert((local, now));
            if e.0 != local {
                *e = (local, now);
            }
            now.saturating_sub(e.1) >= SETTLE_MS
        };
        let step = decide(local_changed, disk_changed, echo, live == Some(p.id), quiet, settled);
        if step == Step::Pull {
            let by = pkg.updated_by.clone();
            let title = pkg.presentation.title.clone();
            let new_local = pull(state, dir, pkg, &file, p.id);
            with_bases(app, |b| b.insert(k.clone(), Base { local: new_local, disk }));
            sync_state().lock().unwrap().pulled.insert(p.id, (local, now));
            sync_state().lock().unwrap().pending.remove(&p.id);
            if !echo {
                note(app, &title, "in", &by, None);
            }
            continue;
        }
        if step == Step::Nothing {
            sync_state().lock().unwrap().pending.remove(&p.id);
            continue;
        }
        if step == Step::Wait {
            continue;
        }
        if step == Step::Conflict {
            // Both changed: keep ours, add theirs next to it so nothing is lost.
            let by = pkg.updated_by.clone();
            let mut theirs = pkg;
            theirs.presentation.title = format!("{} (from {})", theirs.presentation.title, by);
            state.dispatch(Command::AddSharedPresentation { package: theirs, base: dir.to_string_lossy().to_string(), file: format!("conflict-{file}"), replace: None });
            if let Some(copy) = state.show().presentations.iter().filter(|x| x.shared.as_ref().is_some_and(|l| l.file == format!("conflict-{file}"))).map(|x| x.id).max() {
                state.dispatch(Command::SetSharedLink { presentation: copy, link: None });
            }
            note(app, &p.title, "conflict", &by, Some(format!("Changed here and on {by} at the same time — kept this version, the other is in the library as “{} (from {by})”", p.title)));
        }
        let show = state.show();
        match write_package(dir, &show, p.id, &file) {
            Ok(new_disk) => {
                with_bases(app, |b| b.insert(k.clone(), Base { local, disk: new_disk }));
                sync_state().lock().unwrap().pending.remove(&p.id);
                note(app, &p.title, "out", &computer_name(), None);
            }
            Err(e) => note(app, &p.title, "error", "", Some(e)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_inside_the_folder_keeps_its_place_and_others_are_copied_once() {
        let tmp = std::env::temp_dir().join(format!("pc-shared-{}", epoch_ms()));
        let folder = tmp.join("Dropbox");
        std::fs::create_dir_all(folder.join(MEDIA_DIR)).unwrap();
        let inside = folder.join(MEDIA_DIR).join("abc-bg.jpg");
        std::fs::write(&inside, b"jpeg").unwrap();
        let outside = tmp.join("logo.png");
        std::fs::write(&outside, b"png data").unwrap();
        let item = |p: &Path| MediaItem {
            id: 1,
            name: "x".into(),
            path: p.to_string_lossy().to_string(),
            kind: suite_core::presenter::MediaKind::Image,
            analysis: None,
            triggers: vec![],
            settings: Default::default(),
            thumb: None,
        };
        assert_eq!(share_media(&folder, &item(&inside)).unwrap(), "Media/abc-bg.jpg");
        let rel = share_media(&folder, &item(&outside)).unwrap();
        assert!(rel.starts_with("Media/") && rel.ends_with("-logo.png"), "{rel}");
        assert_eq!(std::fs::read(folder.join(&rel)).unwrap(), b"png data");
        assert_eq!(share_media(&folder, &item(&outside)).unwrap(), rel, "same file, same name, copied once");
        assert!(share_media(&folder, &item(&tmp.join("gone.png"))).is_err());
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn each_case_does_the_safe_thing() {
        use Step::*;
        // (local changed, disk changed, echo, live, quiet, settled)
        assert_eq!(decide(false, false, false, false, true, false), Nothing);
        assert_eq!(decide(false, true, false, false, true, false), Pull, "the other computer edited it");
        assert_eq!(decide(false, true, false, true, true, false), Wait, "not while it's on screen");
        assert_eq!(decide(false, true, false, false, false, false), Wait, "not while someone is typing");
        assert_eq!(decide(true, false, false, false, true, false), Wait, "our edit hasn't settled");
        assert_eq!(decide(true, false, false, false, true, true), Push);
        assert_eq!(decide(true, false, false, false, false, true), Push, "writing out doesn't wait for typing to stop");
        assert_eq!(decide(true, true, false, false, true, true), Conflict);
        assert_eq!(decide(true, true, false, false, true, false), Wait, "a conflict also waits for our edit to settle");
        assert_eq!(decide(true, false, true, false, true, true), Pull, "an old copy coming back is read over, not written out");
        assert_eq!(decide(true, true, true, false, true, true), Pull);
    }

    #[test]
    fn round_trip_between_two_computers() {
        use suite_core::presenter::{PresentationKind, Slide, SlideTrigger};
        use suite_core::show::Show;
        let tmp = std::env::temp_dir().join(format!("pc-trip-{}", epoch_ms()));
        let (home_pics, dropbox_home, dropbox_church) = (tmp.join("pictures"), tmp.join("home/Dropbox"), tmp.join("church/Dropbox"));
        std::fs::create_dir_all(&home_pics).unwrap();
        std::fs::create_dir_all(&dropbox_home).unwrap();
        std::fs::write(home_pics.join("giving.jpg"), b"jpeg bytes").unwrap();

        // Home computer: announcements with a background picture.
        let mut home = Show::default();
        home.media.push(MediaItem {
            id: 3,
            name: "giving.jpg".into(),
            path: home_pics.join("giving.jpg").to_string_lossy().to_string(),
            kind: suite_core::presenter::MediaKind::Image,
            analysis: None,
            triggers: vec![],
            settings: Default::default(),
            thumb: None,
        });
        home.presentations.push(Presentation {
            id: 1,
            title: "Announcements".into(),
            kind: PresentationKind::Announcement,
            slides: vec![Slide { id: 1, text: "Giving".into(), triggers: vec![SlideTrigger::Media { media: Some(3) }], ..Default::default() }],
            ..Default::default()
        });
        let file = shared::file_name("Announcements", 7);
        let d1 = write_package(&dropbox_home, &home, 1, &file).unwrap();

        // Dropbox copies the folder to the church computer.
        let copy = |from: &Path, to: &Path| {
            for sub in [PRESENTATIONS_DIR, MEDIA_DIR] {
                std::fs::create_dir_all(to.join(sub)).unwrap();
                for e in std::fs::read_dir(from.join(sub)).unwrap().flatten() {
                    std::fs::copy(e.path(), to.join(sub).join(e.file_name())).unwrap();
                }
            }
        };
        copy(&dropbox_home, &dropbox_church);

        // Church computer adds it: the picture is found in its own Dropbox.
        let mut church = Show::default();
        let (pkg, d2) = read_package(&dropbox_church, &file).unwrap();
        assert_eq!(d1, d2);
        let id = shared::merge(&mut church, &pkg, &dropbox_church.to_string_lossy(), &file, None);
        let bg = &church.media[0];
        assert!(Path::new(&bg.path).starts_with(&dropbox_church), "{}", bg.path);
        assert_eq!(std::fs::read(&bg.path).unwrap(), b"jpeg bytes");

        // The church computer fixes a typo and it goes back out (its media is already in the folder).
        church.presentations.iter_mut().find(|p| p.id == id).unwrap().slides[0].text = "Giving & tithes".into();
        let before = std::fs::read_dir(dropbox_church.join(MEDIA_DIR)).unwrap().count();
        write_package(&dropbox_church, &church, id, &file).unwrap();
        assert_eq!(std::fs::read_dir(dropbox_church.join(MEDIA_DIR)).unwrap().count(), before, "no second copy of the picture");
        copy(&dropbox_church, &dropbox_home);

        // Home reads it back in place.
        let (pkg, _) = read_package(&dropbox_home, &file).unwrap();
        shared::merge(&mut home, &pkg, &dropbox_home.to_string_lossy(), &file, Some(1));
        let p = home.presentations.iter().find(|p| p.id == 1).unwrap();
        assert_eq!(p.slides[0].text, "Giving & tithes");
        assert_eq!(p.shared.as_ref().unwrap().file, file);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn fingerprint_ignores_the_link() {
        let mut p = Presentation { title: "Announcements".into(), ..Default::default() };
        let a = fingerprint(&p);
        p.shared = Some(SharedLink { file: "x.pcshare.json".into() });
        assert_eq!(fingerprint(&p), a);
        p.title.push('!');
        assert_ne!(fingerprint(&p), a);
    }
}
