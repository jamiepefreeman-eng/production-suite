//! Builds DMX outputs from the show and runs the 40 Hz loop.
//!
//! Network outputs (sACN / Art-Net) send through `dmx_net::NetHub` (one CID, shared sequence
//! counters that survive rebuilds); USB outputs own their serial port. Each output has its own
//! refresh rate and optional "send only on change + 1 s keep-alive". Duplicate outputs (same
//! universe to the same place) are refused here as well as in the UI.

use crate::state::AppState;
use crate::viz_input::VizSource;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::{Duration, Instant};
use std::collections::BTreeMap;
use suite_core::dmx::sources::{Protocol, SourceInfo, SourceTable};
use suite_core::dmx::{output_conflicts, should_go_quiet, DmxFrame, DmxOutput, DmxOutputConfig, DmxSink, OutputConflict};
use suite_core::lighting::{decode_visuals, universe_is_dark, FixtureVisual};
use tauri::{AppHandle, Emitter};

const DMX_HZ: u64 = 40;
const VIZ_EVERY_N_FRAMES: u64 = 2; // 20 Hz to the UI
const KEEPALIVE: Duration = Duration::from_secs(1);

pub struct OutputSlot {
    pub index: usize,
    pub out: DmxOutput,
    /// USB outputs only.
    pub usb: Option<Box<dyn DmxSink>>,
    pub last_data: Option<Vec<u8>>,
    pub last_sent: Option<Instant>,
    pub next_due: Instant,
    /// Send times in the last second.
    pub sent: Vec<Instant>,
    pub last_error: Option<String>,
    /// When this output's universe last went dark (nothing lit); None while something is lit.
    pub dark_since: Option<Instant>,
    /// Not sending because nothing is lit and another console has control (`WhenDark`).
    pub quiet: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DmxTestKind {
    /// Channel 1 on/off every half second (on top of the live look).
    Flash,
    /// Each light patched on this universe at full in turn.
    Chase,
}

pub struct DmxTest {
    pub index: usize,
    pub kind: DmxTestKind,
    pub started: Instant,
}

fn is_network(o: &DmxOutput) -> bool {
    matches!(o.kind, DmxOutputConfig::Sacn { .. } | DmxOutputConfig::ArtNet { .. })
}

pub fn rebuild(state: &AppState) {
    let configs = state.engine.lock().unwrap().show.dmx_outputs.clone();
    let conflicts = output_conflicts(&configs);
    let mut slots = Vec::new();
    let mut errors = Vec::new();
    // Keep packet counters of outputs that didn't change.
    let mut old: Vec<OutputSlot> = std::mem::take(&mut *state.outputs.lock().unwrap());
    state.net.reset_sockets();
    for (index, out) in configs.iter().enumerate() {
        if !out.enabled {
            continue;
        }
        if let Some(c) = conflicts.iter().find(|c| c.blocking && c.b == index) {
            errors.push(format!("{} not started: {}", out.display_name(), c.message));
            continue;
        }
        let reuse = old.iter().position(|s| s.out == *out && s.index == index).map(|i| old.remove(i));
        if let Some(mut s) = reuse {
            s.next_due = Instant::now();
            slots.push(s);
            continue;
        }
        let usb = match &out.kind {
            DmxOutputConfig::EnttecPro { port, .. } => Some(crate::usb_dmx::open_pro(port)),
            DmxOutputConfig::OpenDmx { port, .. } => Some(crate::usb_dmx::open_open_dmx(port)),
            _ => None,
        };
        let usb = match usb {
            Some(Ok(s)) => Some(s),
            Some(Err(e)) => {
                errors.push(format!("{}: {e}", out.display_name()));
                continue;
            }
            None => None,
        };
        slots.push(OutputSlot {
            index,
            out: out.clone(),
            usb,
            last_data: None,
            last_sent: None,
            next_due: Instant::now(),
            sent: Vec::new(),
            last_error: None,
            dark_since: None,
            quiet: false,
        });
    }
    // sACN outputs that stopped (removed, paused, moved to another universe): tell receivers
    // now so another console takes over at once, not after a 2.5 s timeout.
    for o in old.iter().filter(|o| !o.quiet && o.last_sent.is_some()) {
        if !slots.iter().any(|n| same_stream(&n.out, &o.out)) {
            let _ = state.net.terminate(&o.out, o.last_data.as_deref().unwrap_or(&[0u8; 512]));
        }
    }
    // Old USB ports are closed here (dropped) before the new ones are used.
    drop(old);
    state.net.update_listening(&configs);
    *state.outputs.lock().unwrap() = slots;
    *state.output_errors.lock().unwrap() = errors;
    *state.outputs_built_from.lock().unwrap() = configs;
}

/// Same sACN universe to the same place (multicast or the same unicast IP).
fn same_stream(a: &DmxOutput, b: &DmxOutput) -> bool {
    match (&a.kind, &b.kind) {
        (DmxOutputConfig::Sacn { sacn_universe: ua, unicast_ip: ia, .. }, DmxOutputConfig::Sacn { sacn_universe: ub, unicast_ip: ib, .. }) => {
            ua == ub && ia.as_deref().unwrap_or("").trim() == ib.as_deref().unwrap_or("").trim()
        }
        _ => false,
    }
}

/// Other consoles a receiver of this output would also hear: the same protocol universe, plus
/// the other protocol on the matching universe (sACN universe N ↔ Art-Net port address N−1,
/// how most nodes pair them) — a node fed both may switch between them too.
fn others_for(table: &SourceTable, out: &DmxOutput, now: Instant) -> Vec<SourceInfo> {
    let (sacn_u, art_p) = match &out.kind {
        DmxOutputConfig::Sacn { sacn_universe, .. } => (*sacn_universe, sacn_universe.checked_sub(1)),
        DmxOutputConfig::ArtNet { artnet_universe, .. } => (artnet_universe + 1, Some(*artnet_universe)),
        _ => return vec![],
    };
    let mut v = table.sources(Protocol::Sacn, sacn_u, now);
    if let Some(p) = art_p {
        v.extend(table.sources(Protocol::ArtNet, p, now));
    }
    v.retain(|s| !s.own);
    v
}

/// Stop every network output (app closing): sACN receivers are told straight away.
pub fn stop_all(state: &AppState) {
    let mut outs = state.outputs.lock().unwrap();
    for o in outs.iter().filter(|o| !o.quiet && o.last_sent.is_some()) {
        let _ = state.net.terminate(&o.out, o.last_data.as_deref().unwrap_or(&[0u8; 512]));
    }
    outs.clear();
}

pub fn rebuild_if_needed(state: &AppState) {
    let current = state.engine.lock().unwrap().show.dmx_outputs.clone();
    if *state.outputs_built_from.lock().unwrap() != current {
        rebuild(state);
    }
}

#[derive(Serialize, Clone)]
pub(crate) struct VizFrame<'a> {
    pub source: &'a str,
    pub fixtures: Vec<FixtureVisual>,
}

/// The test pattern for an output, or None when the test is over.
fn test_data(t: &DmxTest, live: &[u8], show: &suite_core::show::Show, universe: u16, now: Instant) -> Option<Vec<u8>> {
    let el = now.duration_since(t.started).as_secs_f32();
    match t.kind {
        DmxTestKind::Flash => {
            if el > 8.0 {
                return None;
            }
            let mut d = live.to_vec();
            d[0] = if ((el * 2.0) as u32).is_multiple_of(2) { 255 } else { 0 };
            Some(d)
        }
        DmxTestKind::Chase => {
            let mut lights: Vec<(u16, u16)> = show
                .fixtures
                .iter()
                .filter(|f| f.universe == universe && f.address > 0)
                .map(|f| (f.address, show.profile(&f.profile_id).map(|p| p.footprint()).unwrap_or(1).max(1)))
                .collect();
            lights.sort();
            let step = 0.6;
            if lights.is_empty() {
                lights = (1..=16).map(|a| (a, 1)).collect();
            }
            let i = (el / step) as usize;
            let (addr, len) = *lights.get(i)?;
            let mut d = vec![0u8; 512];
            for a in addr..addr.saturating_add(len) {
                if (1..=512).contains(&a) {
                    d[a as usize - 1] = 255;
                }
            }
            Some(d)
        }
    }
}

pub fn spawn_loop(state: Arc<AppState>, app: AppHandle) {
    std::thread::Builder::new()
        .name("dmx".into())
        .spawn(move || {
            let period = Duration::from_millis(1000 / DMX_HZ);
            let mut next = Instant::now();
            let mut n: u64 = 0;
            loop {
                let now = Instant::now();
                let frame = state.engine.lock().unwrap().frame(now);
                send_outputs(&state, &frame, now);

                if n.is_multiple_of(VIZ_EVERY_N_FRAMES) {
                    let source = state.viz_source.lock().unwrap().clone();
                    let (label, ext) = match source {
                        VizSource::Internal => ("internal", None),
                        _ => ("external", Some(external_frame(&state, &source))),
                    };
                    let engine = state.engine.lock().unwrap();
                    let visuals = decode_visuals(&engine.show, ext.as_ref().unwrap_or(&frame));
                    drop(engine);
                    let _ = app.emit("visualizer-frame", VizFrame { source: label, fixtures: visuals });
                }

                n += 1;
                next += period;
                let now = Instant::now();
                if next > now {
                    std::thread::sleep(next - now);
                } else {
                    next = now; // fell behind; don't spiral
                }
            }
        })
        .expect("spawn dmx thread");
}

fn send_outputs(state: &AppState, frame: &DmxFrame, now: Instant) {
    // The test pattern needs the patch; read it before taking the outputs lock (never hold both long).
    let test = state.dmx_test.lock().unwrap().as_ref().map(|t| (t.index, t.kind, t.started));
    let show_for_test = test.map(|_| state.engine.lock().unwrap().show.clone());
    // Which outputs could hand over to another console: is their universe dark, is anyone else
    // sending it? Worked out before taking the outputs lock (never hold two locks long).
    let configs: Vec<(usize, DmxOutput)> = state.outputs.lock().unwrap().iter().filter(|s| s.usb.is_none()).map(|s| (s.index, s.out.clone())).collect();
    let mut dark: BTreeMap<u16, bool> = BTreeMap::new();
    let mut others: BTreeMap<usize, bool> = BTreeMap::new();
    if !configs.is_empty() {
        {
            let engine = state.engine.lock().unwrap();
            for (_, o) in &configs {
                let u = o.show_universe();
                dark.entry(u).or_insert_with(|| frame.universes.get(&u).is_none_or(|d| universe_is_dark(&engine.show, u, d)));
            }
        }
        let table = state.net.table.lock().unwrap();
        for (i, o) in &configs {
            others.insert(*i, !others_for(&table, o, now).is_empty());
        }
    }
    let mut syncs = Vec::new();
    let mut test_over = false;
    {
        let mut outs = state.outputs.lock().unwrap();
        for slot in outs.iter_mut() {
            slot.sent.retain(|t| now.duration_since(*t) < Duration::from_secs(1));
            if now < slot.next_due {
                continue;
            }
            let hz = slot.out.refresh_hz.clamp(1, DMX_HZ as u8) as u64;
            slot.next_due += Duration::from_micros(1_000_000 / hz);
            if slot.next_due < now {
                slot.next_due = now;
            }
            let zero = vec![0u8; 512];
            let live = frame.universes.get(&slot.out.show_universe()).unwrap_or(&zero);
            let mut data = live.clone();
            let mut testing = false;
            if let (Some((i, kind, started)), Some(show)) = (test, &show_for_test) {
                if i == slot.index {
                    match test_data(&DmxTest { index: i, kind, started }, live, show, slot.out.show_universe(), now) {
                        Some(d) => {
                            data = d;
                            testing = true;
                        }
                        None => test_over = true,
                    }
                }
            }
            // Hand over to another console while nothing is lit here (network outputs only).
            if slot.usb.is_none() {
                let is_dark = !testing && dark.get(&slot.out.show_universe()).copied().unwrap_or(false);
                slot.dark_since = if is_dark { slot.dark_since.or(Some(now)) } else { None };
                let dark_ms = slot.dark_since.map(|t| now.duration_since(t).as_millis() as u64);
                if should_go_quiet(slot.out.when_dark, dark_ms, others.get(&slot.index).copied().unwrap_or(false)) {
                    if !slot.quiet {
                        slot.quiet = true;
                        if let Err(e) = state.net.terminate(&slot.out, &data) {
                            slot.last_error = Some(e.to_string());
                        }
                    }
                    continue;
                }
                slot.quiet = false;
            }
            if slot.out.send_on_change
                && !testing
                && slot.last_data.as_ref() == Some(&data)
                && slot.last_sent.is_some_and(|t| now.duration_since(t) < KEEPALIVE)
            {
                continue;
            }
            let r = match slot.usb.as_mut() {
                Some(usb) => usb.send(slot.out.show_universe(), &data).map(|_| None),
                None if is_network(&slot.out) => state.net.send(&slot.out, &data),
                None => Ok(None),
            };
            match r {
                Ok(sync) => {
                    slot.last_error = None;
                    slot.last_sent = Some(now);
                    slot.sent.push(now);
                    slot.last_data = Some(data);
                    if let Some(s) = sync {
                        syncs.push(s);
                    }
                }
                Err(e) => slot.last_error = Some(e.to_string()),
            }
        }
    }
    syncs.sort_by_key(|(u, i, t)| (*u, *i, t.to_string()));
    syncs.dedup();
    for (u, iface, target) in syncs {
        let _ = state.net.send_sync(u, iface, target);
    }
    if test_over {
        *state.dmx_test.lock().unwrap() = None;
    }
}

/// What the Visualizer shows in external mode: other consoles only (never our own packets).
fn external_frame(state: &AppState, source: &VizSource) -> DmxFrame {
    let table = state.net.table.lock().unwrap();
    let mut f = DmxFrame::default();
    match source {
        VizSource::Internal => {}
        VizSource::Sacn { universes, .. } => {
            for u in 1..=(*universes).max(1) {
                if let Some(d) = table.merged(Protocol::Sacn, u) {
                    f.universes.insert(u, d);
                }
            }
        }
        VizSource::ArtNet { .. } => {
            for p in table.universes(Protocol::ArtNet) {
                if let Some(d) = table.merged(Protocol::ArtNet, p) {
                    // Art-Net port address 0 = show universe 1.
                    f.universes.insert(p + 1, d);
                }
            }
        }
    }
    f
}

// ── Status for the Outputs editor ─────────────────────────────────────────

#[derive(Serialize, Clone)]
pub struct OutputStatus {
    pub index: usize,
    pub name: String,
    pub running: bool,
    pub packets_per_sec: u32,
    pub error: Option<String>,
    /// Other senders a receiver of this output also hears (not us).
    pub other_sources: Vec<SourceInfo>,
    /// Not sending right now: nothing lit here and another console has control.
    pub quiet: bool,
    pub warning: Option<String>,
}

#[derive(Serialize, Clone)]
pub struct DmxStatus {
    pub outputs: Vec<OutputStatus>,
    pub conflicts: Vec<OutputConflict>,
    pub errors: Vec<String>,
    /// This install's sACN CID (hex), shown so it can be told apart from other sources.
    pub cid: String,
    pub testing: Option<usize>,
}

pub fn status(state: &AppState) -> DmxStatus {
    let configs = state.engine.lock().unwrap().show.dmx_outputs.clone();
    let now = Instant::now();
    let running: Vec<(usize, u32, Option<String>, bool)> = state
        .outputs
        .lock()
        .unwrap()
        .iter()
        .map(|s| (s.index, s.sent.iter().filter(|t| now.duration_since(**t) < Duration::from_secs(1)).count() as u32, s.last_error.clone(), s.quiet))
        .collect();
    let table = state.net.table.lock().unwrap();
    let outputs = configs
        .iter()
        .enumerate()
        .map(|(index, o)| {
            let r = running.iter().find(|r| r.0 == index);
            let others = others_for(&table, o, now);
            let warning = match &o.kind {
                DmxOutputConfig::ArtNet { .. } => state.net.art_port_warning(&o.interface),
                _ => None,
            };
            OutputStatus {
                index,
                name: o.display_name(),
                running: r.is_some(),
                packets_per_sec: r.map(|r| r.1).unwrap_or(0),
                error: r.and_then(|r| r.2.clone()),
                quiet: r.is_some_and(|r| r.3),
                other_sources: others,
                warning,
            }
        })
        .collect();
    drop(table);
    let mut errors = state.output_errors.lock().unwrap().clone();
    if let Some(e) = state.net.rx_error.lock().unwrap().clone() {
        errors.push(e);
    }
    DmxStatus {
        outputs,
        conflicts: output_conflicts(&configs),
        errors,
        cid: suite_core::dmx::sacn::cid_hex(&state.net.cid()),
        testing: state.dmx_test.lock().unwrap().as_ref().map(|t| t.index),
    }
}

#[cfg(test)]
mod tests {
    use suite_core::dmx::{DmxOutput, DmxOutputConfig};

    #[test]
    fn old_show_files_keep_their_outputs() {
        // As saved by v0.16 and earlier: protocol fields only.
        let old = r#"[{"type":"sacn","universe":1,"sacn_universe":1,"priority":100,"unicast_ip":null},
                      {"type":"art_net","ip":"2.255.255.255","universe":2,"artnet_universe":1}]"#;
        let v: Vec<DmxOutput> = serde_json::from_str(old).unwrap();
        assert!(v.iter().all(|o| o.enabled && o.refresh_hz == 40 && !o.send_on_change && o.interface.is_none()));
        assert!(matches!(&v[0].kind, DmxOutputConfig::Sacn { source_name, sync_universe: 0, .. } if source_name.is_empty()));
        // New format round-trips, flat (type + all fields side by side).
        let j = serde_json::to_value(&v[1]).unwrap();
        assert_eq!(j["type"], "art_net");
        assert_eq!(j["refresh_hz"], 40);
        let back: DmxOutput = serde_json::from_value(j).unwrap();
        assert_eq!(back, v[1]);
    }
}
