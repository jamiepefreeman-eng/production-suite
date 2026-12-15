//! The show engine: one place that owns state and turns commands from any
//! module into events for every module.
//!
//! ```text
//!  Presenter ─┐                         ┌─> Presenter (live slide)
//!  Lighting  ─┼─ Command ─> Engine ─ Event ─┼─> Lighting  (programmer, cues)
//!  Audio     ─┤                         ├─> Audio     (MixerOut -> desk)
//!  Visualizer┘           frame(now) ──> DMX outputs + Visualizer
//! ```

use crate::ai::{self, Intent};
use crate::dmx::DmxFrame;
use crate::lighting::matching::{MatchAction, MatchState};
use crate::lighting::tempo::TempoClock;
use crate::lighting::{render_look, Cue, FixtureState, Look, PanTilt, PositionPreset};
use crate::mixer::MixerCommand;
use crate::presenter::{ClearLayer, SlideTrigger};
use crate::midi::{MidiControl, MidiMessage};
use crate::show::{Show, ShowItemKind};
use std::collections::BTreeMap;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Presenter layers besides the slide text, ProPresenter-style: each can be
/// cleared on its own.
#[derive(Debug, Clone, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Layers {
    /// Image / video from the media bin, shown behind the slide text
    /// (replaces the theme background while set).
    pub media: Option<u32>,
    /// Audio from the media bin; the main window plays it.
    pub audio: Option<u32>,
    pub audio_loop: bool,
    pub countdown: Option<Countdown>,
    /// Props showing, in the order they were turned on.
    #[cfg_attr(feature = "serde", serde(default))]
    pub props: Vec<u32>,
    /// A note to the band / speaker on the stage displays ("2 minutes", "Wrap up"). Survives Clear All.
    #[cfg_attr(feature = "serde", serde(default))]
    pub stage_message: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Countdown {
    pub label: String,
    /// Wall-clock end time, so every window counts down to the same moment.
    pub ends_at_unix_ms: u64,
    pub show_on_audience: bool,
}

fn unix_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(tag = "type", rename_all = "snake_case"))]
pub enum Command {
    // ── Presenter
    GoSlide { presentation: u32, slide: u32 },
    ClearSlide,
    /// Background media layer (`None` clears it).
    SetMedia { media: Option<u32> },
    /// Note to the stage displays (`None` / empty removes it).
    SetStageMessage { text: Option<String> },
    /// Next / previous slide in the running order (a video set to "next slide" at its end, …).
    NextSlide,
    PreviousSlide,
    /// Audio layer (`None` stops it).
    PlayAudio { audio: Option<u32>, looped: bool },
    StartCountdown { label: String, seconds: u32, show_on_audience: bool },
    ClearCountdown,
    /// Slide, media, audio, props and countdown (not lighting).
    ClearAll,
    SetProp { prop: u32, on: bool },
    ClearProps,
    RunMacro { id: u32 },
    // ── Lighting
    GoCue { cue: u32 },
    ReleaseCue,
    Blackout { on: bool },
    GrandMaster { level: f32 },
    ClearProgrammer,
    /// Plain-language sentence, parsed offline, applied to the programmer.
    ApplyText { text: String },
    /// Intents from the LLM (or anywhere), applied to the programmer.
    ApplyIntents { intents: Vec<Intent>, unknown: Vec<String>, source: Option<String> },
    /// Direct programmer edit (faders, pan/tilt pads); merged over what's there.
    SetFixtureState { fixtures: Vec<u32>, state: FixtureState },
    /// Set many fixtures to different states in one go (e.g. "match background", ~10×/s).
    MergeProgrammer { look: Look },
    /// Start / stop an effect.
    SetEffect { effect: u32, on: bool },
    /// How much of a running effect is applied (0..1) — the size fader in the Effects panel.
    SetEffectSize { effect: u32, size: f32 },
    /// Lighting cue list: next step / previous step / a particular step (by id).
    CueListGo,
    CueListBack,
    CueListJump { entry: u32 },
    /// Brightness of one group (0..1), on top of everything else.
    GroupMaster { group: String, level: f32 },
    /// Tap tempo (TAP button / key).
    TapTempo,
    /// Set the master tempo (BPM field, ±1 nudge).
    SetBpm { bpm: f32 },
    /// ×2 / ÷2 the master tempo.
    ScaleBpm { factor: f32 },
    /// MIDI clock from a connected input: a tick (0xF8), or Start (0xFA) when `start`.
    MidiClock { start: bool },
    /// A show-page button pressed (`value` 1) or fader moved (`value` 0..1).
    TriggerShowItem { item: u32, value: f32 },
    /// A message from a MIDI controller; mapped to the show page by `ShowItem.midi`.
    MidiInput { message: MidiMessage },
    /// Start / stop "match background" (lights follow the picture on the screens).
    MatchBackground {
        on: bool,
        #[cfg_attr(feature = "serde", serde(default))]
        fade_ms: Option<u32>,
        #[cfg_attr(feature = "serde", serde(default))]
        groups: Vec<String>,
    },
    /// One sampled frame from the main window while matching (ignored when matching is off, so a
    /// late frame can't refill the programmer). `fade_ms` = fade into it (first frame of a new background).
    MatchFrame {
        look: Look,
        #[cfg_attr(feature = "serde", serde(default))]
        fade_ms: Option<u32>,
    },
    RecordCue {
        name: String,
        fade_ms: u32,
        /// File it in this cue group ("" / missing = none).
        #[cfg_attr(feature = "serde", serde(default))]
        group: String,
    },
    DeleteCue { cue: u32 },
    /// Put a presentation from the shared folder into the show (`replace` = update that linked one in place).
    /// `base` = the shared folder on this computer, `file` = its file name in `Presentations/`.
    AddSharedPresentation {
        package: crate::presenter::shared::SharedPresentation,
        base: String,
        file: String,
        #[cfg_attr(feature = "serde", serde(default))]
        replace: Option<u32>,
    },
    /// Link / unlink a presentation and a shared file (the desktop's sync thread keeps the fingerprints).
    SetSharedLink { presentation: u32, link: Option<crate::presenter::shared::SharedLink> },
    /// Edit a recorded cue: put its look in the programmer (the stage shows it; change anything, then `UpdateCue`).
    LoadCue { cue: u32 },
    /// Store the programmer into a recorded cue (merge on top, or replace it), then clear the programmer.
    UpdateCue {
        cue: u32,
        #[cfg_attr(feature = "serde", serde(default))]
        mode: crate::lighting::CueUpdate,
    },
    /// Take attributes out of the programmer for these lights (see `FixtureState::release`).
    ReleaseFixtureParams { fixtures: Vec<u32>, params: Vec<String> },
    /// Store the programmer's current pan/tilt as a named focus position.
    RecordPosition {
        name: String,
        /// Other names the scene builder understands for it.
        #[cfg_attr(feature = "serde", serde(default))]
        aliases: Vec<String>,
    },
    MoveFixture { fixture: u32, position: [f32; 3], rotation: [f32; 3] },
    // ── Audio
    Mixer { command: MixerCommand },
    // ── Show
    /// Start fresh with a new show (clears programmer and playback).
    LoadShow { show: Show },
    /// Replace the show after an edit in any module, keeping what's live.
    ReplaceShow { show: Show },
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(tag = "type", rename_all = "snake_case"))]
pub enum Event {
    ShowChanged,
    LayersChanged { layers: Layers },
    SlideLive {
        presentation: u32,
        slide: u32,
        title: String,
        label: String,
        text: String,
        /// The slide after this one in the running order (each song in its chosen arrangement, repeats
        /// included) — what the stage display shows as NEXT.
        #[cfg_attr(feature = "serde", serde(default))]
        next: Option<(u32, u32)>,
        /// Where this is in the song's own order (0-based; a repeated chorus has several places).
        #[cfg_attr(feature = "serde", serde(default))]
        index: Option<usize>,
    },
    SlideCleared,
    CueFired { cue: u32, name: String },
    CueReleased,
    ProgrammerChanged { look: Look },
    SceneBuilt { applied: Vec<String>, issues: Vec<String>, unknown: Vec<String> },
    BlackoutChanged { on: bool },
    /// Which effects are running, and the size of any not at 100 %.
    EffectsChanged {
        active: Vec<u32>,
        #[cfg_attr(feature = "serde", serde(default))]
        sizes: Vec<EffectSize>,
    },
    /// The master tempo changed. `beat_phase` (0..1) = how far into the beat we were when this
    /// was sent, so a window can flash its tempo light in time.
    TempoChanged { bpm: f32, beat_phase: f32, source: TempoSource },
    /// The cue list moved to this step (id), or left it (`None`).
    CueListChanged { entry: Option<u32> },
    /// Grand master and group levels.
    MastersChanged { grand_master: f32, groups: Vec<GroupLevel> },
    /// Every MIDI message, for "MIDI learn".
    MidiReceived { message: MidiMessage },
    /// "Match background" switched on (with its lights and fade) or off (`None`). The main window
    /// samples the picture and sends `MatchFrame`s.
    MatchBackgroundChanged { state: Option<MatchState> },
    /// The app layer forwards this to the connected desk.
    MixerOut { command: MixerCommand },
    Log { level: LogLevel, message: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
pub enum LogLevel {
    Info,
    Warn,
}

fn info(m: impl Into<String>) -> Event {
    Event::Log { level: LogLevel::Info, message: m.into() }
}
fn warn(m: impl Into<String>) -> Event {
    Event::Log { level: LogLevel::Warn, message: m.into() }
}

/// What last set the master tempo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
pub enum TempoSource {
    Tap,
    /// BPM field, nudge, ×2 / ÷2.
    Manual,
    /// A song going live.
    Song,
    Cue,
    /// A slide / macro / media / MIDI-trigger action.
    Action,
    MidiClock,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct GroupLevel {
    pub group: String,
    pub level: f32,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct EffectSize {
    pub effect: u32,
    pub size: f32,
}

struct Fade {
    from: DmxFrame,
    start: Instant,
    duration: Duration,
}

pub struct Engine {
    pub show: Show,
    pub programmer: Look,
    playback: Look,
    active_cue: Option<u32>,
    live_slide: Option<(u32, u32)>,
    /// Where the live slide is in `Show::play_order` (a repeated chorus appears more than once).
    live_pos: Option<usize>,
    layers: Layers,
    grand_master: f32,
    blackout: bool,
    fade: Option<Fade>,
    last_output: DmxFrame,
    active_effects: Vec<u32>,
    /// Where the cue list is (index into show.cue_list) and the effects it started.
    cue_list_pos: Option<usize>,
    cue_list_effects: Vec<u32>,
    /// Effects the playing cue started.
    cue_effects: Vec<u32>,
    /// When each running effect started (s), for its fade in.
    effect_started: BTreeMap<u32, f64>,
    /// Effects fading out: (id, when it was stopped, how much was showing then).
    effect_stopping: Vec<(u32, f64, f32)>,
    effect_sizes: BTreeMap<u32, f32>,
    /// "Match background" is on for these lights.
    matching: Option<MatchState>,
    group_levels: BTreeMap<String, f32>,
    /// Effects run on time since the engine started.
    epoch: Option<Instant>,
    /// Last value seen per MIDI control (to turn CC buttons into presses).
    midi_last: BTreeMap<(u8, u8, u8), f32>,
    /// Master tempo every tempo-linked effect follows.
    tempo: TempoClock,
    tempo_source: TempoSource,
}

impl Engine {
    pub fn new(mut show: Show) -> Self {
        show.upgrade();
        Self {
            show,
            programmer: Look::default(),
            playback: Look::default(),
            active_cue: None,
            live_slide: None,
            live_pos: None,
            layers: Layers::default(),
            grand_master: 1.0,
            blackout: false,
            fade: None,
            last_output: DmxFrame::default(),
            active_effects: Vec::new(),
            cue_list_pos: None,
            cue_list_effects: Vec::new(),
            cue_effects: Vec::new(),
            effect_started: BTreeMap::new(),
            effect_stopping: Vec::new(),
            effect_sizes: BTreeMap::new(),
            matching: None,
            group_levels: BTreeMap::new(),
            epoch: None,
            midi_last: BTreeMap::new(),
            tempo: TempoClock::default(),
            tempo_source: TempoSource::Manual,
        }
    }

    /// The cue list step that's live (its id).
    pub fn cue_list_entry(&self) -> Option<u32> {
        self.cue_list_pos.and_then(|i| self.show.cue_list.get(i)).map(|e| e.id)
    }

    /// Run cue list step `i`: its scenes merged (later wins), its fade, its effects.
    fn go_cue_list(&mut self, i: usize, now: Instant, ev: &mut Vec<Event>) {
        let Some(entry) = self.show.cue_list.get(i).cloned() else {
            ev.push(warn("The cue list has no more cues"));
            return;
        };
        let mut look = Look::default();
        for id in &entry.scenes {
            match self.show.cue(*id) {
                Some(c) => look = look.merged(&c.look),
                None => ev.push(warn(format!("Cue list “{}”: scene #{id} was deleted", entry.name))),
            }
        }
        self.start_fade(now, entry.fade_ms);
        self.playback = look;
        self.active_cue = entry.scenes.last().copied().filter(|_| entry.scenes.len() == 1);
        self.blackout = false;
        if !self.programmer.is_empty() {
            self.programmer.clear();
            ev.push(Event::ProgrammerChanged { look: self.programmer.clone() });
        }
        // Effects: stop the ones the previous step started, start this step's.
        let stop = std::mem::replace(&mut self.cue_list_effects, entry.effects.clone());
        self.change_effects(&entry.effects, &stop, now, ev);
        self.cue_list_pos = Some(i);
        ev.push(Event::CueListChanged { entry: Some(entry.id) });
        ev.push(Event::CueFired { cue: entry.id, name: entry.name });
    }

    pub fn active_effects(&self) -> &[u32] {
        &self.active_effects
    }

    /// Running effects whose size fader isn't at 100 %.
    pub fn effect_sizes(&self) -> Vec<EffectSize> {
        self.effect_sizes.iter().map(|(effect, size)| EffectSize { effect: *effect, size: *size }).collect()
    }

    pub fn grand_master(&self) -> f32 {
        self.grand_master
    }

    pub fn blackout(&self) -> bool {
        self.blackout
    }

    pub fn group_levels(&self) -> Vec<GroupLevel> {
        self.group_levels.iter().map(|(group, level)| GroupLevel { group: group.clone(), level: *level }).collect()
    }

    /// Seconds since the engine started (the clock effects and the tempo run on).
    fn secs(&mut self, now: Instant) -> f64 {
        now.saturating_duration_since(*self.epoch.get_or_insert(now)).as_secs_f64()
    }

    pub fn bpm(&self) -> f32 {
        self.tempo.bpm()
    }

    /// The tempo-changed event for windows (also sent when they ask for the current state).
    pub fn tempo_event(&mut self, now: Instant) -> Event {
        let t = self.secs(now);
        Event::TempoChanged { bpm: self.tempo.bpm(), beat_phase: self.tempo.beat_phase(t), source: self.tempo_source }
    }

    fn set_tempo(&mut self, bpm: f32, source: TempoSource, now: Instant, ev: &mut Vec<Event>) {
        if !bpm.is_finite() || bpm <= 0.0 {
            ev.push(warn(format!("Tempo {bpm} isn't a BPM")));
            return;
        }
        let t = self.secs(now);
        self.tempo.set_bpm(bpm, t);
        self.tempo_source = source;
        ev.push(self.tempo_event(now));
    }

    fn masters_changed(&self) -> Event {
        Event::MastersChanged { grand_master: self.grand_master, groups: self.group_levels() }
    }

    fn set_effect(&mut self, id: u32, on: bool, now: Instant, ev: &mut Vec<Event>) {
        if on && !self.show.effects.iter().any(|e| e.id == id) {
            ev.push(warn(format!("No effect #{id}")));
            return;
        }
        if on {
            self.change_effects(&[id], &[], now, ev);
        } else {
            self.change_effects(&[], &[id], now, ev);
        }
    }

    /// Start `start` (unless running) and stop `stop` (unless also in `start`), with their fades.
    /// Sends one `EffectsChanged` if anything changed.
    fn change_effects(&mut self, start: &[u32], stop: &[u32], now: Instant, ev: &mut Vec<Event>) {
        let t = self.secs(now);
        let before = self.active_effects.clone();
        for id in stop {
            if start.contains(id) || !self.active_effects.contains(id) {
                continue;
            }
            let showing = self.effect_amount(*id, t);
            self.active_effects.retain(|x| x != id);
            self.effect_started.remove(id);
            if self.show.effects.iter().find(|e| e.id == *id).is_some_and(|e| e.fade_out_ms > 0) && showing > 0.0 {
                self.effect_stopping.push((*id, t, showing));
            }
        }
        for id in start {
            if self.active_effects.contains(id) || !self.show.effects.iter().any(|e| e.id == *id) {
                continue;
            }
            // Restarting while it fades out picks up from what's showing.
            let from = self.effect_stopping.iter().position(|s| s.0 == *id).map(|i| self.effect_stopping.remove(i).2).unwrap_or(0.0);
            let fade_in = self.show.effects.iter().find(|e| e.id == *id).map_or(0, |e| e.fade_in_ms) as f64 / 1000.0;
            self.effect_started.insert(*id, t - from as f64 * fade_in);
            self.active_effects.push(*id);
        }
        if before != self.active_effects {
            ev.push(self.effects_event());
        }
    }

    pub fn matching(&self) -> Option<&MatchState> {
        self.matching.as_ref()
    }

    /// Switch "match background" on (for the action's groups, else the show's choice) or off.
    /// Off takes the matched lights out of the programmer and fades back to the cue underneath.
    fn set_matching(&mut self, a: &MatchAction, now: Instant, ev: &mut Vec<Event>) {
        let fade = a.fade_ms.unwrap_or(self.show.match_background.fade_ms);
        if a.on {
            let (fixtures, unknown) = crate::lighting::matching::match_fixtures(&self.show, &a.groups);
            for u in unknown {
                ev.push(warn(format!("Match background: no group called '{u}'")));
            }
            if fixtures.is_empty() {
                ev.push(warn("Match background: no lights are set to follow the background"));
                return;
            }
            // Lights that were matching but aren't now go back to the cue.
            if let Some(old) = &self.matching {
                let dropped: Vec<u32> = old.fixtures.iter().copied().filter(|f| !fixtures.contains(f)).collect();
                self.release_from_programmer(&dropped, now, fade, ev);
            }
            let state = MatchState { fixtures, fade_ms: fade };
            if self.matching.as_ref() != Some(&state) {
                self.matching = Some(state.clone());
                ev.push(Event::MatchBackgroundChanged { state: Some(state) });
            }
        } else if let Some(old) = self.matching.take() {
            self.release_from_programmer(&old.fixtures, now, fade, ev);
            ev.push(Event::MatchBackgroundChanged { state: None });
        }
    }

    fn release_from_programmer(&mut self, fixtures: &[u32], now: Instant, fade_ms: u32, ev: &mut Vec<Event>) {
        let before = self.programmer.fixtures.len();
        self.programmer.fixtures.retain(|id, _| !fixtures.contains(id));
        if self.programmer.fixtures.len() != before {
            self.start_fade(now, fade_ms);
            ev.push(Event::ProgrammerChanged { look: self.programmer.clone() });
        }
    }

    fn effects_event(&self) -> Event {
        Event::EffectsChanged {
            active: self.active_effects.clone(),
            sizes: self.effect_sizes.iter().map(|(effect, size)| EffectSize { effect: *effect, size: *size }).collect(),
        }
    }

    /// How much of a running effect shows at `t`: its size × fade in (0..1).
    fn effect_amount(&self, id: u32, t: f64) -> f32 {
        let size = self.effect_sizes.get(&id).copied().unwrap_or(1.0);
        let fade_in = self.show.effects.iter().find(|e| e.id == id).map_or(0, |e| e.fade_in_ms) as f64 / 1000.0;
        let since = t - self.effect_started.get(&id).copied().unwrap_or(f64::MIN);
        let f = if fade_in <= 0.0 { 1.0 } else { (since / fade_in).clamp(0.0, 1.0) as f32 };
        size * f
    }

    /// A show-page button press (value 1) or fader move (0..1).
    fn trigger_item(&mut self, id: u32, value: f32, now: Instant, ev: &mut Vec<Event>) {
        let Some(item) = self.show.show_page.items.iter().find(|i| i.id == id).cloned() else {
            ev.push(warn(format!("No show-page item #{id}")));
            return;
        };
        match item.kind {
            ShowItemKind::Cue { cue } => {
                if self.active_cue == Some(cue) {
                    self.handle(Command::ReleaseCue, now).into_iter().for_each(|e| ev.push(e));
                } else {
                    self.go_cue(cue, now, ev);
                }
            }
            ShowItemKind::Effect { effect } => {
                let on = !self.active_effects.contains(&effect);
                self.set_effect(effect, on, now, ev);
            }
            ShowItemKind::GrandMaster => {
                self.grand_master = value.clamp(0.0, 1.0);
                ev.push(self.masters_changed());
            }
            ShowItemKind::GroupMaster { group } => {
                self.group_levels.insert(group, value.clamp(0.0, 1.0));
                ev.push(self.masters_changed());
            }
            ShowItemKind::Blackout => {
                self.blackout = !self.blackout;
                ev.push(Event::BlackoutChanged { on: self.blackout });
            }
            ShowItemKind::Release => {
                if self.active_cue.is_some() {
                    self.handle(Command::ReleaseCue, now).into_iter().for_each(|e| ev.push(e));
                }
                let all = self.active_effects.clone();
                self.change_effects(&[], &all, now, ev);
            }
            ShowItemKind::MatchBackground => {
                let a = MatchAction { on: self.matching.is_none(), ..Default::default() };
                self.set_matching(&a, now, ev);
            }
            ShowItemKind::CueListGo => self.handle(Command::CueListGo, now).into_iter().for_each(|e| ev.push(e)),
            ShowItemKind::CueListBack => self.handle(Command::CueListBack, now).into_iter().for_each(|e| ev.push(e)),
            ShowItemKind::TapTempo => self.handle(Command::TapTempo, now).into_iter().for_each(|e| ev.push(e)),
        }
    }

    /// Where the live slide is in the play order (first match), for next / previous.
    fn live_pos(&self, order: &[(u32, u32)]) -> Option<usize> {
        let ls = self.live_slide?;
        match self.live_pos {
            Some(i) if order.get(i) == Some(&ls) => Some(i),
            _ => Show::locate(order, ls, None),
        }
    }

    /// The live slide's next slide in the running order, and its place in its own song's order.
    pub fn live_place(&self) -> (Option<(u32, u32)>, Option<usize>) {
        let order = self.show.play_order();
        let Some(i) = self.live_pos(&order) else { return (None, None) };
        let pid = order[i].0;
        let first = (0..=i).rev().take_while(|&j| order[j].0 == pid).last().unwrap_or(i);
        (order.get(i + 1).copied(), Some(i - first))
    }

    /// The song MIDI section / slide-number triggers act on: the live one, else the first in the service.
    fn target_presentation(&self) -> Option<u32> {
        self.live_slide.map(|(p, _)| p).or_else(|| {
            self.show.running_order().into_iter().find(|p| p.kind != crate::presenter::PresentationKind::Header && !p.slides.is_empty()).map(|p| p.id)
        })
    }

    fn midi_action(&mut self, action: crate::show::MidiAction, number: Option<u32>, now: Instant, ev: &mut Vec<Event>) {
        use crate::show::MidiAction as A;
        let go = |e: &mut Self, ps: Option<(u32, u32)>, ev: &mut Vec<Event>, what: &str| match ps {
            Some((p, s)) => e.go_slide(p, s, now, ev),
            None => ev.push(warn(format!("MIDI: {what}"))),
        };
        match action {
            A::NextSlide | A::PreviousSlide => {
                let order = self.show.play_order();
                let target = match (self.live_pos(&order), &action) {
                    (Some(i), A::NextSlide) => order.get(i + 1).copied(),
                    (Some(i), _) => i.checked_sub(1).and_then(|j| order.get(j).copied()),
                    (None, _) => order.first().copied(),
                };
                go(self, target, ev, "no slide to go to");
            }
            A::GoGroup { group } => {
                let target = self.target_presentation().and_then(|pid| {
                    let p = self.show.presentation(pid)?;
                    let seq = self.show.sequence_of(pid);
                    seq.into_iter().find(|sid| p.slide(*sid).is_some_and(|s| s.label.eq_ignore_ascii_case(group.trim()))).map(|sid| (pid, sid))
                });
                go(self, target, ev, &format!("no “{group}” in the live song"));
            }
            A::GoSlideIndex { index } => {
                let n = number.unwrap_or(index).max(1);
                let target = self.target_presentation().and_then(|pid| self.show.sequence_of(pid).get(n as usize - 1).map(|sid| (pid, *sid)));
                go(self, target, ev, &format!("the live song has no slide {n}"));
            }
            A::GoServiceItem { index } => {
                let n = number.unwrap_or(index).max(1);
                let items: Vec<u32> = self
                    .show
                    .playlist
                    .iter()
                    .filter(|id| self.show.presentation(**id).is_some_and(|p| p.kind != crate::presenter::PresentationKind::Header))
                    .copied()
                    .collect();
                let target = items.get(n as usize - 1).and_then(|pid| self.show.sequence_of(*pid).first().map(|sid| (*pid, *sid)));
                go(self, target, ev, &format!("the service has no item {n}"));
            }
            A::GoSlide { presentation, slide } => self.go_slide(presentation, slide, now, ev),
            A::Trigger { trigger } => self.run_trigger(trigger, now, ev, 0),
        }
    }

    fn midi_input(&mut self, msg: MidiMessage, now: Instant, ev: &mut Vec<Event>) {
        ev.push(Event::MidiReceived { message: msg });
        let ctl: MidiControl = msg.control();
        let key = (ctl.kind as u8, ctl.channel, ctl.number);
        let value = msg.value();
        let before = self.midi_last.insert(key, value).unwrap_or(0.0);
        let items: Vec<(u32, bool)> = self.show.show_page.items.iter().filter(|i| i.midi == Some(ctl)).map(|i| (i.id, i.kind.is_fader())).collect();
        for (id, fader) in items {
            if fader {
                // Faders follow CCs; a pad mapped to a fader jumps it full / off.
                self.trigger_item(id, value, now, ev);
            } else {
                // Buttons fire on the press: note-on, or a CC crossing the middle upward.
                let pressed = match msg {
                    MidiMessage::NoteOn { .. } | MidiMessage::ProgramChange { .. } => true,
                    MidiMessage::NoteOff { .. } => false,
                    MidiMessage::ControlChange { .. } => before < 0.5 && value >= 0.5,
                };
                if pressed {
                    self.trigger_item(id, 1.0, now, ev);
                }
            }
        }
        // Presenter triggers (MultiTracks Playback / Loop Prime cues, controller pads).
        let pressed = match msg {
            MidiMessage::NoteOn { .. } | MidiMessage::ProgramChange { .. } => true,
            MidiMessage::NoteOff { .. } => false,
            MidiMessage::ControlChange { .. } => before < 0.5 && value >= 0.5,
        };
        if !pressed {
            return;
        }
        let hits: Vec<(crate::show::MidiAction, Option<u32>)> = self
            .show
            .midi_triggers
            .iter()
            .filter_map(|t| {
                let c = t.control?;
                if t.number_is_index {
                    // Program changes count from 1 in every app's display ("Program 1" is byte 0).
                    let n = ctl.number as u32 + u32::from(ctl.kind == crate::midi::MidiControlKind::Program);
                    (c.kind == ctl.kind && c.channel == ctl.channel).then(|| (t.action.clone(), Some(n)))
                } else {
                    (c == ctl).then(|| (t.action.clone(), None))
                }
            })
            .collect();
        for (action, number) in hits {
            self.midi_action(action, number, now, ev);
        }
    }

    pub fn active_cue(&self) -> Option<u32> {
        self.active_cue
    }

    pub fn live_slide(&self) -> Option<(u32, u32)> {
        self.live_slide
    }

    pub fn layers(&self) -> &Layers {
        &self.layers
    }

    fn media_ok(&self, id: Option<u32>, ev: &mut Vec<Event>) -> bool {
        match id {
            Some(id) if !self.show.media.iter().any(|m| m.id == id) => {
                ev.push(warn(format!("No media #{id} in the bin")));
                false
            }
            _ => true,
        }
    }

    pub fn last_output(&self) -> &DmxFrame {
        &self.last_output
    }

    pub fn handle(&mut self, cmd: Command, now: Instant) -> Vec<Event> {
        let mut ev = Vec::new();
        match cmd {
            Command::GoSlide { presentation, slide } => self.go_slide(presentation, slide, now, &mut ev),
            Command::ClearSlide => {
                self.live_slide = None;
                ev.push(Event::SlideCleared);
            }
            Command::SetStageMessage { text } => {
                self.layers.stage_message = text.map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
                ev.push(Event::LayersChanged { layers: self.layers.clone() });
            }
            Command::SetMedia { media } => {
                if self.media_ok(media, &mut ev) {
                    let changed = self.layers.media != media;
                    self.layers.media = media;
                    ev.push(Event::LayersChanged { layers: self.layers.clone() });
                    if changed {
                        self.media_triggers(media, now, &mut ev, 0);
                    }
                }
            }
            Command::PlayAudio { audio, looped } => {
                if self.media_ok(audio, &mut ev) {
                    self.layers.audio = audio;
                    self.layers.audio_loop = looped;
                    ev.push(Event::LayersChanged { layers: self.layers.clone() });
                }
            }
            Command::StartCountdown { label, seconds, show_on_audience } => {
                self.layers.countdown =
                    Some(Countdown { label, ends_at_unix_ms: unix_ms() + seconds as u64 * 1000, show_on_audience });
                ev.push(Event::LayersChanged { layers: self.layers.clone() });
            }
            Command::ClearCountdown => {
                self.layers.countdown = None;
                ev.push(Event::LayersChanged { layers: self.layers.clone() });
            }
            Command::ClearAll => self.run_trigger(SlideTrigger::Clear { layer: ClearLayer::All }, now, &mut ev, 0),
            Command::SetProp { prop, on } => self.run_trigger(SlideTrigger::Prop { prop, on }, now, &mut ev, 0),
            Command::ClearProps => self.run_trigger(SlideTrigger::Clear { layer: ClearLayer::Props }, now, &mut ev, 0),
            Command::RunMacro { id } => self.run_trigger(SlideTrigger::Macro { id }, now, &mut ev, 0),
            Command::GoCue { cue } => self.go_cue(cue, now, &mut ev),
            Command::ReleaseCue => {
                self.start_fade(now, 1000);
                self.playback.clear();
                self.active_cue = None;
                if self.cue_list_pos.take().is_some() {
                    ev.push(Event::CueListChanged { entry: None });
                }
                let mut stop = std::mem::take(&mut self.cue_effects);
                stop.append(&mut self.cue_list_effects);
                self.change_effects(&[], &stop, now, &mut ev);
                ev.push(Event::CueReleased);
            }
            Command::Blackout { on } => {
                self.start_fade(now, 0);
                self.blackout = on;
                ev.push(Event::BlackoutChanged { on });
            }
            Command::GrandMaster { level } => {
                self.grand_master = level.clamp(0.0, 1.0);
                ev.push(self.masters_changed());
            }
            Command::SetEffect { effect, on } => self.set_effect(effect, on, now, &mut ev),
            Command::SetEffectSize { effect, size } => {
                let size = if size.is_finite() { size.clamp(0.0, 1.0) } else { 1.0 };
                if size >= 1.0 {
                    self.effect_sizes.remove(&effect);
                } else {
                    self.effect_sizes.insert(effect, size);
                }
                ev.push(self.effects_event());
            }
            Command::CueListGo => {
                let i = self.cue_list_pos.map_or(0, |p| p + 1);
                self.go_cue_list(i, now, &mut ev);
            }
            Command::CueListBack => match self.cue_list_pos {
                Some(p) if p > 0 => self.go_cue_list(p - 1, now, &mut ev),
                _ => ev.push(warn("Already at the first cue")),
            },
            Command::CueListJump { entry } => match self.show.cue_list.iter().position(|e| e.id == entry) {
                Some(i) => self.go_cue_list(i, now, &mut ev),
                None => ev.push(warn(format!("No cue list entry #{entry}"))),
            },
            Command::GroupMaster { group, level } => {
                self.group_levels.insert(group, level.clamp(0.0, 1.0));
                ev.push(self.masters_changed());
            }
            Command::TriggerShowItem { item, value } => self.trigger_item(item, value, now, &mut ev),
            Command::MidiInput { message } => self.midi_input(message, now, &mut ev),
            Command::NextSlide => self.midi_action(crate::show::MidiAction::NextSlide, None, now, &mut ev),
            Command::PreviousSlide => self.midi_action(crate::show::MidiAction::PreviousSlide, None, now, &mut ev),
            Command::TapTempo => {
                let t = self.secs(now);
                self.tempo.tap(t);
                self.tempo_source = TempoSource::Tap;
                ev.push(self.tempo_event(now));
            }
            Command::SetBpm { bpm } => self.set_tempo(bpm, TempoSource::Manual, now, &mut ev),
            Command::ScaleBpm { factor } => {
                let bpm = self.tempo.bpm() * factor;
                self.set_tempo(bpm, TempoSource::Manual, now, &mut ev);
            }
            Command::MidiClock { start } => {
                if self.show.tempo.follow_midi_clock {
                    let t = self.secs(now);
                    if start {
                        self.tempo.midi_start(t);
                        self.tempo_source = TempoSource::MidiClock;
                        ev.push(self.tempo_event(now));
                    } else if self.tempo.midi_tick(t).is_some() {
                        self.tempo_source = TempoSource::MidiClock;
                        ev.push(self.tempo_event(now));
                    }
                }
            }
            Command::ClearProgrammer => {
                self.programmer.clear();
                ev.push(Event::ProgrammerChanged { look: self.programmer.clone() });
            }
            Command::ApplyText { text } => {
                let parsed = ai::parse(&self.show, &text);
                self.apply_intents(&parsed.intents, parsed.unknown, now, &mut ev);
            }
            Command::ApplyIntents { intents, unknown, source } => {
                if let Some(s) = source {
                    ev.push(info(format!("AI: {s}")));
                }
                self.apply_intents(&intents, unknown, now, &mut ev);
            }
            Command::SetFixtureState { fixtures, state } => {
                for id in fixtures {
                    let cur = self.programmer.fixtures.get(&id).cloned().unwrap_or_default();
                    self.programmer.fixtures.insert(id, cur.merged(&state));
                }
                ev.push(Event::ProgrammerChanged { look: self.programmer.clone() });
            }
            Command::MatchBackground { on, fade_ms, groups } => self.set_matching(&MatchAction { on, fade_ms, groups }, now, &mut ev),
            Command::MatchFrame { mut look, fade_ms } => {
                if let Some(m) = &self.matching {
                    look.fixtures.retain(|id, _| m.fixtures.contains(id));
                    if let Some(ms) = fade_ms {
                        self.start_fade(now, ms);
                    }
                    self.programmer = self.programmer.merged(&look);
                    ev.push(Event::ProgrammerChanged { look: self.programmer.clone() });
                }
            }
            Command::MergeProgrammer { look } => {
                self.programmer = self.programmer.merged(&look);
                ev.push(Event::ProgrammerChanged { look: self.programmer.clone() });
            }
            Command::RecordCue { name, fade_ms, group } => {
                let look = self.playback.merged(&self.programmer);
                if look.is_empty() {
                    ev.push(warn("Nothing to record — the programmer and playback are empty"));
                } else {
                    let id = self.show.next_cue_id();
                    // A cue is the look plus the effects that are running.
                    let effects = self.active_effects.clone();
                    self.show.cues.push(Cue { id, name: name.clone(), look: look.clone(), fade_ms, source_text: None, bpm: None, effects: effects.clone(), match_background: None, group });
                    self.cue_effects = effects;
                    self.programmer.clear();
                    self.playback = look;
                    self.active_cue = Some(id);
                    ev.push(Event::ShowChanged);
                    ev.push(Event::ProgrammerChanged { look: self.programmer.clone() });
                    ev.push(Event::CueFired { cue: id, name });
                }
            }
            Command::DeleteCue { cue } => {
                self.show.cues.retain(|c| c.id != cue);
                ev.push(Event::ShowChanged);
            }
            Command::AddSharedPresentation { package, base, file, replace } => {
                if package.format > crate::presenter::shared::FORMAT {
                    ev.push(warn(format!("“{}” was shared from a newer version of Production Control — update this computer", package.presentation.title)));
                } else {
                    crate::presenter::shared::merge(&mut self.show, &package, &base, &file, replace);
                    ev.push(Event::ShowChanged);
                }
            }
            Command::SetSharedLink { presentation, link } => {
                if let Some(p) = self.show.presentations.iter_mut().find(|p| p.id == presentation) {
                    if p.shared != link {
                        p.shared = link;
                        ev.push(Event::ShowChanged);
                    }
                }
            }
            Command::LoadCue { cue } => match self.show.cues.iter().find(|c| c.id == cue) {
                Some(c) => {
                    self.programmer = c.look.clone();
                    ev.push(Event::ProgrammerChanged { look: self.programmer.clone() });
                }
                None => ev.push(warn("That cue no longer exists")),
            },
            Command::UpdateCue { cue, mode } => {
                let programmer = std::mem::take(&mut self.programmer);
                match self.show.cues.iter_mut().find(|c| c.id == cue) {
                    Some(c) if !programmer.is_empty() || mode == crate::lighting::CueUpdate::Replace => {
                        c.look = match mode {
                            crate::lighting::CueUpdate::Merge => c.look.merged(&programmer),
                            crate::lighting::CueUpdate::Replace => programmer,
                        };
                        c.look.fixtures.retain(|_, s| !s.is_empty());
                        let (look, name) = (c.look.clone(), c.name.clone());
                        if self.active_cue == Some(cue) {
                            self.playback = look;
                        }
                        ev.push(Event::ShowChanged);
                        ev.push(info(format!("Updated cue “{name}”")));
                    }
                    Some(_) => {
                        self.programmer = programmer;
                        ev.push(warn("Nothing in the programmer to store"));
                    }
                    None => {
                        self.programmer = programmer;
                        ev.push(warn("That cue no longer exists"));
                    }
                }
                ev.push(Event::ProgrammerChanged { look: self.programmer.clone() });
            }
            Command::ReleaseFixtureParams { fixtures, params } => {
                for id in fixtures {
                    if let Some(st) = self.programmer.fixtures.get_mut(&id) {
                        st.release(&params);
                        if st.is_empty() {
                            self.programmer.fixtures.remove(&id);
                        }
                    }
                }
                ev.push(Event::ProgrammerChanged { look: self.programmer.clone() });
            }
            Command::RecordPosition { name, aliases } => {
                let values: Vec<PanTilt> = self
                    .programmer
                    .fixtures
                    .iter()
                    .filter_map(|(id, st)| match (st.pan, st.tilt) {
                        (Some(pan), Some(tilt)) => Some(PanTilt { fixture: *id, pan, tilt }),
                        _ => None,
                    })
                    .collect();
                if values.is_empty() {
                    ev.push(warn("Set pan/tilt on some movers in the programmer first"));
                } else {
                    let n = values.len();
                    if let Some(p) = self.show.positions.iter_mut().find(|p| p.name.eq_ignore_ascii_case(&name)) {
                        for v in values {
                            p.values.retain(|o| o.fixture != v.fixture);
                            p.values.push(v);
                        }
                        for a in aliases {
                            if !p.aliases.iter().any(|x| x.eq_ignore_ascii_case(&a)) {
                                p.aliases.push(a);
                            }
                        }
                    } else {
                        self.show.positions.push(PositionPreset { name: name.clone(), aliases, values });
                    }
                    ev.push(Event::ShowChanged);
                    ev.push(info(format!("Stored position '{name}' for {n} fixture(s)")));
                }
            }
            Command::MoveFixture { fixture, position, rotation } => {
                if let Some(f) = self.show.fixture_mut(fixture) {
                    f.position = position;
                    f.rotation = rotation;
                    ev.push(Event::ShowChanged);
                }
            }
            Command::Mixer { command } => ev.push(Event::MixerOut { command }),
            Command::ReplaceShow { mut show } => {
                show.upgrade();
                self.show = show;
                ev.push(Event::ShowChanged);
            }
            Command::LoadShow { show } => {
                // A new service file keeps the tempo running (it's live state, like the clock).
                let (tempo, source, epoch) = (self.tempo.clone(), self.tempo_source, self.epoch);
                *self = Engine::new(show);
                (self.tempo, self.tempo_source, self.epoch) = (tempo, source, epoch);
                for w in self.show.patch_warnings() {
                    ev.push(warn(w));
                }
                ev.push(Event::ShowChanged);
            }
        }
        ev
    }

    fn go_slide(&mut self, presentation: u32, slide: u32, now: Instant, ev: &mut Vec<Event>) {
        let Some(p) = self.show.presentation(presentation) else {
            ev.push(warn(format!("No presentation #{presentation}")));
            return;
        };
        let Some(s) = p.slide(slide) else {
            ev.push(warn(format!("No slide #{slide} in {}", p.title)));
            return;
        };
        let (title, label, text, triggers) = (p.title.clone(), s.label.clone(), s.text.clone(), s.triggers.clone());
        // A song's tempo applies when the song goes live (not on every slide, so a tap
        // mid-song sticks), unless "tap overrides song" is on and the tempo was tapped.
        let song_bpm = p.bpm;
        let new_song = self.live_slide.map(|(pid, _)| pid) != Some(presentation);
        // Which repeat: the next one after where we were, else the first.
        let order = self.show.play_order();
        let prev = self.live_slide.and_then(|_| self.live_pos(&order));
        self.live_pos = match prev {
            Some(i) if order.get(i) == Some(&(presentation, slide)) => Some(i), // the same slide again
            _ => Show::locate(&order, (presentation, slide), prev),
        };
        self.live_slide = Some((presentation, slide));
        if let Some(bpm) = song_bpm.filter(|_| new_song) {
            let tapped = matches!(self.tempo_source, TempoSource::Tap | TempoSource::MidiClock);
            if !(self.show.tempo.tap_overrides_song && tapped) {
                self.set_tempo(bpm, TempoSource::Song, now, ev);
            }
        }
        let (next, index) = self.live_place();
        ev.push(Event::SlideLive { presentation, slide, title, label, text, next, index });
        for t in triggers {
            self.run_trigger(t, now, ev, 0);
        }
    }

    /// One slide action / macro step. `depth` stops macros that call each other forever.
    /// A background just went on screen: run what's attached to it (its lighting cue…).
    fn media_triggers(&mut self, media: Option<u32>, now: Instant, ev: &mut Vec<Event>, depth: u8) {
        let Some(item) = media.and_then(|id| self.show.media.iter().find(|m| m.id == id)) else { return };
        if item.triggers.is_empty() {
            return;
        }
        if depth >= 4 {
            ev.push(warn(format!("“{}”: too many media / macro steps inside each other — stopped", item.name)));
            return;
        }
        for t in item.triggers.clone() {
            self.run_trigger(t, now, ev, depth + 1);
        }
    }

    fn run_trigger(&mut self, t: SlideTrigger, now: Instant, ev: &mut Vec<Event>, depth: u8) {
        let layers_before = self.layers.clone();
        match t {
            SlideTrigger::LightingCue { cue } => self.go_cue(cue, now, ev),
            SlideTrigger::LightingText { text } => {
                let parsed = ai::parse(&self.show, &text);
                let res = ai::resolve(&self.show, &parsed.intents, &self.playback);
                self.start_fade(now, 1000);
                self.playback = self.playback.merged(&res.look);
                for i in res.issues.iter().chain(parsed.unknown.iter()) {
                    ev.push(warn(format!("Slide lighting: {i}")));
                }
            }
            SlideTrigger::Blackout => {
                self.start_fade(now, 0);
                self.blackout = true;
                ev.push(Event::BlackoutChanged { on: true });
            }
            SlideTrigger::Mixer { command } => ev.push(Event::MixerOut { command }),
            SlideTrigger::Media { media } => {
                if self.media_ok(media, ev) {
                    let changed = self.layers.media != media;
                    self.layers.media = media;
                    if changed {
                        self.media_triggers(media, now, ev, depth);
                    }
                }
            }
            SlideTrigger::Effect { effect, on } => self.set_effect(effect, on, now, ev),
            SlideTrigger::MatchBackground { on, fade_ms, groups } => self.set_matching(&MatchAction { on, fade_ms, groups }, now, ev),
            SlideTrigger::Tempo { bpm } => self.set_tempo(bpm, TempoSource::Action, now, ev),
            SlideTrigger::Audio { audio, looped } => {
                if self.media_ok(audio, ev) {
                    self.layers.audio = audio;
                    self.layers.audio_loop = looped;
                }
            }
            SlideTrigger::Prop { prop, on } => {
                if !self.show.props.iter().any(|p| p.id == prop) {
                    ev.push(warn(format!("No prop #{prop}")));
                } else if on && !self.layers.props.contains(&prop) {
                    self.layers.props.push(prop);
                } else if !on {
                    self.layers.props.retain(|p| *p != prop);
                }
            }
            SlideTrigger::Macro { id } => {
                let Some(m) = self.show.macros.iter().find(|m| m.id == id).cloned() else {
                    ev.push(warn(format!("No macro #{id}")));
                    return;
                };
                if depth >= 4 {
                    ev.push(warn(format!("Macro “{}” calls too many other macros — stopped", m.name)));
                    return;
                }
                ev.push(info(format!("Macro: {}", m.name)));
                for a in m.actions {
                    self.run_trigger(a, now, ev, depth + 1);
                }
            }
            SlideTrigger::Clear { layer } => match layer {
                ClearLayer::All => {
                    if self.live_slide.take().is_some() {
                        ev.push(Event::SlideCleared);
                    }
                    // The stage message is for the band, not the room: Clear All leaves it.
                    self.layers = Layers { stage_message: self.layers.stage_message.take(), ..Layers::default() };
                }
                ClearLayer::Slide => {
                    self.live_slide = None;
                    ev.push(Event::SlideCleared);
                }
                ClearLayer::Media => self.layers.media = None,
                ClearLayer::Audio => self.layers.audio = None,
                ClearLayer::Props => self.layers.props.clear(),
                ClearLayer::Timer => self.layers.countdown = None,
                ClearLayer::Lights => {
                    self.start_fade(now, 1000);
                    self.playback.clear();
                    self.active_cue = None;
                    ev.push(Event::CueReleased);
                }
            },
        }
        // Macro steps (depth > 0) are announced once, by the call that started the macro.
        if depth == 0 && self.layers != layers_before {
            ev.push(Event::LayersChanged { layers: self.layers.clone() });
        }
    }

    fn go_cue(&mut self, cue: u32, now: Instant, ev: &mut Vec<Event>) {
        let Some(c) = self.show.cue(cue).cloned() else {
            ev.push(warn(format!("No lighting cue #{cue}")));
            return;
        };
        self.start_fade(now, c.fade_ms);
        self.playback = c.look;
        self.active_cue = Some(c.id);
        self.blackout = false;
        if let Some(bpm) = c.bpm {
            self.set_tempo(bpm, TempoSource::Cue, now, ev);
        }
        let stop = std::mem::replace(&mut self.cue_effects, c.effects.clone());
        self.change_effects(&c.effects, &stop, now, ev);
        if let Some(m) = &c.match_background {
            self.set_matching(m, now, ev);
        }
        if !self.programmer.is_empty() {
            self.programmer.clear();
            ev.push(Event::ProgrammerChanged { look: self.programmer.clone() });
        }
        ev.push(Event::CueFired { cue: c.id, name: c.name });
    }

    fn apply_intents(&mut self, intents: &[Intent], mut unknown: Vec<String>, now: Instant, ev: &mut Vec<Event>) {
        let base = self.playback.merged(&self.programmer);
        let res = ai::resolve(&self.show, intents, &base);
        self.programmer = self.programmer.merged(&res.look);
        ev.push(Event::ProgrammerChanged { look: self.programmer.clone() });
        // Effects: stop what was asked, then start the new ones (replacing earlier ones with the same
        // name, and any other running effect on the same lights and layer).
        let stop: Vec<u32> = self
            .active_effects
            .iter()
            .copied()
            .filter(|id| {
                res.stop_all
                    || self.show.effects.iter().find(|e| e.id == *id).is_some_and(|e| {
                        crate::lighting::effects::effect_fixtures(&self.show, e).iter().any(|f| res.stop_fixtures.contains(f))
                    })
            })
            .collect();
        self.change_effects(&[], &stop, now, ev);
        for mut fx in res.effects.clone() {
            let id = match self.show.effects.iter().find(|e| e.name == fx.name) {
                Some(old) => old.id,
                None => self.show.effects.iter().map(|e| e.id).max().unwrap_or(0) + 1,
            };
            fx.id = id;
            let lights = crate::lighting::effects::effect_fixtures(&self.show, &fx);
            let clash: Vec<u32> = self
                .active_effects
                .iter()
                .copied()
                .filter(|o| *o != id)
                .filter(|o| {
                    self.show.effects.iter().find(|e| e.id == *o).is_some_and(|e| {
                        e.layer == fx.layer && crate::lighting::effects::effect_fixtures(&self.show, e).iter().any(|f| lights.contains(f))
                    })
                })
                .collect();
            match self.show.effects.iter_mut().find(|e| e.id == id) {
                Some(old) => *old = fx,
                None => self.show.effects.push(fx),
            }
            self.change_effects(&[id], &clash, now, ev);
        }
        if !res.effects.is_empty() {
            ev.push(Event::ShowChanged);
        }
        if let Some(m) = &res.match_background {
            self.set_matching(m, now, ev);
        }
        unknown.dedup();
        ev.push(Event::SceneBuilt { applied: res.applied, issues: res.issues, unknown });
    }

    fn start_fade(&mut self, now: Instant, ms: u32) {
        self.fade = if ms == 0 {
            None
        } else {
            Some(Fade { from: self.last_output.clone(), start: now, duration: Duration::from_millis(ms as u64) })
        };
    }

    /// Render the current output. Call at the DMX refresh rate (~40 Hz).
    pub fn frame(&mut self, now: Instant) -> DmxFrame {
        let mut look = self.playback.merged(&self.programmer);
        let t = self.secs(now);
        // Effects fading out (underneath), then the running ones in the order they started.
        let show = &self.show;
        let fade_out = |id: u32| show.effects.iter().find(|e| e.id == id).map_or(0.0, |e| e.fade_out_ms as f64 / 1000.0);
        self.effect_stopping.retain(|(id, at, _)| t - at < fade_out(*id));
        let mut layers: Vec<(u32, f32)> = self
            .effect_stopping
            .iter()
            .map(|(id, at, from)| (*id, from * (1.0 - ((t - at) / fade_out(*id)) as f32).clamp(0.0, 1.0)))
            .collect();
        layers.extend(self.active_effects.iter().map(|id| (*id, self.effect_amount(*id, t))));
        for (id, amount) in layers {
            if let Some(e) = self.show.effects.iter().find(|e| e.id == id) {
                let cycles = crate::lighting::effects::cycles(e, &self.tempo, t);
                crate::lighting::effects::apply(&self.show, e, cycles, amount, &mut look);
            }
        }
        for (group, level) in &self.group_levels {
            if *level >= 1.0 {
                continue;
            }
            if let Some(g) = self.show.groups.iter().find(|g| &g.name == group) {
                for id in &g.fixtures {
                    if let Some(st) = look.fixtures.get_mut(id) {
                        st.intensity = st.intensity.map(|i| i * level);
                    }
                }
            }
        }
        let master = if self.blackout { 0.0 } else { self.grand_master };
        if master < 1.0 {
            for st in look.fixtures.values_mut() {
                st.intensity = st.intensity.map(|i| i * master);
            }
        }
        let target = render_look(&self.show, &look);
        // TODO: proper HTP/LTP and 16-bit-aware pan/tilt fades.
        let out = match &self.fade {
            Some(f) => {
                let t = now.saturating_duration_since(f.start).as_secs_f32() / f.duration.as_secs_f32();
                if t >= 1.0 {
                    self.fade = None;
                    target
                } else {
                    DmxFrame::lerp(&f.from, &target, t)
                }
            }
            None => target,
        };
        self.last_output = out.clone();
        out
    }
}

#[cfg(test)]
mod tests {
    use crate::midi::{MidiControl, MidiControlKind, MidiMessage};
    use crate::show::ShowItemKind;

    fn item_id(e: &super::Engine, f: impl Fn(&ShowItemKind) -> bool) -> u32 {
        e.show.show_page.items.iter().find(|i| f(&i.kind)).unwrap().id
    }

    #[test]
    fn show_page_buttons_and_faders() {
        let mut e = super::Engine::new(crate::demo::demo_show());
        let now = std::time::Instant::now();
        // Effect button toggles; the effect changes the output over time.
        let fx = item_id(&e, |k| matches!(k, ShowItemKind::Effect { effect: 1 }));
        e.handle(super::Command::TriggerShowItem { item: fx, value: 1.0 }, now);
        assert_eq!(e.active_effects(), &[1]);
        let a = e.frame(now);
        let b = e.frame(now + std::time::Duration::from_secs(1)); // half a bar at 120 BPM
        assert_ne!(a, b, "rainbow moves");
        // Cue button: go, press again = release.
        let cue = item_id(&e, |k| matches!(k, ShowItemKind::Cue { .. }));
        e.handle(super::Command::TriggerShowItem { item: cue, value: 1.0 }, now);
        assert!(e.active_cue().is_some());
        e.handle(super::Command::TriggerShowItem { item: cue, value: 1.0 }, now);
        assert!(e.active_cue().is_none());
        // Release stops effects.
        let rel = item_id(&e, |k| matches!(k, ShowItemKind::Release));
        e.handle(super::Command::TriggerShowItem { item: rel, value: 1.0 }, now);
        assert!(e.active_effects().is_empty());
        // Group fader dims only that group.
        let gm = item_id(&e, |k| matches!(k, ShowItemKind::GroupMaster { .. }));
        let ev = e.handle(super::Command::TriggerShowItem { item: gm, value: 0.25 }, now);
        assert!(ev.iter().any(|x| matches!(x, super::Event::MastersChanged { groups, .. } if groups[0].level == 0.25)));
    }

    #[test]
    fn cue_list_combines_scenes_and_steps() {
        use crate::show::CueListEntry;
        let mut show = crate::demo::demo_show();
        assert!(show.cues.len() >= 3 && !show.effects.is_empty());
        let (c1, c2, c3) = (show.cues[0].id, show.cues[1].id, show.cues[2].id);
        show.cue_list = vec![
            CueListEntry { id: 10, name: "Walk-in".into(), scenes: vec![c1], effects: vec![1], fade_ms: 3000, notes: "doors open".into() },
            CueListEntry { id: 11, name: "Song 1".into(), scenes: vec![c2, c3], effects: vec![], fade_ms: 0, notes: String::new() },
        ];
        let mut e = super::Engine::new(show);
        let now = std::time::Instant::now();
        let ev = e.handle(super::Command::CueListGo, now);
        assert!(ev.iter().any(|x| matches!(x, super::Event::CueListChanged { entry: Some(10) })));
        assert_eq!(e.cue_list_entry(), Some(10));
        assert_eq!(e.active_effects(), &[1], "the step's effect runs");
        e.handle(super::Command::CueListGo, now);
        assert_eq!(e.cue_list_entry(), Some(11));
        assert!(e.active_effects().is_empty(), "stopped when the next step doesn't have it");
        // Both scenes are in the look: every fixture either scene sets.
        let mut want: Vec<u32> = e.show.cues[1].look.fixtures.keys().chain(e.show.cues[2].look.fixtures.keys()).copied().collect();
        want.sort();
        want.dedup();
        assert_eq!(e.playback.fixtures.keys().copied().collect::<Vec<_>>(), want);
        // Scene 3 wins where both set a fixture.
        for (id, st) in &e.show.cues[2].look.fixtures {
            assert_eq!(e.playback.fixtures[id].merged(st), e.playback.fixtures[id]);
        }
        // Past the end: warning, stays put. Back / jump work.
        let ev = e.handle(super::Command::CueListGo, now);
        assert!(ev.iter().any(|x| matches!(x, super::Event::Log { .. })));
        assert_eq!(e.cue_list_entry(), Some(11));
        e.handle(super::Command::CueListBack, now);
        assert_eq!(e.cue_list_entry(), Some(10));
        e.handle(super::Command::CueListJump { entry: 11 }, now);
        assert_eq!(e.cue_list_entry(), Some(11));
        e.handle(super::Command::ReleaseCue, now);
        assert_eq!(e.cue_list_entry(), None);
    }

    #[test]
    fn media_brings_its_lighting_with_it() {
        use crate::presenter::{MediaItem, MediaKind, SlideTrigger};
        let mut show = crate::demo::demo_show();
        let loop_ = |id: u32, triggers: Vec<SlideTrigger>| MediaItem { id, name: format!("Loop {id}"), path: format!("/m/{id}.mp4"), kind: MediaKind::Video, analysis: None, triggers, settings: Default::default(), thumb: None };
        show.media.push(loop_(70, vec![SlideTrigger::LightingCue { cue: 2 }, SlideTrigger::Effect { effect: 1, on: true }]));
        show.media.push(loop_(71, vec![SlideTrigger::Media { media: Some(71) }])); // points at itself
        // A slide that brings media 70 up.
        let pid = show.presentations.iter().find(|p| p.slides.len() >= 2).unwrap().id;
        let sid = show.presentations.iter().find(|p| p.id == pid).unwrap().slides[1].id;
        show.presentations.iter_mut().find(|p| p.id == pid).unwrap().slides[1].triggers = vec![SlideTrigger::Media { media: Some(70) }];
        let mut e = super::Engine::new(show);
        let now = std::time::Instant::now();

        // From the bin.
        e.handle(super::Command::SetMedia { media: Some(70) }, now);
        assert_eq!(e.active_cue(), Some(2));
        assert_eq!(e.active_effects(), &[1]);
        // Clicking the same background again doesn't re-fire it.
        e.handle(super::Command::ReleaseCue, now);
        e.handle(super::Command::SetMedia { media: Some(70) }, now);
        assert_eq!(e.active_cue(), None);
        // From a slide's media cue.
        e.handle(super::Command::SetMedia { media: None }, now);
        e.handle(super::Command::GoSlide { presentation: pid, slide: sid }, now);
        assert_eq!(e.layers().media, Some(70));
        assert_eq!(e.active_cue(), Some(2));
        // A media item that points at itself doesn't loop forever.
        let ev = e.handle(super::Command::SetMedia { media: Some(71) }, now);
        assert_eq!(e.layers().media, Some(71));
        assert!(ev.len() < 20);
    }

    #[test]
    fn midi_triggers_drive_the_presenter() {
        use crate::show::{MidiAction, MidiTrigger};
        let mut show = crate::demo::demo_show();
        let song = show.presentations.iter().find(|p| p.kind == crate::presenter::PresentationKind::Song && p.slides.len() >= 2).unwrap().clone();
        let note = |n: u8| Some(MidiControl { kind: MidiControlKind::Note, channel: 1, number: n });
        let second_label = song.slides[1].label.clone();
        show.midi_triggers = vec![
            MidiTrigger { id: 1, name: "next".into(), control: note(60), number_is_index: false, action: MidiAction::NextSlide },
            MidiTrigger { id: 2, name: "section".into(), control: note(61), number_is_index: false, action: MidiAction::GoGroup { group: second_label.to_uppercase() } },
            MidiTrigger {
                id: 3,
                name: "song by program".into(),
                control: Some(MidiControl { kind: MidiControlKind::Program, channel: 16, number: 0 }),
                number_is_index: true,
                action: MidiAction::GoServiceItem { index: 1 },
            },
            MidiTrigger { id: 4, name: "lights".into(), control: note(62), number_is_index: false, action: MidiAction::Trigger { trigger: crate::presenter::SlideTrigger::LightingCue { cue: 1 } } },
        ];
        let items: Vec<u32> = show.playlist.iter().filter(|id| show.presentation(**id).is_some_and(|p| p.kind != crate::presenter::PresentationKind::Header)).copied().collect();
        let song_index = items.iter().position(|id| *id == song.id).unwrap() as u8; // program byte = index (shown as index+1)
        let mut e = super::Engine::new(show);
        let now = std::time::Instant::now();
        let on = |n: u8| super::Command::MidiInput { message: MidiMessage::NoteOn { channel: 1, note: n, velocity: 100 } };
        // Program change picks the song, section note jumps inside it, next note steps on.
        e.handle(super::Command::MidiInput { message: MidiMessage::ProgramChange { channel: 16, program: song_index } }, now);
        assert_eq!(e.live_slide(), Some((song.id, e.show.sequence_of(song.id)[0])));
        e.handle(on(61), now);
        assert_eq!(e.live_slide(), Some((song.id, song.slides[1].id)), "section by name, any case");
        let order = e.show.play_order();
        let at = super::Show::locate(&order, e.live_slide().unwrap(), None).unwrap();
        e.handle(on(60), now);
        assert_eq!(e.live_slide(), order.get(at + 1).copied());
        e.handle(on(62), now);
        assert_eq!(e.active_cue(), Some(1));
        // Note-offs and unknown notes do nothing.
        let before = e.live_slide();
        e.handle(super::Command::MidiInput { message: MidiMessage::NoteOff { channel: 1, note: 60 } }, now);
        e.handle(on(10), now);
        assert_eq!(e.live_slide(), before);
    }

    #[test]
    fn midi_learn_maps_pads_and_faders() {
        let mut show = crate::demo::demo_show();
        let pad = MidiControl { kind: MidiControlKind::Note, channel: 1, number: 36 };
        let knob = MidiControl { kind: MidiControlKind::Cc, channel: 1, number: 7 };
        let cc_btn = MidiControl { kind: MidiControlKind::Cc, channel: 1, number: 20 };
        for i in show.show_page.items.iter_mut() {
            match i.kind {
                ShowItemKind::Effect { effect: 2 } => i.midi = Some(pad),
                ShowItemKind::GrandMaster => i.midi = Some(knob),
                ShowItemKind::Blackout => i.midi = Some(cc_btn),
                _ => {}
            }
        }
        let mut e = super::Engine::new(show);
        let now = std::time::Instant::now();
        let ev = e.handle(super::Command::MidiInput { message: MidiMessage::NoteOn { channel: 1, note: 36, velocity: 90 } }, now);
        assert!(ev.iter().any(|x| matches!(x, super::Event::MidiReceived { .. })));
        assert_eq!(e.active_effects(), &[2]);
        e.handle(super::Command::MidiInput { message: MidiMessage::NoteOff { channel: 1, note: 36 } }, now);
        assert_eq!(e.active_effects(), &[2], "note-off doesn't toggle");
        e.handle(super::Command::MidiInput { message: MidiMessage::ControlChange { channel: 1, controller: 7, value: 0 } }, now);
        assert_eq!(e.grand_master(), 0.0);
        // A CC button fires once on the way up, not again while held.
        e.handle(super::Command::MidiInput { message: MidiMessage::ControlChange { channel: 1, controller: 20, value: 127 } }, now);
        e.handle(super::Command::MidiInput { message: MidiMessage::ControlChange { channel: 1, controller: 20, value: 120 } }, now);
        assert!(e.blackout());
        e.handle(super::Command::MidiInput { message: MidiMessage::ControlChange { channel: 1, controller: 20, value: 0 } }, now);
        e.handle(super::Command::MidiInput { message: MidiMessage::ControlChange { channel: 1, controller: 20, value: 127 } }, now);
        assert!(!e.blackout());
    }

    #[test]
    fn merge_programmer_sets_each_fixture_and_keeps_the_rest() {
        use crate::lighting::look::{FixtureState, Look};
        use crate::lighting::Rgb;
        let mut e = super::Engine::new(crate::demo::demo_show());
        let now = std::time::Instant::now();
        e.handle(super::Command::SetFixtureState { fixtures: vec![1], state: FixtureState { gobo: Some(2), ..Default::default() } }, now);
        let mut look = Look::default();
        look.fixtures.insert(1, FixtureState { color: Some(Rgb { r: 1.0, g: 0.5, b: 0.0 }), intensity: Some(0.8), ..Default::default() });
        look.fixtures.insert(2, FixtureState { color: Some(Rgb { r: 0.0, g: 0.0, b: 1.0 }), ..Default::default() });
        let ev = e.handle(super::Command::MergeProgrammer { look }, now);
        assert_eq!(ev.len(), 1);
        let p = &e.programmer.fixtures;
        assert_eq!(p[&1].gobo, Some(2));
        assert_eq!(p[&1].intensity, Some(0.8));
        assert_eq!(p[&2].color, Some(Rgb { r: 0.0, g: 0.0, b: 1.0 }));
    }

    #[test]
    fn macros_run_steps_and_props_toggle() {
        let mut e = super::Engine::new(crate::demo::demo_show());
        let now = std::time::Instant::now();
        e.handle(super::Command::GoSlide { presentation: 1, slide: 1 }, now);
        let ev = e.handle(super::Command::RunMacro { id: 1 }, now); // Walk-in: clear all, cue 1, logo, mixer
        assert_eq!(e.live_slide(), None);
        assert_eq!(e.active_cue(), Some(1));
        assert_eq!(e.layers().props, vec![1]);
        assert!(ev.iter().any(|x| matches!(x, super::Event::MixerOut { .. })));
        assert_eq!(ev.iter().filter(|x| matches!(x, super::Event::LayersChanged { .. })).count(), 1);
        e.handle(super::Command::SetProp { prop: 2, on: true }, now);
        assert_eq!(e.layers().props, vec![1, 2]);
        e.handle(super::Command::SetProp { prop: 1, on: false }, now);
        assert_eq!(e.layers().props, vec![2]);
        e.handle(super::Command::ClearAll, now);
        assert!(e.layers().props.is_empty());
    }

    #[test]
    fn macro_that_calls_itself_stops() {
        let mut show = crate::demo::demo_show();
        show.macros.push(crate::presenter::Macro { id: 9, name: "Loop".into(), color: "#fff".into(), actions: vec![crate::presenter::SlideTrigger::Macro { id: 9 }] });
        let mut e = super::Engine::new(show);
        let ev = e.handle(super::Command::RunMacro { id: 9 }, std::time::Instant::now());
        assert!(ev.iter().any(|x| matches!(x, super::Event::Log { message, .. } if message.contains("too many"))));
    }

    #[test]
    fn layers_set_and_clear_all() {
        let mut show = crate::demo::demo_show();
        show.media.push(crate::presenter::MediaItem {
            id: 7,
            name: "Loop".into(),
            path: "/x/loop.mp4".into(),
            kind: crate::presenter::MediaKind::Video,
            analysis: None,
            triggers: vec![],
            settings: Default::default(),
            thumb: None,
        });
        let mut e = super::Engine::new(show);
        let now = std::time::Instant::now();
        e.handle(super::Command::SetMedia { media: Some(7) }, now);
        assert_eq!(e.layers().media, Some(7));
        // Unknown media is refused with a warning, not applied.
        let ev = e.handle(super::Command::SetMedia { media: Some(99) }, now);
        assert_eq!(e.layers().media, Some(7));
        assert!(ev.iter().any(|x| matches!(x, super::Event::Log { .. })));
        e.handle(super::Command::StartCountdown { label: "Service".into(), seconds: 300, show_on_audience: true }, now);
        let c = e.layers().countdown.clone().unwrap();
        assert!(c.ends_at_unix_ms > super::unix_ms() + 299_000);
        e.handle(super::Command::GoSlide { presentation: 1, slide: 1 }, now);
        let ev = e.handle(super::Command::ClearAll, now);
        assert!(ev.iter().any(|x| matches!(x, super::Event::SlideCleared)));
        assert_eq!(e.layers(), &super::Layers::default());
        assert_eq!(e.live_slide(), None);
    }

    use super::*;
    use crate::demo::demo_show;

    #[test]
    fn slide_fires_cue_and_mixer() {
        let mut e = Engine::new(demo_show());
        let now = Instant::now();
        // Demo: presentation 1, slide 1 has a lighting cue + mixer scene trigger.
        let ev = e.handle(Command::GoSlide { presentation: 1, slide: 1 }, now);
        assert!(ev.iter().any(|x| matches!(x, Event::SlideLive { .. })));
        assert!(ev.iter().any(|x| matches!(x, Event::CueFired { .. })));
        assert!(ev.iter().any(|x| matches!(x, Event::MixerOut { .. })));
        // After the fade the walk-in cue is on stage.
        let f = e.frame(now + Duration::from_secs(10));
        assert!(f.universes[&1].iter().any(|v| *v > 0));
    }

    #[test]
    fn text_to_programmer_to_cue() {
        let mut e = Engine::new(demo_show());
        let now = Instant::now();
        let ev = e.handle(Command::ApplyText { text: "back wall blue, movers gobo 3 location centre stage".into() }, now);
        let built = ev.iter().find_map(|x| match x {
            Event::SceneBuilt { applied, issues, .. } => Some((applied.clone(), issues.clone())),
            _ => None,
        });
        let (applied, issues) = built.unwrap();
        assert_eq!(applied.len(), 2);
        assert!(issues.is_empty(), "{issues:?}");
        let n = e.show.cues.len();
        e.handle(Command::RecordCue { name: "Blue wash".into(), fade_ms: 2000, group: "Walk-in".into() }, now);
        assert_eq!(e.show.cues.len(), n + 1);
        assert_eq!(e.show.cues.last().unwrap().group, "Walk-in");
        assert!(e.programmer.is_empty());
    }

    #[test]
    fn edit_a_recorded_cue_merge_or_replace() {
        use crate::lighting::{CueUpdate, FixtureState};
        let mut e = Engine::new(demo_show());
        let now = Instant::now();
        let cue = e.show.cues[0].id;
        let before = e.show.cues[0].look.clone();
        let (a, b) = {
            let mut ids = before.fixtures.keys().copied();
            (ids.next().unwrap(), ids.next().unwrap())
        };
        // Load it: the programmer holds the cue's look.
        e.handle(Command::LoadCue { cue }, now);
        assert_eq!(e.programmer, before);
        // Change one light, add a zoom value, store as a merge.
        e.handle(Command::ClearProgrammer, now);
        let mut st = FixtureState { intensity: Some(0.25), ..Default::default() };
        st.params.insert("zoom".into(), 0.7);
        e.handle(Command::SetFixtureState { fixtures: vec![a], state: st }, now);
        let ev = e.handle(Command::UpdateCue { cue, mode: CueUpdate::Merge }, now);
        assert!(ev.iter().any(|x| matches!(x, Event::ShowChanged)));
        let c = e.show.cues.iter().find(|c| c.id == cue).unwrap();
        assert_eq!(c.look.fixtures[&a].intensity, Some(0.25));
        assert_eq!(c.look.fixtures[&a].params.get("zoom"), Some(&0.7));
        assert_eq!(c.look.fixtures[&a].color, before.fixtures[&a].color, "merge keeps the cue's colour");
        assert_eq!(c.look.fixtures[&b], before.fixtures[&b], "untouched lights stay");
        assert!(e.programmer.is_empty());
        // Replace: only what is in the programmer stays.
        e.handle(Command::SetFixtureState { fixtures: vec![b], state: FixtureState { intensity: Some(1.0), ..Default::default() } }, now);
        e.handle(Command::UpdateCue { cue, mode: CueUpdate::Replace }, now);
        let c = e.show.cues.iter().find(|c| c.id == cue).unwrap();
        assert_eq!(c.look.fixtures.len(), 1);
        assert_eq!(c.look.fixtures[&b].intensity, Some(1.0));
        // An empty merge changes nothing and says so.
        let ev = e.handle(Command::UpdateCue { cue, mode: CueUpdate::Merge }, now);
        assert!(!ev.iter().any(|x| matches!(x, Event::ShowChanged)));
    }

    #[test]
    fn release_takes_single_attributes_out_of_the_programmer() {
        use crate::lighting::FixtureState;
        let mut e = Engine::new(demo_show());
        let now = Instant::now();
        let id = e.show.fixtures[0].id;
        let mut st = FixtureState { intensity: Some(0.5), pan: Some(0.2), tilt: Some(0.3), ..Default::default() };
        st.params.insert("strobe".into(), 0.4);
        e.handle(Command::SetFixtureState { fixtures: vec![id], state: st }, now);
        e.handle(Command::ReleaseFixtureParams { fixtures: vec![id], params: vec!["position".into(), "strobe".into()] }, now);
        let s = &e.programmer.fixtures[&id];
        assert_eq!((s.intensity, s.pan, s.tilt), (Some(0.5), None, None));
        assert!(s.params.is_empty());
        e.handle(Command::ReleaseFixtureParams { fixtures: vec![id], params: vec!["intensity".into()] }, now);
        assert!(!e.programmer.fixtures.contains_key(&id), "an empty light leaves the programmer");
    }

    #[test]
    fn tempo_from_taps_songs_cues_and_actions() {
        use super::{Command, Event, TempoSource};
        use crate::presenter::SlideTrigger;
        let mut show = crate::demo::demo_show();
        let song = show.presentations.iter().find(|p| p.bpm.is_some() && !p.slides.is_empty()).unwrap();
        let (song_id, song_bpm, first, second) = (song.id, song.bpm.unwrap(), song.slides[0].id, song.slides[1].id);
        let other = show.presentations.iter().find(|p| p.id != song_id && !p.slides.is_empty()).unwrap();
        let (other_id, other_slide) = (other.id, other.slides[0].id);
        // (Its slide actions would fire a cue with its own tempo; keep this about songs.)
        show.presentations.iter_mut().filter(|p| p.id == other_id).for_each(|p| p.slides.iter_mut().for_each(|s| s.triggers.clear()));
        show.cues[0].bpm = Some(140.0);
        let cue = show.cues[0].id;
        show.effects.push(crate::lighting::effects::Effect { id: 9, ..Default::default() });
        let mut e = super::Engine::new(show);
        let t0 = std::time::Instant::now();
        let at = |ms: u64| t0 + std::time::Duration::from_millis(ms);
        let tempo = |ev: &[Event]| {
            ev.iter().find_map(|x| match x {
                Event::TempoChanged { bpm, source, .. } => Some((*bpm, *source)),
                _ => None,
            })
        };

        // Tap 100 BPM.
        for i in 0..4 {
            e.handle(Command::TapTempo, at(i * 600));
        }
        assert!((e.bpm() - 100.0).abs() < 0.1);
        // The song going live sets its BPM; the next slide of the same song doesn't re-set it.
        let ev = e.handle(Command::GoSlide { presentation: song_id, slide: first }, at(3000));
        assert_eq!(tempo(&ev), Some((song_bpm, TempoSource::Song)));
        e.handle(Command::TapTempo, at(4000));
        e.handle(Command::TapTempo, at(4500));
        let ev = e.handle(Command::GoSlide { presentation: song_id, slide: second }, at(5000));
        assert_eq!(tempo(&ev), None, "a tap mid-song sticks");
        assert!((e.bpm() - 120.0).abs() < 0.1);
        // "Tap overrides song": a tapped tempo survives the next song.
        e.show.tempo.tap_overrides_song = true;
        e.handle(Command::GoSlide { presentation: other_id, slide: other_slide }, at(6000));
        let ev = e.handle(Command::GoSlide { presentation: song_id, slide: first }, at(7000));
        assert_eq!(tempo(&ev), None);
        e.show.tempo.tap_overrides_song = false;
        // Cues, actions, the BPM field, ×2.
        let ev = e.handle(Command::GoCue { cue }, at(8000));
        assert_eq!(tempo(&ev), Some((140.0, TempoSource::Cue)));
        e.handle(Command::RunMacro { id: 0 }, at(8000)); // unknown macro: no tempo change
        assert_eq!(e.bpm(), 140.0);
        let mut ev = Vec::new();
        e.run_trigger(SlideTrigger::Tempo { bpm: 90.0 }, at(8100), &mut ev, 0);
        assert_eq!(tempo(&ev), Some((90.0, TempoSource::Action)));
        e.handle(Command::ScaleBpm { factor: 2.0 }, at(8200));
        assert_eq!(e.bpm(), 180.0);
        let ev = e.handle(Command::SetBpm { bpm: -3.0 }, at(8300));
        assert!(tempo(&ev).is_none() && e.bpm() == 180.0, "nonsense is refused");
        // MIDI clock only when switched on.
        let tick = 60.0 / 128.0 / 24.0;
        for i in 0..60 {
            e.handle(Command::MidiClock { start: false }, at(9000 + (i as f64 * tick * 1000.0) as u64));
        }
        assert_eq!(e.bpm(), 180.0);
        e.show.tempo.follow_midi_clock = true;
        for i in 0..60 {
            e.handle(Command::MidiClock { start: false }, t0 + std::time::Duration::from_secs_f64(20.0 + i as f64 * tick));
        }
        assert!((e.bpm() - 128.0).abs() <= 0.5, "{}", e.bpm());
        // The effect runs on the tempo: one bar at 128 BPM = 1.875 s.
        e.handle(Command::SetBpm { bpm: 120.0 }, at(30_000));
        e.handle(Command::SetEffect { effect: 9, on: true }, at(30_000));
        let a = e.frame(at(30_000));
        let b = e.frame(at(32_000)); // a whole bar later at 120
        assert_eq!(a, b);
        assert_ne!(a, e.frame(at(31_000)));
    }

    #[test]
    fn blackout_zeroes_intensity() {
        let mut e = Engine::new(demo_show());
        let now = Instant::now();
        e.handle(Command::ApplyText { text: "everything white at full".into() }, now);
        assert!(e.frame(now).universes[&1].iter().any(|v| *v > 0));
        e.handle(Command::Blackout { on: true }, now);
        let f = e.frame(now);
        let show = &e.show;
        for fx in &show.fixtures {
            let p = show.profile(&fx.profile_id).unwrap();
            if let Some(o) = p.offset(&crate::lighting::Attr::Dimmer) {
                assert_eq!(f.get(fx.universe, fx.address + o), 0);
            }
        }
    }

    #[test]
    fn effects_fade_size_and_follow_cues() {
        use crate::lighting::effects::Effect;
        use std::time::Duration;
        let mut show = crate::demo::demo_show();
        let wall = show.groups.iter().find(|g| g.name == "Back Wall").unwrap().fixtures.clone();
        // A steady effect (square, duty 1 = always "on") that forces the wall to full: easy to measure.
        show.effects = vec![Effect {
            id: 7,
            groups: vec!["Back Wall".into()],
            wave: crate::lighting::effects::Waveform::Square,
            duty: 1.0,
            intensity_mode: crate::lighting::effects::IntensityMode::Replace,
            fade_in_ms: 2000,
            fade_out_ms: 1000,
            ..Effect::default()
        }];
        show.cues[0].effects = vec![7];
        let mut e = super::Engine::new(show);
        let t0 = std::time::Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        let level = |e: &mut super::Engine, ms: u64| {
            let f = e.frame(at(ms));
            let fx = e.show.fixture(wall[0]).unwrap().clone();
            f.get(fx.universe, fx.address) // the curtain's dimmer channel
        };
        assert_eq!(level(&mut e, 0), 0, "dark to start");
        e.handle(super::Command::SetEffect { effect: 7, on: true }, at(0));
        let half = level(&mut e, 1000);
        assert!((120..=135).contains(&half), "halfway through a 2 s fade in: {half}");
        assert_eq!(level(&mut e, 2500), 255);
        // Size fader at 50 %.
        let ev = e.handle(super::Command::SetEffectSize { effect: 7, size: 0.5 }, at(2500));
        assert!(ev.iter().any(|x| matches!(x, super::Event::EffectsChanged { sizes, .. } if sizes.len() == 1)));
        assert!((120..=135).contains(&level(&mut e, 2600)));
        e.handle(super::Command::SetEffectSize { effect: 7, size: 1.0 }, at(2600));
        // Stop: fades out over 1 s, then it's gone.
        e.handle(super::Command::SetEffect { effect: 7, on: false }, at(3000));
        assert!(e.active_effects().is_empty());
        let mid = level(&mut e, 3500);
        assert!((120..=135).contains(&mid), "{mid}");
        assert_eq!(level(&mut e, 4100), 0);
        // A cue starts its effects; another cue or a release stops them.
        e.handle(super::Command::GoCue { cue: e.show.cues[0].id }, at(5000));
        assert_eq!(e.active_effects(), &[7]);
        e.handle(super::Command::GoCue { cue: e.show.cues[1].id }, at(6000));
        assert!(e.active_effects().is_empty(), "the next cue doesn't have it");
        e.handle(super::Command::GoCue { cue: e.show.cues[0].id }, at(7000));
        e.handle(super::Command::ReleaseCue, at(8000));
        assert!(e.active_effects().is_empty());
        // Recording a cue keeps the running effects with it.
        e.handle(super::Command::SetEffect { effect: 7, on: true }, at(9000));
        e.handle(super::Command::SetFixtureState { fixtures: vec![wall[0]], state: crate::lighting::FixtureState { intensity: Some(0.5), ..Default::default() } }, at(9000));
        e.handle(super::Command::RecordCue { name: "With fx".into(), fade_ms: 0, group: String::new() }, at(9000));
        assert_eq!(e.show.cues.last().unwrap().effects, vec![7]);
        // The scene builder starts effects by name and stops them again.
        let ev = e.handle(super::Command::ApplyText { text: "back wall rainbow chase".into() }, at(10_000));
        assert!(ev.iter().any(|x| matches!(x, super::Event::ShowChanged)));
        let fx = e.show.effects.iter().find(|x| x.name == "Back Wall · Rainbow chase").unwrap().id;
        assert!(e.active_effects().contains(&fx));
        assert!(e.active_effects().contains(&7), "an intensity effect keeps running beside a colour one");
        e.handle(super::Command::ApplyText { text: "back wall rainbow chase fast".into() }, at(11_000));
        assert_eq!(e.show.effects.iter().filter(|x| x.name == "Back Wall · Rainbow chase").count(), 1, "same name = replaced");
        e.handle(super::Command::ApplyText { text: "stop effects".into() }, at(12_000));
        assert!(e.active_effects().is_empty());
    }

    #[test]
    fn match_background_on_off_from_everywhere() {
        use crate::lighting::matching::MatchAction;
        use crate::lighting::FixtureState;
        use crate::presenter::SlideTrigger;
        let mut show = crate::demo::demo_show();
        let wall = show.groups.iter().find(|g| g.name == "Back Wall").unwrap().fixtures.clone();
        let front = show.groups.iter().find(|g| g.name == "Front Wash").unwrap().fixtures.clone();
        show.cues[1].match_background = Some(MatchAction { on: true, fade_ms: Some(500), groups: vec!["Back Wall".into()] });
        let mut e = super::Engine::new(show);
        let now = std::time::Instant::now();
        let state = |ev: &[super::Event]| {
            ev.iter().find_map(|x| match x {
                super::Event::MatchBackgroundChanged { state } => Some(state.clone()),
                _ => None,
            })
        };
        // A frame while off does nothing (a late frame can't refill the programmer).
        let mut look = Look::default();
        for id in wall.iter().chain(&front) {
            look.fixtures.insert(*id, FixtureState { intensity: Some(1.0), ..Default::default() });
        }
        assert!(e.handle(super::Command::MatchFrame { look: look.clone(), fade_ms: None }, now).is_empty());
        // On (show's choice): the front wash isn't included, and its frame values are dropped.
        let ev = e.handle(super::Command::MatchBackground { on: true, fade_ms: None, groups: vec![] }, now);
        let st = state(&ev).unwrap().unwrap();
        assert_eq!(st.fade_ms, 1500);
        assert!(wall.iter().all(|f| st.fixtures.contains(f)) && !front.iter().any(|f| st.fixtures.contains(f)));
        e.handle(super::Command::MatchFrame { look: look.clone(), fade_ms: Some(1500) }, now);
        assert!(e.programmer.fixtures.contains_key(&wall[0]) && !e.programmer.fixtures.contains_key(&front[0]));
        // Off: matched lights leave the programmer (and fade back to the cue).
        let ev = e.handle(super::Command::MatchBackground { on: false, fade_ms: Some(0), groups: vec![] }, now);
        assert_eq!(state(&ev), Some(None));
        assert!(e.programmer.is_empty());
        assert!(e.matching().is_none());
        // A slide action with a target override.
        e.run_trigger(SlideTrigger::MatchBackground { on: true, fade_ms: Some(3000), groups: vec!["Front Wash".into()] }, now, &mut vec![], 0);
        assert_eq!(e.matching().unwrap().fixtures, front);
        assert_eq!(e.matching().unwrap().fade_ms, 3000);
        // A cue option switches to just the back wall.
        e.handle(super::Command::GoCue { cue: e.show.cues[1].id }, now);
        assert_eq!(e.matching().unwrap().fixtures, wall);
        // Show page button toggles; the scene builder can switch it too.
        let item = e.show.show_page.items.iter().find(|i| matches!(i.kind, ShowItemKind::MatchBackground)).unwrap().id;
        e.handle(super::Command::TriggerShowItem { item, value: 1.0 }, now);
        assert!(e.matching().is_none());
        e.handle(super::Command::ApplyText { text: "back wall match background".into() }, now);
        assert_eq!(e.matching().unwrap().fixtures, wall);
        e.handle(super::Command::ApplyText { text: "stop matching".into() }, now);
        assert!(e.matching().is_none());
    }

    #[test]
    fn next_and_previous_slide_follow_the_running_order() {
        let show = crate::demo::demo_show();
        let order = show.play_order();
        let mut e = super::Engine::new(show);
        let now = std::time::Instant::now();
        e.handle(super::Command::NextSlide, now);
        assert_eq!(e.live_slide(), Some(order[0]), "nothing live: starts at the top");
        e.handle(super::Command::NextSlide, now);
        assert_eq!(e.live_slide(), Some(order[1]));
        e.handle(super::Command::PreviousSlide, now);
        assert_eq!(e.live_slide(), Some(order[0]));
    }

    #[test]
    fn next_slide_follows_the_arrangement_and_repeats() {
        let mut show = crate::demo::demo_show();
        let grace = show.presentations.iter_mut().find(|p| p.id == 2).unwrap();
        grace.arrangement = Some("Sunday".into()); // Verse 1, Verse 2, Verse 1
        let v1 = grace.slides.iter().find(|s| s.label == "Verse 1").unwrap().id;
        let v2 = grace.slides.iter().find(|s| s.label == "Verse 2").unwrap().id;
        let order = show.play_order();
        let mut e = super::Engine::new(show);
        let now = std::time::Instant::now();
        let live = |ev: Vec<super::Event>| {
            ev.into_iter()
                .find_map(|x| match x {
                    super::Event::SlideLive { next, index, .. } => Some((next, index)),
                    _ => None,
                })
                .unwrap()
        };
        assert_eq!(live(e.handle(super::Command::GoSlide { presentation: 2, slide: v1 }, now)), (Some((2, v2)), Some(0)));
        assert_eq!(live(e.handle(super::Command::GoSlide { presentation: 2, slide: v2 }, now)), (Some((2, v1)), Some(1)));
        // Verse 1 again: the second time, so NEXT is whatever follows the song.
        let after = order.iter().rposition(|x| *x == (2, v1)).and_then(|i| order.get(i + 1).copied());
        assert_eq!(live(e.handle(super::Command::GoSlide { presentation: 2, slide: v1 }, now)), (after, Some(2)));
        // MIDI-style "next" goes on from the second Verse 1, not back to Verse 2.
        e.handle(super::Command::NextSlide, now);
        assert_eq!(e.live_slide(), after);
    }

    #[test]
    fn stage_message_survives_clear_all() {
        let mut e = super::Engine::new(crate::demo::demo_show());
        let now = std::time::Instant::now();
        e.handle(super::Command::SetStageMessage { text: Some("  2 minutes ".into()) }, now);
        assert_eq!(e.layers().stage_message.as_deref(), Some("2 minutes"));
        e.handle(super::Command::ClearAll, now);
        assert_eq!(e.layers().stage_message.as_deref(), Some("2 minutes"));
        e.handle(super::Command::SetStageMessage { text: Some("".into()) }, now);
        assert_eq!(e.layers().stage_message, None);
    }
}
