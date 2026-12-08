//! Visualizer › import a 3D model (SketchUp Free exports STL). The STL is read, converted to metres / Y-up,
//! split into its connected pieces (suite_core::mesh) and each piece is written as its own small STL in a
//! models folder next to the show file (app data until the show is saved), so the show can travel with
//! its folder. A re-import of an updated file also returns which old piece each new one matches.

use serde::{Deserialize, Serialize};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use suite_core::mesh;
use tauri::{AppHandle, Manager};

/// Most pieces kept per model; the smallest rest become one "Small details" piece.
const MAX_PARTS: usize = 150;
/// Corners closer than this (metres) are the same point.
const WELD_M: f32 = 0.0005;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ImportedPart {
    pub name: String,
    pub path: String,
    pub min: [f32; 3],
    pub max: [f32; 3],
    pub triangles: u32,
    /// Re-import: the old piece (index into `old`) this one matches.
    pub matched: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ModelImport {
    /// From the file name.
    pub name: String,
    pub source: String,
    /// Whole model, metres (width, height, depth).
    pub size: [f32; 3],
    pub parts: Vec<ImportedPart>,
    /// Tiny pieces were merged into "Small details".
    pub merged: bool,
    pub folder: String,
}

/// Where the pieces go: "<show name> models/<file> <id>" next to the show, else the app data folder.
fn out_dir(app: &AppHandle, show_path: Option<&str>, source: &Path) -> Result<PathBuf, String> {
    let stem = source.file_stem().and_then(|s| s.to_str()).unwrap_or("model");
    let mut h = DefaultHasher::new();
    source.hash(&mut h);
    std::time::SystemTime::now().hash(&mut h);
    let leaf = format!("{} {:06x}", stem.chars().filter(|c| !"/\\\\:*?\"<>|".contains(*c)).collect::<String>(), h.finish() & 0xffffff);
    let base = match show_path.map(Path::new).filter(|p| p.parent().is_some_and(|d| d.is_dir())) {
        Some(show) => {
            let name = show.file_stem().and_then(|s| s.to_str()).unwrap_or("show");
            show.parent().unwrap().join(format!("{name} models"))
        }
        None => app.path().app_data_dir().map_err(|e| e.to_string())?.join("models"),
    };
    let d = base.join(leaf);
    std::fs::create_dir_all(&d).map_err(|e| format!("Couldn't make {}: {e}", d.display()))?;
    Ok(d)
}

fn import(app: &AppHandle, path: &Path, unit: &str, z_up: bool, split: bool, show_path: Option<&str>, old: &[([f32; 3], [f32; 3])]) -> Result<ModelImport, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("Couldn't read {}: {e}", path.display()))?;
    let mut tris = mesh::parse_stl(&bytes)?;
    mesh::to_stage(&mut tris, unit, z_up);
    let (mut parts, merged) = if split {
        mesh::limit_parts(mesh::split_parts(&tris, WELD_M), MAX_PARTS)
    } else {
        let (min, max) = mesh::bounds(&tris);
        (vec![mesh::Part { tris, min, max }], false)
    };
    mesh::centre_on_floor(&mut parts);
    let all: Vec<mesh::Tri> = parts.iter().flat_map(|p| p.tris.iter().copied()).collect();
    let (lo, hi) = mesh::bounds(&all);
    let dir = out_dir(app, show_path, path)?;
    let boxes: Vec<([f32; 3], [f32; 3])> = parts.iter().map(|p| (p.min, p.max)).collect();
    let matched = if old.is_empty() { vec![None; parts.len()] } else { mesh::match_parts(old, &boxes, 0.1) };
    let mut out = Vec::new();
    let last = parts.len().saturating_sub(1);
    for (i, p) in parts.iter().enumerate() {
        let file = dir.join(format!("part-{:03}.stl", i + 1));
        std::fs::write(&file, mesh::write_stl(&p.tris)).map_err(|e| format!("Couldn't write {}: {e}", file.display()))?;
        let name = if merged && i == last { "Small details".to_string() } else if parts.len() == 1 { "Whole model".to_string() } else { format!("{} {}", mesh::guess_name(p), i + 1) };
        out.push(ImportedPart { name, path: file.display().to_string(), min: p.min, max: p.max, triangles: p.tris.len() as u32, matched: matched[i] });
    }
    Ok(ModelImport {
        name: path.file_stem().and_then(|s| s.to_str()).unwrap_or("Model").to_string(),
        source: path.display().to_string(),
        size: [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]],
        parts: out,
        merged,
        folder: dir.display().to_string(),
    })
}

/// Import (or re-import, with the old pieces' boxes in `old`) one STL file. Async: big files take a moment.
#[tauri::command]
pub async fn import_model(
    app: AppHandle,
    path: String,
    unit: String,
    z_up: bool,
    split: bool,
    show_path: Option<String>,
    old: Option<Vec<([f32; 3], [f32; 3])>>,
) -> Result<ModelImport, String> {
    tauri::async_runtime::spawn_blocking(move || import(&app, Path::new(&path), &unit, z_up, split, show_path.as_deref(), &old.unwrap_or_default()))
        .await
        .map_err(|e| e.to_string())?
}

/// A show opened on another computer: model piece files that aren't at their saved path are looked for
/// in the same-named folder next to the show file ("<show> models/<model>/part-001.stl").
pub fn relink_models(show: &mut suite_core::show::Show, show_path: &Path) {
    let Some(dir) = show_path.parent() else { return };
    let relink = |p: &mut String| {
        if p.is_empty() || Path::new(p).exists() {
            return;
        }
        let old = Path::new(p.as_str());
        let tail: Vec<&std::ffi::OsStr> = old.iter().rev().take(3).collect();
        if tail.len() == 3 {
            let cand = dir.join(tail[2]).join(tail[1]).join(tail[0]);
            if cand.exists() {
                *p = cand.display().to_string();
            }
        }
    };
    for s in &mut show.scenery {
        for part in &mut s.parts {
            relink(&mut part.path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relinks_parts_next_to_a_moved_show() {
        let root = std::env::temp_dir().join(format!("relink-{}", std::process::id()));
        let part = root.join("Sunday models").join("venue 1a2b3c").join("part-001.stl");
        std::fs::create_dir_all(part.parent().unwrap()).unwrap();
        std::fs::write(&part, b"x").unwrap();
        let mut show = suite_core::show::Show::default();
        show.scenery.push(suite_core::show::Scenery {
            parts: vec![suite_core::show::ModelPart { path: "/Users/old/Church/Sunday models/venue 1a2b3c/part-001.stl".into(), ..Default::default() }],
            ..Default::default()
        });
        relink_models(&mut show, &root.join("Sunday.json"));
        assert_eq!(show.scenery[0].parts[0].path, part.display().to_string());
        let _ = std::fs::remove_dir_all(root);
    }
}
