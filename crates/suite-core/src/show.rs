//! The show file: everything all four modules share, saved as one JSON file.

use crate::dmx::DmxOutput;
use crate::lighting::{Cue, Fixture, FixtureProfile, Group, PositionPreset};
use crate::mixer::MixerConfig;
use crate::presenter::{Macro, MediaItem, MediaPlaylist, Presentation, Prop, Theme};

/// Something on stage that light lands on: walls, drapes, risers.
/// Drawn by the Visualizer and the Lighting stage plan; no DMX.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct Scenery {
    pub id: u32,
    pub name: String,
    pub kind: SceneryKind,
    /// Centre of the bottom face, metres (x across, y up, z toward audience).
    pub position: [f32; 3],
    /// Width, height, thickness in metres.
    pub size: [f32; 3],
    /// Degrees.
    pub rotation: [f32; 3],
    /// CSS colour of the surface.
    pub color: String,
    /// `Model` only: absolute path of an imported 3D file (.stl .obj .dae .glb/.gltf, e.g. from SketchUp).
    pub model_path: String,
    /// `Model` only: units the file was saved in: "m", "cm", "mm", "in", "ft".
    pub model_unit: String,
    /// `Model` only: the file is Z-up (SketchUp, most CAD) rather than Y-up.
    pub model_z_up: bool,
}

impl Default for Scenery {
    fn default() -> Self {
        Scenery {
            id: 0,
            name: "Wall".into(),
            kind: SceneryKind::Wall,
            position: [0.0, 0.0, 0.0],
            size: [4.0, 3.0, 0.1],
            rotation: [0.0, 0.0, 0.0],
            color: "#b9b4aa".into(),
            model_path: String::new(),
            model_unit: "m".into(),
            model_z_up: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
pub enum SceneryKind {
    #[default]
    Wall,
    /// Soft fabric: drawn with folds.
    Drape,
    /// Platform / box.
    Riser,
    /// Stage decking with a skirt.
    StageDeck,
    /// Box truss; `size[0]` is the length.
    Truss,
    /// LED wall / projection screen showing the Presenter's audience output.
    Screen,
    Person,
    DrumKit,
    Keyboard,
    Guitarist,
    MicStand,
    Speaker,
    Wedge,
    /// Imported 3D model (set, venue, truss rig…).
    Model,
}

/// Room look in the Visualizer, saved with the show.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct VisualizerSettings {
    /// 0 = clean air (beams invisible), 1 = thick haze.
    pub haze: f32,
    /// 0 = black room, 1 = house lights up.
    pub ambient: f32,
}

impl Default for VisualizerSettings {
    fn default() -> Self {
        VisualizerSettings { haze: 0.35, ambient: 0.15 }
    }
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct StageConfig {
    /// Metres.
    pub width: f32,
    pub depth: f32,
    pub trim_height: f32,
}

impl Default for StageConfig {
    fn default() -> Self {
        Self { width: 12.0, depth: 8.0, trim_height: 6.0 }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct Show {
    pub name: String,
    pub stage: StageConfig,
    // Lighting
    pub profiles: Vec<FixtureProfile>,
    pub fixtures: Vec<Fixture>,
    pub groups: Vec<Group>,
    pub positions: Vec<PositionPreset>,
    pub cues: Vec<Cue>,
    pub dmx_outputs: Vec<DmxOutput>,
    // Presenter
    pub presentations: Vec<Presentation>,
    pub playlist: Vec<u32>,
    pub themes: Vec<Theme>,
    pub media: Vec<MediaItem>,
    pub media_playlists: Vec<MediaPlaylist>,
    pub props: Vec<Prop>,
    pub macros: Vec<Macro>,
    // Visualizer
    pub scenery: Vec<Scenery>,
    pub visualizer: VisualizerSettings,
    // Audio
    pub mixer: Option<MixerConfig>,
    // Lighting show mode
    pub effects: Vec<crate::lighting::effects::Effect>,
    /// Effect presets the owner saved (alongside the built-in ones).
    pub effect_presets: Vec<crate::lighting::effects::Effect>,
    /// Which lights follow "match background", and its fade.
    pub match_background: crate::lighting::matching::MatchSettings,
    pub show_page: ShowPage,
    // Presenter: Lyric Follow (listen to the singer, advance slides)
    pub lyric_follow: crate::presenter::follow::FollowSettings,
    /// Libraries the operator made (kept even while empty). "Default", "Songs" and "Scripture" always exist.
    pub libraries: Vec<String>,
    /// CCLI licence number and where the song copyright notice is shown.
    pub ccli: CcliSettings,
    /// MIDI from a playback app (MultiTracks Playback, Loop Community Prime) or a controller → Presenter.
    pub midi_triggers: Vec<MidiTrigger>,
    /// Lighting › Show: the running order of lighting cues (GO / Back).
    pub cue_list: Vec<CueListEntry>,
    /// Presenter outputs (projector, TV, stage display, stream), each with its own theme.
    /// Empty in old show files: the app uses `ScreenOutput::defaults()`.
    pub screens: Vec<ScreenOutput>,
    /// Tap tempo / song BPM behaviour.
    pub tempo: TempoSettings,
    /// Stage display layouts (Presenter › Stage). Empty = the built-in `presenter::stage::default_layout`.
    pub stage_layouts: Vec<crate::presenter::stage::StageLayout>,
}

/// How the master tempo is driven (the tempo itself is live state in the engine).
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct TempoSettings {
    /// Once you tap, songs going live don't change the tempo.
    pub tap_overrides_song: bool,
    /// Keyboard key for TAP ("t"); empty = no key.
    pub tap_key: String,
    /// Follow MIDI clock from a playback app / drum machine on a connected MIDI input.
    pub follow_midi_clock: bool,
}

impl Default for TempoSettings {
    fn default() -> Self {
        Self { tap_overrides_song: false, tap_key: "t".into(), follow_midi_clock: false }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
pub enum ScreenKind {
    /// Slides as the congregation sees them.
    #[default]
    Audience,
    /// Confidence monitor: current + next slide, clock, timers.
    Stage,
    /// For a livestream: lower-third text over a see-through background.
    Stream,
}

/// One output screen. Which display it opens on is chosen per computer (app settings).
#[derive(Debug, Clone, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct ScreenOutput {
    pub id: u32,
    pub name: String,
    pub kind: ScreenKind,
    /// Theme name used on this screen instead of each presentation's own ("" = the presentation's).
    pub theme: String,
    /// Stage screens: which of `Show::stage_layouts` to show (None = the first, or the built-in one).
    pub stage_layout: Option<u32>,
}

impl ScreenOutput {
    pub fn defaults() -> Vec<ScreenOutput> {
        vec![
            ScreenOutput { id: 1, name: "Audience".into(), kind: ScreenKind::Audience, theme: String::new(), stage_layout: None },
            ScreenOutput { id: 2, name: "Stage".into(), kind: ScreenKind::Stage, theme: String::new(), stage_layout: None },
            ScreenOutput { id: 3, name: "Stream".into(), kind: ScreenKind::Stream, theme: String::new(), stage_layout: None },
        ]
    }
}

/// One step of the lighting cue list: several programmed scenes (and effects) at once.
#[derive(Debug, Clone, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct CueListEntry {
    pub id: u32,
    pub name: String,
    /// Recorded scenes (lighting cues) combined in this order — later ones win where they overlap.
    pub scenes: Vec<u32>,
    /// Effects running during this cue (others started by the cue list stop).
    pub effects: Vec<u32>,
    /// Fade into this cue, ms.
    pub fade_ms: u32,
    pub notes: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
pub enum CcliFooter {
    /// On the first slide of each song (as it is played).
    First,
    /// On the last slide of each song.
    Last,
    /// On every slide.
    All,
    /// Not shown (the default for new shows — turned on in Presenter › © CCLI).
    #[default]
    Off,
}

#[derive(Debug, Clone, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct CcliSettings {
    /// The church's CCLI Copyright licence number (shown in the notice on the room's screens).
    pub license: String,
    /// CCLI Streaming licence number (shown in the notice on the stream output; empty = use `license`).
    pub streaming_license: String,
    /// Where the notice goes on audience screens.
    pub footer: CcliFooter,
    /// Where the notice goes on the stream output.
    pub stream_footer: CcliFooter,
}

/// What a MIDI trigger does in the Presenter.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(tag = "type", rename_all = "snake_case"))]
pub enum MidiAction {
    NextSlide,
    PreviousSlide,
    /// First slide of this group ("Chorus") in the song that's live (or the first song, if none is).
    GoGroup { group: String },
    /// Slide number `index` (1-based, in arrangement order) of the live song — like ProPresenter's note numbers.
    GoSlideIndex { index: u32 },
    /// Start item `index` (1-based) of the service, skipping section headers.
    GoServiceItem { index: u32 },
    GoSlide { presentation: u32, slide: u32 },
    /// Anything a slide can do: lighting cue, mixer scene, media, macro, clear…
    Trigger { trigger: crate::presenter::SlideTrigger },
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct MidiTrigger {
    pub id: u32,
    #[cfg_attr(feature = "serde", serde(default))]
    pub name: String,
    /// The note / CC / program it answers to (`None` = not learned yet).
    #[cfg_attr(feature = "serde", serde(default))]
    pub control: Option<crate::midi::MidiControl>,
    /// Use the note number / program number as the slide or service item number
    /// (one trigger for "note 1 = slide 1, note 2 = slide 2 …"). Any number on that channel matches.
    #[cfg_attr(feature = "serde", serde(default))]
    pub number_is_index: bool,
    pub action: MidiAction,
}

/// What a show-page button or fader does.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(tag = "type", rename_all = "snake_case"))]
pub enum ShowItemKind {
    /// Button: go to this cue (press again to release it).
    Cue { cue: u32 },
    /// Button: start / stop an effect.
    Effect { effect: u32 },
    /// Fader: grand master.
    GrandMaster,
    /// Fader: brightness of one group.
    GroupMaster { group: String },
    /// Button: blackout on / off.
    Blackout,
    /// Button: release the cue and stop every effect.
    Release,
    /// Button: lights follow the screen background (runs in the app window).
    MatchBackground,
    /// Button: next cue in the cue list.
    CueListGo,
    /// Button: previous cue in the cue list.
    CueListBack,
    /// Button: tap tempo (MIDI-learn it to a pad or footswitch).
    TapTempo,
}

impl ShowItemKind {
    pub fn is_fader(&self) -> bool {
        matches!(self, ShowItemKind::GrandMaster | ShowItemKind::GroupMaster { .. })
    }
}

/// One button or fader on Lighting's show page, in the order the operator arranged them.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ShowItem {
    pub id: u32,
    pub kind: ShowItemKind,
    /// Shown on the button; empty = the cue / effect / group name.
    #[cfg_attr(feature = "serde", serde(default))]
    pub label: String,
    /// CSS colour of the button; empty = default.
    #[cfg_attr(feature = "serde", serde(default))]
    pub color: String,
    /// The controller button / fader that triggers it ("MIDI learn").
    #[cfg_attr(feature = "serde", serde(default))]
    pub midi: Option<crate::midi::MidiControl>,
}

#[derive(Debug, Clone, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct ShowPage {
    pub items: Vec<ShowItem>,
}

impl ShowPage {
    /// A starting layout: every cue and effect, blackout / release / match background, then faders.
    pub fn generate(show: &Show) -> ShowPage {
        let mut kinds: Vec<ShowItemKind> = show.cues.iter().map(|c| ShowItemKind::Cue { cue: c.id }).collect();
        kinds.extend(show.effects.iter().map(|e| ShowItemKind::Effect { effect: e.id }));
        kinds.extend([ShowItemKind::TapTempo, ShowItemKind::MatchBackground, ShowItemKind::Blackout, ShowItemKind::Release, ShowItemKind::GrandMaster]);
        kinds.extend(show.groups.iter().map(|g| ShowItemKind::GroupMaster { group: g.name.clone() }));
        ShowPage {
            items: kinds
                .into_iter()
                .enumerate()
                .map(|(i, kind)| ShowItem { id: i as u32 + 1, kind, label: String::new(), color: String::new(), midi: None })
                .collect(),
        }
    }
}

impl Show {
    /// Bring data from older show files up to date (e.g. pre-v0.19 effects). Safe to call again.
    pub fn upgrade(&mut self) {
        self.effects.iter_mut().chain(self.effect_presets.iter_mut()).for_each(|e| e.upgrade());
    }

    pub fn profile(&self, id: &str) -> Option<&FixtureProfile> {
        self.profiles.iter().find(|p| p.id == id)
    }

    pub fn fixture(&self, id: u32) -> Option<&Fixture> {
        self.fixtures.iter().find(|f| f.id == id)
    }

    pub fn fixture_mut(&mut self, id: u32) -> Option<&mut Fixture> {
        self.fixtures.iter_mut().find(|f| f.id == id)
    }

    pub fn fixture_profile(&self, id: u32) -> Option<&FixtureProfile> {
        self.fixture(id).and_then(|f| self.profile(&f.profile_id))
    }

    pub fn cue(&self, id: u32) -> Option<&Cue> {
        self.cues.iter().find(|c| c.id == id)
    }

    /// Presentations in running order: the service playlist first, then the rest.
    pub fn running_order(&self) -> Vec<&crate::presenter::Presentation> {
        let mut v: Vec<&crate::presenter::Presentation> = self.playlist.iter().filter_map(|id| self.presentation(*id)).collect();
        v.extend(self.presentations.iter().filter(|p| !self.playlist.contains(&p.id)));
        v
    }

    /// Every slide in the order it will be played: running order, each song in its chosen
    /// arrangement (a repeated chorus appears again). Same order as the → key in the Presenter
    /// (`presenter/groups.ts` `sequence`).
    pub fn play_order(&self) -> Vec<(u32, u32)> {
        let mut out = Vec::new();
        for p in self.running_order() {
            let arr = p.arrangement.as_ref().and_then(|n| p.arrangements.iter().find(|a| &a.name == n));
            match arr {
                Some(a) => {
                    for g in &a.sequence {
                        out.extend(p.slides.iter().filter(|s| &s.label == g).map(|s| (p.id, s.id)));
                    }
                }
                None => out.extend(p.slides.iter().map(|s| (p.id, s.id))),
            }
        }
        out
    }

    /// Where `slide` is in `order`. A repeated slide (chorus) is ambiguous, so `after` (the
    /// position we were at) picks the next occurrence going forward.
    pub fn locate(order: &[(u32, u32)], slide: (u32, u32), after: Option<usize>) -> Option<usize> {
        if let Some(a) = after {
            if let Some(i) = order.iter().skip(a + 1).position(|x| *x == slide) {
                return Some(a + 1 + i);
            }
        }
        order.iter().position(|x| *x == slide)
    }

    /// Slides of one presentation in arrangement order.
    pub fn sequence_of(&self, presentation: u32) -> Vec<u32> {
        let Some(p) = self.presentation(presentation) else { return vec![] };
        match p.arrangement.as_ref().and_then(|n| p.arrangements.iter().find(|a| &a.name == n)) {
            Some(a) => a.sequence.iter().flat_map(|g| p.slides.iter().filter(move |s| &s.label == g).map(|s| s.id)).collect(),
            None => p.slides.iter().map(|s| s.id).collect(),
        }
    }

    pub fn slide_text(&self, presentation: u32, slide: u32) -> Option<&str> {
        self.presentation(presentation)?.slide(slide).map(|s| s.text.as_str())
    }

    pub fn presentation(&self, id: u32) -> Option<&crate::presenter::Presentation> {
        self.presentations.iter().find(|p| p.id == id)
    }

    pub fn next_cue_id(&self) -> u32 {
        self.cues.iter().map(|c| c.id).max().unwrap_or(0) + 1
    }

    /// The theme a presentation uses (falls back to the first theme, then the built-in default).
    pub fn theme_for(&self, presentation: &Presentation) -> Theme {
        self.themes
            .iter()
            .find(|t| t.name == presentation.theme)
            .or(self.themes.first())
            .cloned()
            .unwrap_or_default()
    }

    pub fn next_presentation_id(&self) -> u32 {
        self.presentations.iter().map(|p| p.id).max().unwrap_or(0) + 1
    }

    /// Patch sanity check: overlapping addresses and unknown profiles.
    pub fn patch_warnings(&self) -> Vec<String> {
        let mut warnings = Vec::new();
        let mut used: std::collections::BTreeMap<(u16, u16), u32> = Default::default();
        for f in &self.fixtures {
            let Some(p) = self.profile(&f.profile_id) else {
                warnings.push(format!("{}: unknown profile '{}'", f.name, f.profile_id));
                continue;
            };
            if p.needs_verification {
                warnings.push(format!(
                    "{}: profile {} {} ({}) is unverified — check the channel map against the manual",
                    f.name, p.manufacturer, p.model, p.mode
                ));
            }
            for ch in 0..p.footprint() {
                let addr = f.address + ch;
                if addr > 512 {
                    warnings.push(format!("{}: runs past channel 512", f.name));
                    break;
                }
                if let Some(other) = used.insert((f.universe, addr), f.id) {
                    if other != f.id {
                        warnings.push(format!("{}: overlaps fixture #{} at {}.{}", f.name, other, f.universe, addr));
                        break;
                    }
                }
            }
        }
        warnings.dedup();
        warnings
    }
}

#[cfg(test)]
mod play_order_tests {
    use super::Show;

    #[test]
    fn follows_arrangements_and_finds_repeats() {
        let mut show = crate::demo::demo_show();
        let song = show.presentations.iter().position(|p| p.slides.len() >= 2 && p.kind == crate::presenter::PresentationKind::Song).unwrap();
        let (a, b) = (show.presentations[song].slides[0].label.clone(), show.presentations[song].slides[1].label.clone());
        let pid = show.presentations[song].id;
        show.presentations[song].arrangements.push(crate::presenter::Arrangement { name: "Rep".into(), sequence: vec![a.clone(), b.clone(), a.clone()] });
        show.presentations[song].arrangement = Some("Rep".into());
        let order = show.play_order();
        let first = show.presentations[song].slides.iter().find(|s| s.label == a).unwrap().id;
        let hits: Vec<usize> = order.iter().enumerate().filter(|(_, x)| **x == (pid, first)).map(|(i, _)| i).collect();
        assert_eq!(hits.len(), 2, "repeat appears twice");
        // From just after the first occurrence, the next one is the repeat.
        assert_eq!(Show::locate(&order, (pid, first), Some(hits[0])), Some(hits[1]));
        assert_eq!(Show::locate(&order, (pid, first), None), Some(hits[0]));
    }
}
