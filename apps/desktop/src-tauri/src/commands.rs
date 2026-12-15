//! General commands: show file, engine, patch, DMX hardware.

use crate::state::AppState;
use crate::usb_dmx::SerialPortInfo;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::Arc;
use suite_core::engine::{Command, Event};
use suite_core::lighting::Look;
use suite_core::presenter::Presentation;
use suite_core::show::Show;
use tauri::State;

type S<'a> = State<'a, Arc<AppState>>;

#[tauri::command]
pub fn get_show(state: S<'_>) -> Show {
    state.show()
}

/// Every module talks to the engine through this one command.
#[tauri::command]
pub fn engine_command(state: S<'_>, command: Command) -> Vec<Event> {
    crate::shared_sync::note_command(&command);
    state.dispatch(command)
}

#[derive(Serialize)]
pub struct EngineStatus {
    pub active_cue: Option<u32>,
    pub live_slide: Option<(u32, u32)>,
    pub programmer: Look,
    pub layers: suite_core::engine::Layers,
    pub show_path: Option<PathBuf>,
    pub active_effects: Vec<u32>,
    pub effect_sizes: Vec<suite_core::engine::EffectSize>,
    pub grand_master: f32,
    pub group_levels: Vec<suite_core::engine::GroupLevel>,
    pub blackout: bool,
    pub cue_list_entry: Option<u32>,
    /// Master tempo; `beat_phase` 0..1 = where in the beat we are right now (for the tempo light).
    pub bpm: f32,
    pub beat_phase: f32,
    pub tempo_source: suite_core::engine::TempoSource,
    /// "Match background" running (its lights and fade), or not.
    pub match_background: Option<suite_core::lighting::matching::MatchState>,
    /// The live slide's next slide in the running order, and its place in its song's order.
    pub live_next: Option<(u32, u32)>,
    pub live_index: Option<usize>,
}

/// The built-in effect presets (the Effects panel's preset picker).
#[tauri::command]
pub fn effect_presets() -> Vec<suite_core::lighting::effects::EffectPreset> {
    suite_core::lighting::effects::presets()
}

/// Patch › Import…: read a CSV / TSV export and match each row against the library (sent by the UI as a
/// flat candidate list — the engine never reads the library) and the show's own profiles. Nothing changes
/// until the UI commits the preview through `updateShow`.
#[tauri::command]
pub async fn patch_import_preview(
    state: S<'_>,
    path: std::path::PathBuf,
    library: Vec<suite_core::lighting::patch_import::Candidate>,
) -> Result<suite_core::lighting::patch_import::ImportPreview, String> {
    use suite_core::lighting::patch_import::{decode_text, preview};
    let show = state.show();
    tauri::async_runtime::spawn_blocking(move || {
        let bytes = std::fs::read(&path).map_err(|e| format!("Couldn't read {}: {e}", path.display()))?;
        preview(&decode_text(&bytes), &library, &show)
    })
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn engine_status(state: S<'_>) -> EngineStatus {
    let mut e = state.engine.lock().unwrap();
    let (bpm, beat_phase, tempo_source) = match e.tempo_event(std::time::Instant::now()) {
        suite_core::engine::Event::TempoChanged { bpm, beat_phase, source } => (bpm, beat_phase, source),
        _ => unreachable!("tempo_event always returns TempoChanged"),
    };
    let (live_next, live_index) = e.live_place();
    EngineStatus {
        live_next,
        live_index,
        active_cue: e.active_cue(),
        live_slide: e.live_slide(),
        programmer: e.programmer.clone(),
        layers: e.layers().clone(),
        show_path: state.show_path.lock().unwrap().clone(),
        active_effects: e.active_effects().to_vec(),
        effect_sizes: e.effect_sizes(),
        grand_master: e.grand_master(),
        group_levels: e.group_levels(),
        blackout: e.blackout(),
        cue_list_entry: e.cue_list_entry(),
        match_background: e.matching().cloned(),
        bpm,
        beat_phase,
        tempo_source,
    }
}

#[tauri::command]
pub fn open_show(app: tauri::AppHandle, state: S<'_>, path: PathBuf) -> Result<Show, String> {
    let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let mut show: Show = serde_json::from_str(&text).map_err(|e| format!("Not a valid show file: {e}"))?;
    crate::models::relink_models(&mut show, &path);
    state.dispatch(Command::LoadShow { show: show.clone() });
    *state.show_path.lock().unwrap() = Some(path.clone());
    remember(&app, &state, &path, &show.name);
    Ok(show)
}

fn remember(app: &tauri::AppHandle, state: &AppState, path: &std::path::Path, name: &str) {
    let mut s = state.settings.lock().unwrap();
    s.remember_show(path, name);
    let _ = s.save(app);
}

#[derive(Serialize)]
pub struct RecentShowInfo {
    pub path: PathBuf,
    pub name: String,
    pub used_at: u64,
    /// False if the file has been moved or deleted since.
    pub exists: bool,
    /// This is the show that's open now.
    pub current: bool,
}

/// Shows opened or saved on this computer (Presenter › Services), newest first.
#[tauri::command]
pub fn recent_shows(state: S<'_>) -> Vec<RecentShowInfo> {
    let current = state.show_path.lock().unwrap().clone();
    let list = state.settings.lock().unwrap().recent_shows.clone();
    list.into_iter()
        .map(|r| RecentShowInfo { exists: r.path.exists(), current: current.as_ref() == Some(&r.path), path: r.path, name: r.name, used_at: r.used_at })
        .collect()
}

/// Take a show off the Services list (the file itself is kept).
#[tauri::command]
pub fn forget_recent_show(app: tauri::AppHandle, state: S<'_>, path: PathBuf) -> Result<(), String> {
    let mut s = state.settings.lock().unwrap();
    s.recent_shows.retain(|r| r.path != path);
    s.save(&app)
}

#[tauri::command]
pub fn save_show(app: tauri::AppHandle, state: S<'_>, path: Option<PathBuf>) -> Result<PathBuf, String> {
    let path = path
        .or_else(|| state.show_path.lock().unwrap().clone())
        .ok_or("No file chosen")?;
    let show = state.show();
    let json = serde_json::to_string_pretty(&show).map_err(|e| e.to_string())?;
    std::fs::write(&path, json).map_err(|e| e.to_string())?;
    *state.show_path.lock().unwrap() = Some(path.clone());
    remember(&app, &state, &path, &show.name);
    Ok(path)
}

#[tauri::command]
pub fn new_demo_show(state: S<'_>) -> Show {
    let show = suite_core::demo::demo_show();
    state.dispatch(Command::LoadShow { show: show.clone() });
    *state.show_path.lock().unwrap() = None;
    show
}

/// Pure helper: pasted lyrics -> presentation (the UI adds it to the show).
#[tauri::command]
pub fn parse_lyrics(state: S<'_>, title: String, text: String, max_lines: Option<usize>) -> Presentation {
    let id = state.engine.lock().unwrap().show.next_presentation_id();
    suite_core::presenter::parse_lyrics(id, &title, &text, max_lines.unwrap_or(4))
}

#[tauri::command]
pub fn patch_warnings(state: S<'_>) -> Vec<String> {
    state.engine.lock().unwrap().show.patch_warnings()
}

#[tauri::command]
pub fn list_serial_ports() -> Vec<SerialPortInfo> {
    crate::usb_dmx::list_ports()
}

/// Every output with packets/s, errors, other senders on its universe, duplicate warnings.
#[tauri::command]
pub fn dmx_output_status(state: S<'_>) -> crate::dmx_out::DmxStatus {
    crate::dmx_out::status(&state)
}

/// This computer's network adapters (for choosing where DMX goes).
#[tauri::command]
pub fn network_interfaces() -> Vec<crate::dmx_net::NetInterface> {
    crate::dmx_net::interfaces()
}

/// Every sACN / Art-Net source heard right now (incl. this app, marked `own`).
#[tauri::command]
pub fn dmx_sources(state: S<'_>) -> Vec<suite_core::dmx::sources::SourceInfo> {
    state.net.table.lock().unwrap().all(std::time::Instant::now())
}

/// ArtPoll: lists Art-Net nodes that answer within ~1.5 s. Async: it waits on the network.
#[tauri::command]
pub async fn artnet_discover(state: S<'_>, interface: Option<String>) -> Result<Vec<suite_core::dmx::artnet::ArtNode>, String> {
    let net = state.net.clone();
    tauri::async_runtime::spawn_blocking(move || {
        net.poll(interface).map_err(|e| e.to_string())?;
        std::thread::sleep(std::time::Duration::from_millis(1500));
        let mut nodes: Vec<_> = net.nodes.lock().unwrap().iter().map(|(n, _)| n.clone()).collect();
        nodes.sort_by_key(|a| (a.ip.clone(), a.bind_index));
        Ok(nodes)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Start (or stop with `kind: None`) a test pattern on one output.
#[tauri::command]
pub fn dmx_output_test(state: S<'_>, index: usize, kind: Option<crate::dmx_out::DmxTestKind>) {
    *state.dmx_test.lock().unwrap() = kind.map(|kind| crate::dmx_out::DmxTest { index, kind, started: std::time::Instant::now() });
}

/// Which display each output screen opens on (this computer).
#[tauri::command]
pub fn screen_monitors(state: S<'_>) -> std::collections::BTreeMap<u32, usize> {
    state.settings.lock().unwrap().screen_monitors.clone()
}

/// Choose the display for an output screen (`None` = open in a window).
#[tauri::command]
pub fn set_screen_monitor(app: tauri::AppHandle, state: S<'_>, screen: u32, monitor: Option<usize>) -> Result<(), String> {
    let mut s = state.settings.lock().unwrap();
    match monitor {
        Some(m) => s.screen_monitors.insert(screen, m),
        None => s.screen_monitors.remove(&screen),
    };
    s.save(&app)
}
