//! Moving previews for video tiles in the media bin: a strip of a few frames (one JPEG), made by the
//! main window (`presenter/mediaThumbs.ts`) and kept in the app's data folder — not in the show file,
//! which is sent whole on every edit. Named after the video's path, size and modified time, so a
//! changed file gets a fresh strip.

use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use tauri::{AppHandle, Manager};

fn dir(app: &AppHandle) -> Result<PathBuf, String> {
    let d = app.path().app_data_dir().map_err(|e| e.to_string())?.join("media-previews");
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    Ok(d)
}

/// File name for a video's strip (None if the video can't be read).
fn strip_name(video: &Path) -> Option<String> {
    let m = std::fs::metadata(video).ok()?;
    let modified = m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
    let mut h = DefaultHasher::new();
    video.hash(&mut h);
    m.len().hash(&mut h);
    modified.hash(&mut h);
    Some(format!("{:016x}.jpg", h.finish()))
}

/// Strips that already exist: video path → strip file path.
#[tauri::command]
pub fn media_strips(app: AppHandle, paths: Vec<String>) -> Result<HashMap<String, String>, String> {
    let d = dir(&app)?;
    Ok(paths
        .into_iter()
        .filter_map(|p| {
            let f = d.join(strip_name(Path::new(&p))?);
            f.is_file().then(|| (p, f.display().to_string()))
        })
        .collect())
}

/// Save a strip (JPEG bytes) for a video; returns the file's path.
#[tauri::command]
pub fn save_media_strip(app: AppHandle, path: String, jpeg: Vec<u8>) -> Result<String, String> {
    if jpeg.len() < 4 || jpeg[..2] != [0xFF, 0xD8] {
        return Err("not a JPEG".into());
    }
    let name = strip_name(Path::new(&path)).ok_or("can't read the video file")?;
    let f = dir(&app)?.join(name);
    std::fs::write(&f, jpeg).map_err(|e| e.to_string())?;
    Ok(f.display().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_names_follow_the_file() {
        let d = std::env::temp_dir().join(format!("strip-test-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let v = d.join("loop.mp4");
        std::fs::write(&v, b"abc").unwrap();
        let a = strip_name(&v).unwrap();
        assert!(a.ends_with(".jpg") && a.len() == 20);
        assert_eq!(strip_name(&v), Some(a.clone()), "same file, same name");
        std::fs::write(&v, b"abcdef").unwrap();
        assert_ne!(strip_name(&v), Some(a), "a changed file gets a new strip");
        assert_eq!(strip_name(&d.join("missing.mp4")), None);
        let _ = std::fs::remove_dir_all(d);
    }
}
