//! Rust <-> TypeScript contract check.
//!
//! The types in `src/shared/types.ts` are mirrored by hand (CLAUDE.md rule 4).
//! This test serialises a real sample of every type that crosses the bridge and
//! writes it to `src/shared/contract.generated.ts`, each sample annotated with
//! its TypeScript type. `npm run typecheck` then fails if a field was renamed,
//! added or removed on one side only.
//!
//!     cargo test -p production-suite      # regenerates the file
//!     cd apps/desktop && npm run typecheck

use crate::audio::AudioDevice;
use crate::mixer_link::MixerStatus;
use crate::usb_dmx::SerialPortInfo;
use crate::viz_input::VizSource;
use crate::windows::MonitorInfo;
use serde::Serialize;
use suite_core::ai::intent::{Action, Intent, ParseOutput};
use suite_core::engine::{Command, Countdown, Event, GroupLevel, Layers, LogLevel};
use suite_core::lighting::effects::{Direction, Effect, FixtureOrder, MoveCentre};
use suite_core::midi::{MidiControl, MidiControlKind, MidiMessage};
use suite_core::presenter::{
    ClearLayer, ElementKind, MediaAnalysis, MediaItem, MediaKind, MediaPlaylist, SlideElement, SlideGroup, SlideTrigger, TextAlign, TextPosition, TextStyle, Theme,
};
use suite_core::show::{Scenery, SceneryKind};
use suite_core::lighting::{FixtureState, FixtureVisual, Look, Rgb};
use suite_core::mixer::connection::MixerFeedback;
use suite_core::mixer::{Capabilities, ChannelParam, ChannelUpdate, EqType, MixParam, MixQuery, MixerCommand, MixerConfig, MixerKind, MixerMeters};

struct Out(String);

impl Out {
    fn add<V: Serialize>(&mut self, name: &str, ty: &str, value: &V) {
        let json = serde_json::to_string_pretty(value).expect("serialise");
        self.0.push_str(&format!("export const {name}: {ty} = {json};\n\n"));
    }
}

#[test]
fn write_typescript_contract() {
    let mut show = suite_core::demo::demo_show();
    // Cue groups, a filed cue and per-channel extras (v0.32.0).
    show.cue_groups.push(suite_core::lighting::CueGroup { name: "Walk-in".into(), color: "#3b82f6".into(), collapsed: false });
    // A presentation kept in step with the shared folder (v0.34.0).
    if let Some(p) = show.presentations.iter_mut().find(|p| p.kind == suite_core::presenter::PresentationKind::Announcement) {
        p.shared = Some(suite_core::presenter::shared::SharedLink { file: "Announcements 1a2b.pcshare.json".into() });
    }
    show.cues[0].group = "Walk-in".into();
    if let Some(st) = show.cues[0].look.fixtures.values_mut().next() {
        st.params.insert("zoom".into(), 0.5);
        st.params.insert("ch7".into(), 1.0);
    }
    // Exercise every variant the demo doesn't use.
    for (i, (kind, path)) in [(MediaKind::Image, "/m/bg.jpg"), (MediaKind::Video, "/m/loop.mp4"), (MediaKind::Audio, "/m/walkin.mp3")]
        .into_iter()
        .enumerate()
    {
        show.media.push(MediaItem { id: i as u32 + 1, name: path.into(), path: path.into(), kind, analysis: None, triggers: vec![], settings: Default::default(), thumb: None });
        if i == 0 {
            show.media[0].analysis = Some(MediaAnalysis {
                colors: vec!["#ff8800".into(), "#221100".into()],
                color_names: vec!["orange".into()],
                brightness: 0.6,
                saturation: 0.8,
                motion: 0.3,
                duration: 12.5,
                tags: vec!["warm".into(), "fast".into()],
            });
        }
    }
    for (i, position) in [TextPosition::Top, TextPosition::Bottom].into_iter().enumerate() {
        show.themes.push(Theme { name: format!("t{i}"), position, background_media: Some(1), ..Theme::default() });
    }
    for (i, kind) in [
        SceneryKind::Drape,
        SceneryKind::Riser,
        SceneryKind::StageDeck,
        SceneryKind::Truss,
        SceneryKind::Screen,
        SceneryKind::Person,
        SceneryKind::DrumKit,
        SceneryKind::Keyboard,
        SceneryKind::Guitarist,
        SceneryKind::MicStand,
        SceneryKind::Speaker,
        SceneryKind::Wedge,
        SceneryKind::Model,
    ]
    .into_iter()
    .enumerate()
    {
        show.scenery.push(Scenery { id: 10 + i as u32, kind, ..Scenery::default() });
    }
    // A split venue model with every material, and the default stage.
    {
        use suite_core::show::{Material, ModelPart};
        let mats = [
            Material::Custom,
            Material::BlackStage,
            Material::PaintedWall,
            Material::Wood,
            Material::RedCurtain,
            Material::BlackDrape,
            Material::MetalTruss,
            Material::Carpet,
            Material::LedScreen,
            Material::Glass,
        ];
        let parts = mats
            .iter()
            .enumerate()
            .map(|(i, m)| ModelPart { id: i as u32 + 1, name: format!("Wall {}", i + 1), path: format!("/s/Sunday models/venue/part-{:03}.stl", i + 1), material: *m, deleted: i == 2, locked: i == 3, visible: i != 4, min: [-1.0, 0.0, -1.0], max: [1.0, 3.0, -0.8], triangles: 12, ..Default::default() })
            .collect();
        show.scenery.push(Scenery { id: 40, name: "Venue".into(), kind: SceneryKind::Model, model_path: "/s/venue.stl".into(), model_unit: "in".into(), parts, material: Material::Wood, locked: true, ..Scenery::default() });
        show.scenery.push(Scenery { id: 41, name: "Default stage".into(), kind: SceneryKind::DefaultStage, visible: false, ..Scenery::default() });
    }
    show.media.push(MediaItem { id: 4, name: "Camera".into(), path: "Blackmagic UltraStudio".into(), kind: MediaKind::Input, analysis: None, triggers: vec![], settings: Default::default(), thumb: None });
    // A video with every inspector setting changed (so all the enum values reach contract.generated.ts).
    {
        use suite_core::presenter::{MediaEnd, MediaScale, MediaSettings, MediaTransition};
        let base = MediaSettings {
            brightness: 1.2,
            contrast: 1.1,
            saturation: 0.0,
            hue: 30.0,
            blur: 1.5,
            sepia: 0.3,
            invert: true,
            tint: Some("#3366ff".into()),
            tint_amount: 0.4,
            vignette: 0.5,
            scale: MediaScale::Fit,
            flip_h: true,
            flip_v: false,
            transition: MediaTransition::Dip,
            transition_ms: 1200,
            end: MediaEnd::NextSlide,
            start_s: 2.5,
            end_s: Some(30.0),
            rate: 0.5,
            volume: 0.8,
            fade_in_ms: 1000,
            fade_out_ms: 2000,
        };
        let variants = [
            (MediaScale::Stretch, MediaTransition::Cut, MediaEnd::Hold),
            (MediaScale::Fill, MediaTransition::Zoom, MediaEnd::Clear),
            (MediaScale::Fill, MediaTransition::Dissolve, MediaEnd::Loop),
        ];
        show.media.push(MediaItem { id: 5, name: "Waves".into(), path: "/m/waves.mp4".into(), kind: MediaKind::Video, analysis: None, triggers: vec![], settings: base.clone(), thumb: Some("data:image/jpeg;base64,AAAA".into()) });
        for (i, (scale, transition, end)) in variants.into_iter().enumerate() {
            let settings = MediaSettings { scale, transition, end, ..base.clone() };
            show.media.push(MediaItem { id: 6 + i as u32, name: format!("Look {i}"), path: format!("/m/look{i}.jpg"), kind: MediaKind::Image, analysis: None, triggers: vec![], settings, thumb: None });
        }
    }
    // Every preset (covers each layer, waveform, shape and blend), plus the less common options.
    for (i, p) in suite_core::lighting::effects::presets().into_iter().enumerate() {
        show.effects.push(Effect { id: 100 + i as u32, ..p.effect });
    }
    for (i, order) in [FixtureOrder::Group, FixtureOrder::CentreOut, FixtureOrder::Random].into_iter().enumerate() {
        show.effects.push(Effect { id: 200 + i as u32, order, direction: Direction::Reverse, fixtures: vec![1, 2], fade_in_ms: 500, fade_out_ms: 1500, ..Effect::default() });
    }
    show.effects.push(Effect { id: 210, centre: MoveCentre::Preset { name: "Centre Stage".into() }, enabled: false, blocks: 2, wings: 2, ..Effect::default() });
    show.effect_presets.push(Effect { id: 0, name: "My chase".into(), ..Effect::default() });
    show.cues[0].effects = vec![1];
    {
        use suite_core::lighting::matching::{FixtureFollow, GroupFollow, MatchAction};
        show.cues[1].match_background = Some(MatchAction { on: true, fade_ms: Some(2000), groups: vec!["Back Wall".into()] });
        show.cues[2].match_background = Some(MatchAction { on: false, fade_ms: None, groups: vec![] });
        show.match_background.fade_ms = 2500;
        show.match_background.groups.push(GroupFollow { group: "Front Wash".into(), follow: true });
        show.match_background.fixtures.push(FixtureFollow { fixture: 1, follow: false });
        for (g, role) in show.groups.iter_mut().zip(suite_core::lighting::GroupRole::ALL) {
            g.role = Some(role);
        }
    }
    {
        use suite_core::lighting::effects::EffectRate;
        show.effects[0].rate = EffectRate::Fixed;
        show.effects[0].bpm = 128.0;
        show.effects[1].rate = EffectRate::Free;
        show.effects[2].multiplier = 0.5;
    }
    show.presentations[1].bpm = Some(72.0);
    show.cues[0].bpm = Some(140.0);
    show.tempo = suite_core::show::TempoSettings { tap_overrides_song: true, tap_key: " ".into(), follow_midi_clock: true };
    show.show_page.items[0].midi = Some(MidiControl { kind: MidiControlKind::Note, channel: 1, number: 36 });
    show.show_page.items[1].midi = Some(MidiControl { kind: MidiControlKind::Cc, channel: 1, number: 7 });
    show.show_page.items[1].label = "Walk-in".into();
    show.show_page.items[1].color = "#ff8800".into();
    show.lyric_follow.mode = suite_core::presenter::follow::FollowMode::Auto;
    show.libraries = vec!["Christmas".into()];
    show.cue_list = vec![suite_core::show::CueListEntry { id: 10, name: "Walk-in".into(), scenes: vec![1, 2], effects: vec![1], fade_ms: 3000, notes: "doors".into() }];
    show.screens.push(suite_core::show::ScreenOutput { id: 4, name: "Lobby TV".into(), kind: suite_core::show::ScreenKind::Audience, theme: "Worship".into(), stage_layout: None });
    // A stage layout using every box kind, and a stage screen that picks it.
    {
        use suite_core::presenter::stage::{default_layout, StageItem, StageItemKind};
        let mut l = default_layout();
        l.id = 7;
        l.items.push(StageItem { id: 20, kind: StageItemKind::SongTimer, ..Default::default() });
        l.items.push(StageItem { id: 21, kind: StageItemKind::Notes, text: "Watch for the key change".into(), align: suite_core::presenter::TextAlign::Right, ..Default::default() });
        show.stage_layouts.push(l);
        show.screens.push(suite_core::show::ScreenOutput { id: 5, name: "Pastor".into(), kind: suite_core::show::ScreenKind::Stage, theme: String::new(), stage_layout: Some(7) });
    }
    {
        let n = show.show_page.items.len() as u32;
        for (i, kind) in [suite_core::show::ShowItemKind::CueListGo, suite_core::show::ShowItemKind::CueListBack, suite_core::show::ShowItemKind::TapTempo].into_iter().enumerate() {
            show.show_page.items.push(suite_core::show::ShowItem { id: 100 + n + i as u32, kind, label: String::new(), color: String::new(), midi: None });
        }
    }
    show.ccli = suite_core::show::CcliSettings { license: "1234567".into(), streaming_license: "7654321".into(), footer: suite_core::show::CcliFooter::First, stream_footer: suite_core::show::CcliFooter::All };
    show.presentations[2].authors = "John Newton".into();
    show.presentations[2].copyright = "Public Domain".into();
    {
        use suite_core::show::{MidiAction as A, MidiTrigger};
        let pc = Some(MidiControl { kind: MidiControlKind::Program, channel: 16, number: 0 });
        let actions = vec![
            A::NextSlide,
            A::PreviousSlide,
            A::GoGroup { group: "Chorus".into() },
            A::GoSlideIndex { index: 1 },
            A::GoServiceItem { index: 2 },
            A::GoSlide { presentation: 2, slide: 1 },
            A::Trigger { trigger: SlideTrigger::LightingCue { cue: 1 } },
        ];
        show.midi_triggers = actions
            .into_iter()
            .enumerate()
            .map(|(i, action)| MidiTrigger { id: i as u32 + 1, name: format!("t{i}"), control: if i == 0 { None } else { pc }, number_is_index: i == 4, action })
            .collect();
    }
    for footer in [suite_core::show::CcliFooter::Last, suite_core::show::CcliFooter::All, suite_core::show::CcliFooter::Off] {
        let _ = footer; // every variant appears in ccliFooters below
    }
    show.presentations[1].library = "Christmas".into();
    show.media_playlists.push(MediaPlaylist { name: "Backgrounds".into(), items: vec![1, 2] });
    show.presentations[1].groups.push(SlideGroup { name: "Vamp".into(), color: "#f97316".into() });
    show.presentations[1].arrangement = Some("Sunday".into());
    let triggers = vec![
        SlideTrigger::Media { media: Some(1) },
        SlideTrigger::Media { media: None },
        SlideTrigger::Audio { audio: Some(3), looped: true },
        SlideTrigger::Prop { prop: 1, on: true },
        SlideTrigger::Macro { id: 1 },
        SlideTrigger::Effect { effect: 1, on: true },
        SlideTrigger::Tempo { bpm: 96.0 },
        SlideTrigger::MatchBackground { on: true, fade_ms: Some(1500), groups: vec!["Back Wall".into()] },
        SlideTrigger::MatchBackground { on: false, fade_ms: None, groups: vec![] },
        SlideTrigger::Clear { layer: ClearLayer::All },
        SlideTrigger::Clear { layer: ClearLayer::Slide },
        SlideTrigger::Clear { layer: ClearLayer::Media },
        SlideTrigger::Clear { layer: ClearLayer::Audio },
        SlideTrigger::Clear { layer: ClearLayer::Props },
        SlideTrigger::Clear { layer: ClearLayer::Timer },
        SlideTrigger::Clear { layer: ClearLayer::Lights },
    ];
    show.presentations[1].slides[0].triggers.extend(triggers.clone());
    show.media[1].triggers = vec![SlideTrigger::LightingCue { cue: 2 }, SlideTrigger::Effect { effect: 1, on: false }];
    // Per-slide formatting and elements (every kind / alignment once).
    show.presentations[1].slides[0].style = TextStyle {
        font: Some("Georgia".into()),
        size: Some(1.2),
        color: Some("#ffcc00".into()),
        bold: Some(false),
        italic: Some(true),
        uppercase: Some(true),
        shadow: Some(false),
        position: Some(TextPosition::Bottom),
        align: Some(TextAlign::Left),
    };
    show.presentations[1].slides[1].style = TextStyle { align: Some(TextAlign::Right), ..Default::default() };
    show.presentations[1].slides[0].elements = vec![
        SlideElement { id: 1, kind: ElementKind::Text, text: "Welcome".into(), ..Default::default() },
        SlideElement { id: 2, kind: ElementKind::Media, media: Some(1), ..Default::default() },
        SlideElement { id: 3, kind: ElementKind::Shape, background: "#000000aa".into(), radius: 10.0, ..Default::default() },
    ];
    let layers = Layers {
        media: Some(2),
        audio: Some(3),
        audio_loop: true,
        countdown: Some(Countdown { label: "Service starts".into(), ends_at_unix_ms: 1_800_000_000_000, show_on_audience: true }),
        props: vec![1, 2],
        stage_message: Some("2 minutes".into()),
    };
    let mut look = Look::default();
    let state = FixtureState {
        intensity: Some(0.8),
        color: Some(Rgb { r: 1.0, g: 0.5, b: 0.0 }),
        gobo: Some(2),
        pan: Some(0.5),
        tilt: Some(0.25),
        params: [("strobe".to_string(), 0.3)].into_iter().collect(),
    };
    look.fixtures.insert(1, state.clone());
    let intents = vec![Intent {
        target: "movers".into(),
        actions: vec![
            Action::Intensity(50.0),
            Action::Color("blue".into()),
            Action::Gobo(3),
            Action::Position("Centre Stage".into()),
            Action::Off,
            Action::Effect(suite_core::ai::EffectRequest { preset: "Rainbow chase".into(), multiplier: Some(0.5), colours: vec!["red".into()] }),
            Action::Effect(suite_core::ai::EffectRequest { preset: "Circle".into(), multiplier: None, colours: vec![] }),
            Action::StopEffects,
            Action::MatchBackground(true),
            Action::MatchBackground(false),
        ],
    }];
    let mixer_cmds = vec![
        MixerCommand::Fader { channel: 1, level: 0.75 },
        MixerCommand::Mute { channel: 2, muted: true },
        MixerCommand::MainFader { level: 0.5 },
        MixerCommand::RecallScene { scene: 3 },
        MixerCommand::QueryChannel { channel: 4 },
        MixerCommand::Query { scope: MixQuery::Routing },
        MixerCommand::Query { scope: MixQuery::Headamp { headamp: 40 } },
        MixerCommand::Query { scope: MixQuery::Bus { bus: 2 } },
        MixerCommand::Query { scope: MixQuery::Dcas },
        MixerCommand::Query { scope: MixQuery::Fx { fx: 1 } },
    ];
    let mix_params = vec![
        MixParam::InputSource { channel: 1, source: 33 },
        MixParam::UsbReturn { channel: 1, on: true },
        MixParam::InputRouting { block: 2, value: 4 },
        MixParam::PreampGain { headamp: 0, db: 30.0 },
        MixParam::Phantom { headamp: 0, on: true },
        MixParam::SendLevel { channel: 1, bus: 2, level: 0.5 },
        MixParam::SendOn { channel: 1, bus: 2, on: true },
        MixParam::BusFader { bus: 2, level: 0.75 },
        MixParam::BusMute { bus: 2, muted: false },
        MixParam::BusName { bus: 2, name: "Wedge".into() },
        MixParam::BusToMain { bus: 13, on: true },
        MixParam::DcaFader { dca: 1, level: 0.75 },
        MixParam::DcaMute { dca: 1, muted: true },
        MixParam::DcaName { dca: 1, name: "Band".into() },
        MixParam::DcaAssign { channel: 1, mask: 5 },
        MixParam::MuteGroupAssign { channel: 1, mask: 1 },
        MixParam::MuteGroup { group: 1, on: true },
        MixParam::FxType { fx: 1, kind: 0 },
        MixParam::FxParam { fx: 1, index: 2, value: 0.4 },
        MixParam::FxSource { fx: 1, source: 13 },
        MixParam::FxReturnFader { fx: 1, level: 0.6 },
        MixParam::FxReturnMute { fx: 1, muted: false },
        MixParam::FxSend { channel: 1, fx: 2, level: 0.3 },
    ];
    let channel_params = vec![
        ChannelParam::Gain { db: 30.0 },
        ChannelParam::Phantom { on: true },
        ChannelParam::Invert { on: false },
        ChannelParam::Trim { db: -3.0 },
        ChannelParam::Fader { level: 0.75 },
        ChannelParam::Mute { muted: true },
        ChannelParam::Pan { pan: -0.25 },
        ChannelParam::Name { name: "Pastor".into() },
        ChannelParam::HpfOn { on: true },
        ChannelParam::HpfFreq { hz: 80.0 },
        ChannelParam::EqOn { on: true },
        ChannelParam::EqType { band: 1, kind: EqType::LowShelf },
        ChannelParam::EqType { band: 2, kind: EqType::Peq },
        ChannelParam::EqType { band: 2, kind: EqType::Veq },
        ChannelParam::EqType { band: 2, kind: EqType::LowCut },
        ChannelParam::EqType { band: 4, kind: EqType::HighShelf },
        ChannelParam::EqType { band: 4, kind: EqType::HighCut },
        ChannelParam::EqFreq { band: 2, hz: 400.0 },
        ChannelParam::EqGain { band: 2, db: -3.0 },
        ChannelParam::EqQ { band: 2, q: 2.0 },
        ChannelParam::GateOn { on: true },
        ChannelParam::GateThreshold { db: -50.0 },
        ChannelParam::GateRange { db: 40.0 },
        ChannelParam::GateAttack { ms: 1.0 },
        ChannelParam::GateHold { ms: 50.0 },
        ChannelParam::GateRelease { ms: 200.0 },
        ChannelParam::CompOn { on: true },
        ChannelParam::CompThreshold { db: -20.0 },
        ChannelParam::CompRatio { ratio: 3.0 },
        ChannelParam::CompKnee { db: 2.0 },
        ChannelParam::CompMakeup { db: 4.0 },
        ChannelParam::CompAttack { ms: 10.0 },
        ChannelParam::CompHold { ms: 1.0 },
        ChannelParam::CompRelease { ms: 150.0 },
    ];

    let commands = vec![
        Command::GoSlide { presentation: 1, slide: 2 },
        Command::ClearSlide,
        Command::SetMedia { media: Some(2) },
        Command::SetMedia { media: None },
        Command::NextSlide,
        Command::SetStageMessage { text: Some("2 minutes".into()) },
        Command::SetStageMessage { text: None },
        Command::PreviousSlide,
        Command::PlayAudio { audio: Some(3), looped: true },
        Command::StartCountdown { label: "Service".into(), seconds: 300, show_on_audience: true },
        Command::ClearCountdown,
        Command::ClearAll,
        Command::SetProp { prop: 1, on: true },
        Command::ClearProps,
        Command::RunMacro { id: 1 },
        Command::GoCue { cue: 1 },
        Command::ReleaseCue,
        Command::Blackout { on: true },
        Command::GrandMaster { level: 0.9 },
        Command::ClearProgrammer,
        Command::ApplyText { text: "front wash blue".into() },
        Command::ApplyIntents { intents: intents.clone(), unknown: vec!["sparkles".into()], source: Some("x".into()) },
        Command::SetFixtureState { fixtures: vec![1, 2], state: state.clone() },
        Command::MergeProgrammer { look: look.clone() },
        Command::SetEffect { effect: 1, on: true },
        Command::SetEffectSize { effect: 1, size: 0.5 },
        Command::MatchBackground { on: true, fade_ms: Some(1000), groups: vec!["Back Wall".into()] },
        Command::MatchBackground { on: false, fade_ms: None, groups: vec![] },
        Command::MatchFrame { look: look.clone(), fade_ms: Some(1500) },
        Command::MatchFrame { look: look.clone(), fade_ms: None },
        Command::CueListGo,
        Command::CueListBack,
        Command::CueListJump { entry: 10 },
        Command::GroupMaster { group: "Back Wall".into(), level: 0.5 },
        Command::TriggerShowItem { item: 1, value: 1.0 },
        Command::MidiInput { message: MidiMessage::NoteOn { channel: 1, note: 36, velocity: 100 } },
        Command::MidiInput { message: MidiMessage::NoteOff { channel: 1, note: 36 } },
        Command::MidiInput { message: MidiMessage::ControlChange { channel: 2, controller: 7, value: 64 } },
        Command::MidiInput { message: MidiMessage::ProgramChange { channel: 16, program: 3 } },
        Command::RecordCue { name: "Walk-in".into(), fade_ms: 2000, group: "Walk-in".into() },
        Command::DeleteCue { cue: 1 },
        Command::LoadCue { cue: 1 },
        Command::SetSharedLink { presentation: 2, link: Some(suite_core::presenter::shared::SharedLink { file: "a.pcshare.json".into() }) },
        Command::SetSharedLink { presentation: 2, link: None },
        Command::UpdateCue { cue: 1, mode: suite_core::lighting::CueUpdate::Replace },
        Command::ReleaseFixtureParams { fixtures: vec![1, 2], params: vec!["position".into(), "zoom".into()] },
        Command::RecordPosition { name: "Pulpit".into(), aliases: vec!["preacher".into(), "pastor".into()] },
        Command::MoveFixture { fixture: 1, position: [0.0, 5.0, -1.0], rotation: [180.0, 0.0, 0.0] },
        Command::Mixer { command: mixer_cmds[0].clone() },
        Command::TapTempo,
        Command::SetBpm { bpm: 120.0 },
        Command::ScaleBpm { factor: 0.5 },
        Command::MidiClock { start: true },
        Command::LoadShow { show: show.clone() },
        Command::ReplaceShow { show: show.clone() },
    ];
    let events = vec![
        Event::ShowChanged,
        Event::TempoChanged { bpm: 128.0, beat_phase: 0.25, source: suite_core::engine::TempoSource::Tap },
        Event::TempoChanged { bpm: 72.0, beat_phase: 0.0, source: suite_core::engine::TempoSource::Song },
        Event::TempoChanged { bpm: 140.0, beat_phase: 0.0, source: suite_core::engine::TempoSource::Cue },
        Event::TempoChanged { bpm: 96.0, beat_phase: 0.0, source: suite_core::engine::TempoSource::Action },
        Event::TempoChanged { bpm: 120.0, beat_phase: 0.0, source: suite_core::engine::TempoSource::Manual },
        Event::TempoChanged { bpm: 124.0, beat_phase: 0.0, source: suite_core::engine::TempoSource::MidiClock },
        Event::LayersChanged { layers: layers.clone() },
        Event::LayersChanged { layers: Layers::default() },
        Event::SlideLive { presentation: 1, slide: 2, title: "Song".into(), label: "Verse 1".into(), text: "…".into(), next: Some((1, 3)), index: Some(0) },
        Event::SlideLive { presentation: 1, slide: 2, title: "Song".into(), label: "Verse 1".into(), text: "…".into(), next: None, index: None },
        Event::SlideCleared,
        Event::CueFired { cue: 1, name: "Walk-in".into() },
        Event::CueReleased,
        Event::ProgrammerChanged { look: look.clone() },
        Event::SceneBuilt { applied: vec!["a".into()], issues: vec!["b".into()], unknown: vec!["c".into()] },
        Event::BlackoutChanged { on: false },
        Event::EffectsChanged { active: vec![1, 2], sizes: vec![] },
        Event::EffectsChanged { active: vec![1], sizes: vec![suite_core::engine::EffectSize { effect: 1, size: 0.4 }] },
        Event::CueListChanged { entry: Some(10) },
        Event::CueListChanged { entry: None },
        Event::MastersChanged { grand_master: 0.8, groups: vec![GroupLevel { group: "Back Wall".into(), level: 0.5 }] },
        Event::MidiReceived { message: MidiMessage::ControlChange { channel: 1, controller: 1, value: 0 } },
        Event::MatchBackgroundChanged { state: Some(suite_core::lighting::matching::MatchState { fixtures: vec![1, 2], fade_ms: 1500 }) },
        Event::MatchBackgroundChanged { state: None },
        Event::MixerOut { command: mixer_cmds[1].clone() },
        Event::Log { level: LogLevel::Info, message: "hi".into() },
        Event::Log { level: LogLevel::Warn, message: "careful".into() },
    ];

    let mut o = Out(String::from(
        "// GENERATED by `cargo test -p production-suite` (src-tauri/src/contract_tests.rs).\n\
         // Do not edit. It exists so `npm run typecheck` proves types.ts matches the Rust JSON.\n\
         /* eslint-disable */\n\
         import type * as T from \"./types\";\n\n",
    ));
    o.add("show", "T.Show", &show);
    o.add("commands", "T.Command[]", &commands);
    o.add("events", "T.EngineEvent[]", &events);
    o.add("mixerCommands", "T.MixerCommand[]", &mixer_cmds);
    o.add("channelParams", "T.ChannelParam[]", &channel_params);
    o.add("mixParams", "T.MixParam[]", &mix_params);
    o.add(
        "mixSetCommands",
        "T.MixerCommand[]",
        &mix_params.iter().map(|p| MixerCommand::Set { param: p.clone() }).collect::<Vec<_>>(),
    );
    o.add("capabilities", "T.Capabilities[]", &vec![Capabilities::x32(), Capabilities::xair(), Capabilities::sq(), Capabilities::avantis()]);
    o.add(
        "channelCommands",
        "T.MixerCommand[]",
        &channel_params.iter().map(|p| MixerCommand::Channel { channel: 1, param: p.clone() }).collect::<Vec<_>>(),
    );
    o.add("effectPresets", "T.EffectPreset[]", &suite_core::lighting::effects::presets());
    {
        use suite_core::lighting::patch_import::{preview, Candidate};
        let lib = vec![
            Candidate { key: "American DJ|0|1".into(), manufacturer: "American DJ".into(), model: "COB Cannon Wash".into(), mode: "4-channel".into(), channels: 4 },
            Candidate { key: "Chauvet|3|0".into(), manufacturer: "Chauvet".into(), model: "Intimidator Spot LED 250".into(), mode: "Advanced".into(), channels: 13 },
        ];
        let text = "Name,Manufacturer,Fixture,Mode,Universe,Address,Channels,Group\nBack 1,ADJ,COB Cannon Wash,Mode 2,1,1,4,Back\nSpot,Chauvet,Intimidator Spot LED250,,1,,13,\nMystery,Acme,Blinker,Mode 1,2,1,6,\n,,,,,,,\n";
        let pv = preview(text, &lib, &suite_core::demo::demo_show()).expect("preview");
        o.add("patchImportPreview", "T.ImportPreview", &pv);
    }
    o.add("parseOutput", "T.ParseOutput", &ParseOutput { intents, unknown: vec![] });
    o.add(
        "engineStatus",
        "T.EngineStatus",
        &crate::commands::EngineStatus {
            active_cue: Some(1),
            live_slide: Some((1, 2)),
            programmer: look,
            layers,
            show_path: Some("/tmp/show.json".into()),
            active_effects: vec![1],
            effect_sizes: vec![suite_core::engine::EffectSize { effect: 1, size: 0.4 }],
            grand_master: 1.0,
            group_levels: vec![GroupLevel { group: "Front Wash".into(), level: 0.7 }],
            blackout: false,
            cue_list_entry: Some(10),
            bpm: 120.0,
            beat_phase: 0.5,
            tempo_source: suite_core::engine::TempoSource::Manual,
            match_background: Some(suite_core::lighting::matching::MatchState { fixtures: vec![1], fade_ms: 1500 }),
            live_next: Some((1, 3)),
            live_index: Some(1),
        },
    );
    let follow_input = crate::lyric_follow::FollowInput { device: "X32".into(), channel: 3, model: "/m/ggml-base.en.bin".into(), gate_db: -45.0 };
    o.add(
        "followStatus",
        "T.FollowStatus",
        &crate::lyric_follow::FollowStatus {
            running: true,
            mode: Some(suite_core::presenter::follow::FollowMode::Assist),
            input: Some(follow_input.clone()),
            error: Some("x".into()),
            level_db: -30.0,
            voice: true,
            heard: "amazing grace".into(),
            confidence: 0.8,
            live: Some((1, 2)),
            next: Some((1, 3)),
            sung_word: Some(4),
            trigger_word: Some(9),
            in_previous: false,
            ready: true,
            blocked: Some("held".into()),
            reason: Some("near the end".into()),
            latency_ms: 900,
            jump: Some((1, 7)),
            recording: true,
        },
    );
    o.add("followStatusIdle", "T.FollowStatus", &crate::lyric_follow::FollowStatus::default());
    {
        use crate::shared_sync::{SharedItem, SharedStatus, SyncNote};
        o.add(
            "sharedStatus",
            "T.SharedStatus",
            &SharedStatus {
                folder: Some("/Users/av/Dropbox/Church".into()),
                items: vec![SharedItem {
                    file: "Sermon 1a2b.pcshare.json".into(),
                    title: "Sermon — Week 3".into(),
                    kind: suite_core::presenter::PresentationKind::Announcement,
                    slides: 12,
                    updated_ms: 1_765_000_000_000,
                    updated_by: "Pastor's MacBook".into(),
                    in_show: Some(4),
                }],
                error: Some("x".into()),
                computer: "Sanctuary PC".into(),
            },
        );
        o.add("sharedStatusNone", "T.SharedStatus", &SharedStatus::default());
        o.add("syncNote", "T.SharedSyncNote", &SyncNote { title: "Announcements".into(), direction: "in".into(), by: "Office iMac".into(), message: None });
    }
    o.add("followInput", "T.FollowInput", &follow_input);
    o.add(
        "speechModels",
        "T.SpeechModel[]",
        &vec![crate::lyric_follow::ModelInfo { name: "base.en".into(), size_mb: 142, note: "x".into(), path: "/m/ggml-base.en.bin".into(), downloaded: true }],
    );
    o.add("modelProgress", "T.ModelProgress", &crate::lyric_follow::Progress { name: "base.en".into(), downloaded: 10, total: Some(100) });
    o.add("modelProgressUnknown", "T.ModelProgress", &crate::lyric_follow::Progress { name: "base.en".into(), downloaded: 10, total: None });
    o.add(
        "ccliFooters",
        "T.CcliFooter[]",
        &vec![suite_core::show::CcliFooter::First, suite_core::show::CcliFooter::Last, suite_core::show::CcliFooter::All, suite_core::show::CcliFooter::Off],
    );
    {
        use suite_core::presenter::song_import::{parse_song, to_presentation};
        use suite_core::presenter::SongFormat;
        let real = parse_song(include_str!("../../../../crates/suite-core/tests/data/What_A_Beautiful_Name-lyrics.txt"), "x");
        let chordpro = parse_song("{title: Way Maker}\n{key: E}\n{tempo: 68}\n{time: 6/8}\n{soc}\nWay [E]maker\n{eoc}\n{chorus}\n", "x");
        let file = |song: &suite_core::presenter::ImportedSong, path: &str| crate::songs::ImportedFile {
            path: path.into(),
            song: Some(song.clone()),
            presentation: Some(to_presentation(song, 1, 4)),
            error: None,
        };
        let files = vec![
            file(&real, "/x/What_A_Beautiful_Name-lyrics.txt"),
            file(&chordpro, "/x/way-maker.cho"),
            crate::songs::ImportedFile { path: "/x/b.pro".into(), song: None, presentation: None, error: Some("binary".into()) },
        ];
        o.add("importedFiles", "T.ImportedFile[]", &files);
        o.add("importedSong", "T.ImportedSong", &chordpro);
        o.add(
            "songFormats",
            "T.SongFormat[]",
            &vec![SongFormat::SongSelect, SongFormat::ChordPro, SongFormat::OpenLyrics, SongFormat::ProPresenter6, SongFormat::PlanningCenter, SongFormat::Plain],
        );
        o.add("foundSong", "T.FoundSong", &crate::song_watch::FoundSong { file: files[0].clone(), moved_to: Some("/x/Imported/a.txt".into()) });
        o.add(
            "songWatchStatus",
            "T.SongWatchStatus",
            &crate::song_watch::SongWatchStatus {
                config: crate::song_watch::SongWatch { enabled: true, folder: Some("/Users/x/Downloads".into()), move_imported: true },
                folder: "/Users/x/Downloads".into(),
                active: true,
                error: None,
            },
        );
        o.add(
            "ccliDownloads",
            "T.CcliDownload[]",
            &vec![
                crate::ccli_window::CcliDownload { file: "/data/SongSelect downloads/Song-lyrics.txt".into(), outcome: "song".into(), error: None },
                crate::ccli_window::CcliDownload { file: "/data/SongSelect downloads/Chart.pdf".into(), outcome: "opened".into(), error: None },
                crate::ccli_window::CcliDownload { file: String::new(), outcome: "failed".into(), error: Some("the download didn't finish".into()) },
            ],
        );
        o.add(
            "modelImport",
            "T.ModelImport",
            &crate::models::ModelImport {
                name: "venue".into(),
                source: "/Users/me/venue.stl".into(),
                size: [18.0, 7.5, 24.0],
                parts: vec![crate::models::ImportedPart { name: "Wall 1".into(), path: "/s/Sunday models/venue 1a2b3c/part-001.stl".into(), min: [-9.0, 0.0, -12.0], max: [9.0, 7.5, -11.8], triangles: 120, matched: Some(0) }],
                merged: true,
                folder: "/s/Sunday models/venue 1a2b3c".into(),
            },
        );
        o.add("songWatchOff", "T.SongWatchStatus", &crate::song_watch::SongWatchStatus { error: Some("folder not found".into()), ..Default::default() });
    }
    o.add(
        "ccliUsage",
        "T.UsageEntry[]",
        &vec![crate::songs::UsageEntry { at: 1, title: "Way Maker".into(), ccli: Some("7115744".into()), authors: "Sinach".into(), copyright: "©".into(), show: "Sunday".into(), stream: true }],
    );
    o.add("pcoStatus", "T.PcoStatus", &crate::pco::PcoStatus { signed_in: true, app_id: "abc".into() });
    o.add("pcoServiceTypes", "T.PcoServiceType[]", &vec![crate::pco::PcoServiceType { id: "1".into(), name: "Sunday".into() }]);
    o.add("pcoPlans", "T.PcoPlan[]", &vec![crate::pco::PcoPlan { id: "2".into(), title: "Advent 1".into(), dates: "Dec 7".into(), series: "Advent".into() }]);
    {
        use crate::pco::{PcoItem, PcoItemKind as K};
        let item = |kind: K| PcoItem {
            kind,
            title: "x".into(),
            key: "G".into(),
            ccli: Some("1".into()),
            authors: "a".into(),
            copyright: "c".into(),
            arrangement: "Default".into(),
            lyrics: "Verse 1\nx".into(),
            sequence: vec!["Verse 1".into()],
            bpm: Some(72.0),
        };
        o.add(
            "pcoPlan",
            "T.PcoPlanImport",
            &crate::pco::PcoPlanImport { title: "Advent".into(), dates: "Dec 7".into(), items: vec![item(K::Song), item(K::Header), item(K::Item), item(K::Media)] },
        );
    }
    o.add("screenMonitors", "Record<string, number>", &std::collections::BTreeMap::from([(1u32, 1usize)]));
    o.add(
        "recentShows",
        "T.RecentShow[]",
        &vec![crate::commands::RecentShowInfo { path: "/Shows/Sunday.json".into(), name: "COR".into(), used_at: 1_800_000_000_000, exists: true, current: true }],
    );
    o.add(
        "midiStatus",
        "T.MidiStatus",
        &crate::midi_link::MidiStatus { available: vec!["APC mini".into()], connected: vec!["APC mini".into()], errors: vec!["x".into()] },
    );
    o.add(
        "vizFrame",
        "T.VizFrame",
        &crate::dmx_out::VizFrame {
            source: "internal",
            fixtures: vec![FixtureVisual { id: 1, intensity: 1.0, color: Rgb { r: 0.1, g: 0.2, b: 0.3 }, pan: 0.5, tilt: 0.5, gobo: 0 }],
        },
    );
    o.add(
        "vizSources",
        "T.VizSource[]",
        &vec![
            VizSource::Internal,
            VizSource::ArtNet { interface: None },
            VizSource::Sacn { universes: 2, interface: Some("192.168.1.20".into()) },
        ],
    );
    {
        use suite_core::dmx::{DmxOutput, DmxOutputConfig};
        let mut art: DmxOutput = DmxOutputConfig::ArtNet { ip: "192.168.1.255".into(), universe: 2, artnet_universe: 1 }.into();
        art.name = "Stage node".into();
        art.interface = Some("192.168.1.20".into());
        art.send_on_change = true;
        art.refresh_hz = 30;
        art.when_dark = suite_core::dmx::WhenDark::Quiet;
        o.add(
            "dmxOutputs",
            "T.DmxOutput[]",
            &vec![
                art,
                DmxOutputConfig::Sacn { universe: 1, sacn_universe: 1, priority: 100, unicast_ip: Some("10.0.0.5".into()), source_name: "FOH".into(), sync_universe: 0 }.into(),
                DmxOutputConfig::EnttecPro { port: "/dev/cu.usbserial-EN1".into(), universe: 3 }.into(),
                DmxOutputConfig::OpenDmx { port: "COM3".into(), universe: 4 }.into(),
            ],
        );
    }
    o.add(
        "networkInterfaces",
        "T.NetInterface[]",
        &vec![crate::dmx_net::NetInterface {
            name: "en0".into(),
            ip: "192.168.1.20".into(),
            netmask: "255.255.255.0".into(),
            broadcast: "192.168.1.255".into(),
            loopback: false,
        }],
    );
    o.add(
        "artNodes",
        "T.ArtNode[]",
        &vec![suite_core::dmx::artnet::ArtNode {
            ip: "192.168.1.50".into(),
            short_name: "DMX node".into(),
            long_name: "Church DMX node 2-port".into(),
            report: "#0001 [0042] Power On Tests successful".into(),
            outputs: vec![0, 1],
            inputs: vec![],
            bind_index: 1,
        }],
    );
    let src = suite_core::dmx::sources::SourceInfo {
        protocol: suite_core::dmx::sources::Protocol::Sacn,
        universe: 1,
        id: "0123456789abcdef0123456789abcdef".into(),
        name: "Lightkey".into(),
        ip: "192.168.1.21".into(),
        priority: 100,
        packets_per_sec: 44.0,
        out_of_order: 0,
        own: false,
    };
    o.add("dmxSources", "T.SourceInfo[]", &vec![src.clone(), suite_core::dmx::sources::SourceInfo { protocol: suite_core::dmx::sources::Protocol::ArtNet, own: true, ..src.clone() }]);
    o.add(
        "dmxStatus",
        "T.DmxStatus",
        &crate::dmx_out::DmxStatus {
            outputs: vec![crate::dmx_out::OutputStatus {
                index: 0,
                name: "sACN 1 (multicast)".into(),
                running: true,
                packets_per_sec: 40,
                error: None,
                other_sources: vec![src],
                warning: Some("Port 6454 is in use".into()),
                quiet: true,
            }],
            conflicts: vec![suite_core::dmx::OutputConflict { a: 0, b: 1, blocking: true, message: "Outputs 1 and 2 both send sACN 1".into() }],
            errors: vec!["sACN listener: address in use".into()],
            cid: "0123456789abcdef0123456789abcdef".into(),
            testing: Some(0),
        },
    );
    let cfg = MixerConfig { kind: MixerKind::XAir, ip: "192.168.1.20".into(), midi_channel: 1 };
    o.add(
        "mixerStatus",
        "T.MixerStatus",
        &MixerStatus {
            connected: true,
            config: Some(cfg),
            input_channels: 16,
            supports_processing: true,
            capabilities: Some(Capabilities::xair()),
            kinds: MixerKind::ALL.iter().map(|k| (*k, k.label().to_string())).collect(),
        },
    );
    o.add(
        "mixerMeters",
        "T.MixerMeters",
        &MixerMeters { levels: vec![-18.5, -90.0], gate_gr: vec![0.0, 6.0], comp_gr: vec![3.5, 0.0] },
    );
    o.add("mixerFeedback", "T.MixerFeedback[]", &vec![
            MixerFeedback {
                address: "/ch/01/mix/on".into(),
                value: Some(1.0),
                update: Some(ChannelUpdate { channel: 1, param: ChannelParam::Mute { muted: false } }),
                mix: None,
            },
            MixerFeedback {
                address: "/dca/1/fader".into(),
                value: Some(0.75),
                update: None,
                mix: Some(MixParam::DcaFader { dca: 1, level: 0.75 }),
            },
            MixerFeedback { address: "/xinfo".into(), value: None, update: None, mix: None },
        ]);
    o.add(
        "audioDevices",
        "T.AudioDevice[]",
        &vec![AudioDevice {
            host: "CoreAudio".into(),
            name: "X-USB".into(),
            input_channels: 32,
            output_channels: 32,
            sample_rate: Some(48000),
            is_default_input: false,
            is_default_output: true,
            matches_mixer: Some("X32/M32".into()),
        }],
    );
    o.add(
        "serialPorts",
        "T.SerialPortInfo[]",
        &vec![SerialPortInfo {
            name: "COM3".into(),
            vid: Some(0x0403),
            pid: Some(0x6001),
            product: Some("DMX USB PRO".into()),
            serial: None,
            likely_dmx: true,
        }],
    );
    o.add(
        "monitors",
        "T.MonitorInfo[]",
        &vec![MonitorInfo { index: 0, name: Some("Built-in".into()), width: 2560, height: 1600, x: 0, y: 0, scale: 2.0 }],
    );
    o.add(
        "sceneResult",
        "T.SceneResult",
        &crate::ai_client::SceneResult { engine: "offline".into(), parsed: ParseOutput::default() },
    );
    o.add(
        "mediaRanking",
        "T.MediaRanking",
        &crate::ai_client::MediaRanking {
            picks: vec![crate::ai_client::MediaPick { id: 1, reason: "warm orange with movement".into() }],
            target: Some("Amazing Grace".into()),
        },
    );
    o.add("mediaRankingNoTarget", "T.MediaRanking", &crate::ai_client::MediaRanking { picks: vec![], target: None });
    o.add(
        "mediaSummaries",
        "T.MediaSummary[]",
        &vec![crate::ai_client::MediaSummary { id: 1, name: "Sunset".into(), kind: "video".into(), description: "orange".into() }],
    );
    o.add(
        "aiStatus",
        "T.AiStatus",
        &crate::ai_client::AiStatus { has_api_key: false, model: crate::ai_client::DEFAULT_MODEL.into() },
    );

    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../src/shared/contract.generated.ts");
    std::fs::write(&path, o.0).expect("write contract.generated.ts");
}

/// Everything the UI sends must make it back into Rust. Tauri reads command
/// arguments from a borrowed `serde_json::Value`, which — unlike `from_str` —
/// does not turn the string map keys `"1"` back into numbers by itself. That
/// once made every `replace_show` (adding a song, editing triggers) fail.
#[test]
fn commands_round_trip_the_way_tauri_reads_them() {
    use serde::Deserialize;
    let show = suite_core::demo::demo_show();
    assert!(show.cues.iter().any(|c| !c.look.fixtures.is_empty()), "demo needs cue looks to exercise map keys");
    let mut look = Look::default();
    look.fixtures.insert(7, FixtureState { intensity: Some(0.5), ..Default::default() });
    let commands = vec![
        Command::ReplaceShow { show: show.clone() },
        Command::LoadShow { show },
        Command::SetFixtureState { fixtures: vec![7], state: look.fixtures[&7].clone() },
        Command::Mixer { command: MixerCommand::Channel { channel: 3, param: ChannelParam::EqType { band: 2, kind: EqType::Veq } } },
        Command::Mixer { command: MixerCommand::Channel { channel: 3, param: ChannelParam::Name { name: "Pastor".into() } } },
        Command::Mixer { command: MixerCommand::QueryChannel { channel: 3 } },
    ];
    for cmd in commands {
        let value = serde_json::to_value(&cmd).unwrap();
        let back = Command::deserialize(&value).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(back, cmd);
        let back2: Command = serde_json::from_value(value).unwrap();
        assert_eq!(back2, cmd);
    }
    let v = serde_json::to_value(&Event::ProgrammerChanged { look: look.clone() }).unwrap();
    assert_eq!(Event::deserialize(&v).unwrap(), Event::ProgrammerChanged { look });
}

/// Show files saved by older versions (no themes / media / scenery yet) must still open.
#[test]
fn old_show_files_still_open() {
    let mut v = serde_json::to_value(suite_core::demo::demo_show()).unwrap();
    let obj = v.as_object_mut().unwrap();
    for k in ["themes", "media", "scenery"] {
        obj.remove(k);
    }
    let show: suite_core::show::Show = serde_json::from_value(v).expect("v0.2 show file loads");
    assert!(show.themes.is_empty() && show.media.is_empty() && show.scenery.is_empty());
    // Slides from before per-slide formatting/elements.
    let mut v = serde_json::to_value(suite_core::demo::demo_show()).unwrap();
    for p in v["presentations"].as_array_mut().unwrap() {
        for s in p["slides"].as_array_mut().unwrap() {
            let s = s.as_object_mut().unwrap();
            s.remove("style");
            s.remove("elements");
        }
    }
    let old: suite_core::show::Show = serde_json::from_value(v).expect("v0.7 slides load");
    assert!(old.presentations.iter().flat_map(|p| &p.slides).all(|s| s.elements.is_empty()));
    // Effects from before v0.19 (kind / group / color / level) become the new model and keep their look.
    let mut v = serde_json::to_value(suite_core::demo::demo_show()).unwrap();
    v["effects"] = serde_json::json!([
        {"id": 1, "name": "Red chase", "kind": "chase", "group": "Back Wall", "color": {"r": 1.0, "g": 0.0, "b": 0.0},
         "color2": {"r": 0.0, "g": 0.0, "b": 1.0}, "speed": 0.5, "spread": 1.0, "level": 0.8},
        {"id": 2, "name": "Rainbow", "kind": "rainbow", "group": "", "rate": "master", "multiplier": 2.0}
    ]);
    let old: suite_core::show::Show = serde_json::from_value(v).expect("v0.18 effects load");
    let e = suite_core::engine::Engine::new(old);
    let fx = &e.show.effects;
    assert_eq!(fx[0].groups, vec!["Back Wall".to_string()]);
    assert_eq!((fx[0].max, fx[0].palette.len(), fx[0].kind), (0.8, 1, None));
    assert_eq!((fx[1].layer, fx[1].multiplier), (suite_core::lighting::effects::EffectLayer::Colour, 2.0));
    let saved = serde_json::to_value(&e.show.effects[0]).unwrap();
    assert!(saved.get("kind").is_none() && saved.get("group").is_none(), "old fields aren't written back");
    // Presentations naming a theme that doesn't exist fall back to the built-in default.
    assert_eq!(show.theme_for(&show.presentations[0]).name, "Default");
}
