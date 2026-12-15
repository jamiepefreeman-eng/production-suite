// TypeScript mirrors of the Rust types in crates/suite-core (serde JSON shape).
// Keep in sync when changing the Rust side.

export type Rgb = { r: number; g: number; b: number };

export type Attr =
  | "dimmer" | "red" | "green" | "blue" | "white" | "amber" | "uv"
  | "pan" | "pan_fine" | "tilt" | "tilt_fine" | "color_wheel" | "gobo" | "gobo_rotation"
  | "prism" | "focus" | "shutter" | "strobe" | "speed" | "control" | "unused"
  | "dimmer_fine" | "cyan" | "magenta" | "yellow" | "lime" | "zoom" | "iris" | "frost" | "color_temp" | "effect" | "other";

export type FixtureKind = "wash" | "par" | "puck" | "strip" | "moving_spot" | "moving_wash" | "generic";

export interface FixtureProfile {
  id: string;
  manufacturer: string;
  model: string;
  mode: string;
  kind: FixtureKind;
  channels: { attr: Attr; default: number; name?: string }[];
  gobo_slots: number[];
  color_wheel: { name: string; dmx: number; rgb: Rgb }[];
  pan_range: number;
  tilt_range: number;
  beam_angle: number;
  needs_verification: boolean;
  /** placeholder from a patch import (no profile matched): generic channels, edit or replace it */
  needs_profile: boolean;
}

export interface Fixture {
  id: number;
  name: string;
  profile_id: string;
  universe: number;
  address: number;
  position: [number, number, number];
  rotation: [number, number, number];
}

export type GroupRole = "stage" | "back_wall" | "side" | "house" | "front_wash" | "spot" | "effects";
/** role null = guessed from the name (suite_core GroupRole::guess) */
export interface Group { name: string; role: GroupRole | null; aliases: string[]; fixtures: number[] }
/** "Match background" as an action: fade_ms null = the show's; groups [] = the show's choice of lights */
export interface MatchAction { on: boolean; fade_ms: number | null; groups: string[] }
export interface MatchSettings {
  fade_ms: number;
  groups: { group: string; follow: boolean }[];
  fixtures: { fixture: number; follow: boolean }[];
}
export interface MatchState { fixtures: number[]; fade_ms: number }
export interface PositionPreset { name: string; aliases: string[]; values: { fixture: number; pan: number; tilt: number }[] }

export interface FixtureState {
  intensity: number | null;
  color: Rgb | null;
  gobo: number | null;
  pan: number | null;
  tilt: number | null;
  /** Any other channel 0..1, by attribute ("zoom", "strobe", "white"…) or "ch7" (0-based channel). Omitted when empty. */
  params?: Record<string, number>;
}
export interface Look { fixtures: Record<string, FixtureState> }
export interface Cue { id: number; name: string; look: Look; fade_ms: number; source_text: string | null; /** firing it sets the master tempo */ bpm: number | null; /** effects it starts */ effects: number[]; /** switches match background on / off */ match_background: MatchAction | null; /** cue group name ("" = none) */ group: string }
/** A folder of cues on the Program page. */
export interface CueGroup { name: string; color: string; collapsed: boolean }
export type CueUpdate = "merge" | "replace";

export type DmxOutputConfig =
  | { type: "art_net"; ip: string; universe: number; artnet_universe: number }
  | { type: "sacn"; universe: number; sacn_universe: number; priority: number; unicast_ip: string | null; source_name: string; sync_universe: number }
  | { type: "enttec_pro"; port: string; universe: number }
  | { type: "open_dmx"; port: string; universe: number };
/** One output: protocol fields (flattened, tagged by `type`) + settings every output has. */
export type WhenDark = 'auto' | 'quiet' | 'keep_sending';
export type DmxOutput = DmxOutputConfig & {
  name: string;
  enabled: boolean;
  /** IPv4 of the network adapter to send from (null = the computer chooses). */
  interface: string | null;
  refresh_hz: number;
  send_on_change: boolean;
  /** While nothing is lit here: auto = go quiet if another console is heard. */
  when_dark: WhenDark;
};
export interface OutputConflict { a: number; b: number; blocking: boolean; message: string }
export interface NetInterface { name: string; ip: string; netmask: string; broadcast: string; loopback: boolean }
export interface ArtNode { ip: string; short_name: string; long_name: string; report: string; outputs: number[]; inputs: number[]; bind_index: number }
export interface SourceInfo {
  protocol: "sacn" | "art_net";
  /** sACN universe or Art-Net port address. */
  universe: number;
  /** sACN CID (hex) or the Art-Net sender's IP. */
  id: string;
  name: string;
  ip: string;
  priority: number;
  packets_per_sec: number;
  out_of_order: number;
  own: boolean;
}
export interface OutputStatus {
  index: number;
  name: string;
  running: boolean;
  packets_per_sec: number;
  error: string | null;
  other_sources: SourceInfo[];
  quiet: boolean;
  warning: string | null;
}
export interface DmxStatus { outputs: OutputStatus[]; conflicts: OutputConflict[]; errors: string[]; cid: string; testing: number | null }

export type MixerKind = "x32" | "x_air" | "sq" | "avantis";
export interface MixerConfig { kind: MixerKind; ip: string; midi_channel: number }
export type MixerCommand =
  | { type: "fader"; channel: number; level: number }
  | { type: "mute"; channel: number; muted: boolean }
  | { type: "main_fader"; level: number }
  | { type: "recall_scene"; scene: number }
  | { type: "channel"; channel: number; param: ChannelParam }
  | { type: "query_channel"; channel: number }
  | { type: "set"; param: MixParam }
  | { type: "query"; scope: MixQuery };

/** Desk-wide setting (crates/suite-core/src/mixer/params.rs). Levels 0..1 of fader travel. */
export type MixParam =
  | { param: "input_source"; channel: number; source: number }
  | { param: "usb_return"; channel: number; on: boolean }
  | { param: "input_routing"; block: number; value: number }
  | { param: "preamp_gain"; headamp: number; db: number }
  | { param: "phantom"; headamp: number; on: boolean }
  | { param: "send_level"; channel: number; bus: number; level: number }
  | { param: "send_on"; channel: number; bus: number; on: boolean }
  | { param: "bus_fader"; bus: number; level: number }
  | { param: "bus_mute"; bus: number; muted: boolean }
  | { param: "bus_name"; bus: number; name: string }
  | { param: "bus_to_main"; bus: number; on: boolean }
  | { param: "dca_fader"; dca: number; level: number }
  | { param: "dca_mute"; dca: number; muted: boolean }
  | { param: "dca_name"; dca: number; name: string }
  | { param: "dca_assign"; channel: number; mask: number }
  | { param: "mute_group_assign"; channel: number; mask: number }
  | { param: "mute_group"; group: number; on: boolean }
  | { param: "fx_type"; fx: number; kind: number }
  | { param: "fx_param"; fx: number; index: number; value: number }
  | { param: "fx_source"; fx: number; source: number }
  | { param: "fx_return_fader"; fx: number; level: number }
  | { param: "fx_return_mute"; fx: number; muted: boolean }
  | { param: "fx_send"; channel: number; fx: number; level: number };
export type MixQuery =
  | { scope: "routing" }
  | { scope: "headamp"; headamp: number }
  | { scope: "bus"; bus: number }
  | { scope: "dcas" }
  | { scope: "fx"; fx: number };

export interface FxParamInfo { index: number; name: string; unit: string; lo: number; hi: number; curve: "lin" | "log"; options: string[] }
export interface FxTypeInfo { index: number; code: string; name: string; family: string; params: FxParamInfo[] }
export interface MixSourceInfo { index: number; label: string; headamp: number | null; block: number | null; offset: number }
export interface RoutingOption { value: number; label: string; port: string; first: number; headamp_base: number | null }
export interface CapNote { feature: string; reason: string }
/** What the connected desk can do over its protocol; see Capabilities in params.rs. */
export interface Capabilities {
  inputs: number;
  aux_buses: number;
  fx_units: number;
  fx_returns: number;
  dcas: number;
  groups: number;
  matrices: number;
  mute_groups: number;
  input_source_select: boolean;
  usb_return_switch: boolean;
  preamp_remote: boolean;
  fx_params_remote: boolean;
  send_on_switch: boolean;
  bus_to_main: boolean;
  processing: boolean;
  /** Bus / DCA names can be read and set remotely. */
  names: boolean;
  fx_send: "none" | "direct" | "via_bus";
  gain_step: number;
  sources: MixSourceInfo[];
  routing: RoutingOption[];
  default_routing: number[];
  fx_types: FxTypeInfo[];
  unsupported: CapNote[];
  untested: string[];
}

export type EqType = "low_cut" | "low_shelf" | "peq" | "veq" | "high_shelf" | "high_cut";
/** One channel setting in real units (see crates/suite-core/src/mixer/processing.rs for ranges). */
export type ChannelParam =
  | { param: "gain"; db: number }
  | { param: "phantom"; on: boolean }
  | { param: "invert"; on: boolean }
  | { param: "trim"; db: number }
  | { param: "fader"; level: number }
  | { param: "mute"; muted: boolean }
  | { param: "pan"; pan: number }
  | { param: "name"; name: string }
  | { param: "hpf_on"; on: boolean }
  | { param: "hpf_freq"; hz: number }
  | { param: "eq_on"; on: boolean }
  | { param: "eq_type"; band: number; kind: EqType }
  | { param: "eq_freq"; band: number; hz: number }
  | { param: "eq_gain"; band: number; db: number }
  | { param: "eq_q"; band: number; q: number }
  | { param: "gate_on"; on: boolean }
  | { param: "gate_threshold"; db: number }
  | { param: "gate_range"; db: number }
  | { param: "gate_attack"; ms: number }
  | { param: "gate_hold"; ms: number }
  | { param: "gate_release"; ms: number }
  | { param: "comp_on"; on: boolean }
  | { param: "comp_threshold"; db: number }
  | { param: "comp_ratio"; ratio: number }
  | { param: "comp_knee"; db: number }
  | { param: "comp_makeup"; db: number }
  | { param: "comp_attack"; ms: number }
  | { param: "comp_hold"; ms: number }
  | { param: "comp_release"; ms: number };
export interface ChannelUpdate { channel: number; param: ChannelParam }

export type SlideTrigger =
  | { type: "lighting_cue"; cue: number }
  | { type: "lighting_text"; text: string }
  | { type: "blackout" }
  | { type: "mixer"; command: MixerCommand }
  | { type: "media"; media: number | null }
  | { type: "audio"; audio: number | null; looped: boolean }
  | { type: "prop"; prop: number; on: boolean }
  | { type: "macro"; id: number }
  | { type: "clear"; layer: ClearLayer }
  | { type: "effect"; effect: number; on: boolean }
  | { type: "tempo"; bpm: number }
  | { type: "match_background"; on: boolean; fade_ms: number | null; groups: string[] };

export type ClearLayer = "all" | "slide" | "media" | "audio" | "props" | "timer" | "lights";
export interface SlideGroup { name: string; color: string }
export interface Arrangement { name: string; sequence: string[] }
export interface Prop {
  id: number;
  name: string;
  media: number | null;
  text: string;
  /** Position / size as fractions of the screen. */
  x: number;
  y: number;
  w: number;
  h: number;
  color: string;
  background: string;
}
export interface Macro { id: number; name: string; color: string; actions: SlideTrigger[] }
export interface MediaPlaylist { name: string; items: number[] }

export type TextAlign = "left" | "center" | "right";
/** This slide's own text formatting; null = follow the theme. */
export interface TextStyle {
  font: string | null;
  size: number | null;
  color: string | null;
  bold: boolean | null;
  italic: boolean | null;
  uppercase: boolean | null;
  shadow: boolean | null;
  position: TextPosition | null;
  align: TextAlign | null;
}
export type ElementKind = "text" | "media" | "shape";
/** Text box / picture / video / live feed / shape on one slide; x,y,w,h are 0..1 of the frame. */
export interface SlideElement {
  id: number;
  kind: ElementKind;
  x: number;
  y: number;
  w: number;
  h: number;
  text: string;
  media: number | null;
  font: string;
  /** % of frame height */
  size: number;
  color: string;
  bold: boolean;
  italic: boolean;
  align: TextAlign;
  background: string;
  radius: number;
  opacity: number;
}
export interface Slide { id: number; label: string; text: string; triggers: SlideTrigger[]; style: TextStyle; elements: SlideElement[] }
export type PresentationKind = "song" | "scripture" | "announcement" | "media" | "header";
export interface Presentation {
  id: number;
  title: string;
  kind: PresentationKind;
  ccli: string | null;
  slides: Slide[];
  theme: string;
  groups: SlideGroup[];
  arrangements: Arrangement[];
  arrangement: string | null;
  /** Library it is filed in; "" = by kind (Songs / Scripture / Default). */
  library: string;
  /** Writers ("Chris Tomlin | John Newton"). */
  authors: string;
  /** "© 2006 sixsteps Music …" */
  copyright: string;
  /** song tempo: the master tempo is set to it when the song goes live */
  bpm: number | null;
  /** Musical key ("E"), shown on the stage display. */
  key: string | null;
  /** Chords kept from ChordPro / OpenLyrics for a future chord chart. */
  chart: ChartSection[];
  /** Where it came from + when it was imported. */
  source: SongSource | null;
  /** Kept in step with a file in the shared folder (omitted when not shared). */
  shared?: { file: string } | null;
}
export interface ChartSection { label: string; lines: string[] }
export interface SongSource { format: SongFormat; file: string; imported_at: number }

export type MediaKind = "image" | "video" | "audio" | "input";
export interface MediaAnalysis {
  colors: string[];
  color_names: string[];
  brightness: number;
  saturation: number;
  motion: number;
  duration: number;
  tags: string[];
}
export interface MediaItem {
  id: number;
  name: string;
  path: string;
  kind: MediaKind;
  analysis?: MediaAnalysis | null;
  /** Run whenever this goes on screen as the background: lighting cue / effect, mixer scene… */
  triggers?: SlideTrigger[];
  /** Look, transition and playback (media inspector). */
  settings?: MediaSettings;
  /** Small JPEG of a video (data: URL) for bin tiles. */
  thumb?: string | null;
}
export type MediaScale = "fill" | "fit" | "stretch";
export type MediaTransition = "cut" | "dissolve" | "dip" | "zoom";
export type MediaEnd = "loop" | "hold" | "clear" | "next_slide";
export interface MediaSettings {
  brightness: number;
  contrast: number;
  saturation: number;
  hue: number;
  blur: number;
  sepia: number;
  invert: boolean;
  tint: string | null;
  tint_amount: number;
  vignette: number;
  scale: MediaScale;
  flip_h: boolean;
  flip_v: boolean;
  transition: MediaTransition;
  transition_ms: number;
  end: MediaEnd;
  start_s: number;
  end_s: number | null;
  rate: number;
  volume: number;
  fade_in_ms: number;
  fade_out_ms: number;
}
export type TextPosition = "top" | "center" | "bottom" | "lower_third";
export interface Theme {
  name: string;
  font: string;
  size: number;
  color: string;
  bold: boolean;
  uppercase: boolean;
  shadow: boolean;
  position: TextPosition;
  background_color: string;
  background_media: number | null;
  dim: number;
}
export type SceneryKind =
  | "wall" | "drape" | "riser" | "stage_deck" | "truss" | "screen"
  | "person" | "drum_kit" | "keyboard" | "guitarist" | "mic_stand" | "speaker" | "wedge" | "model" | "default_stage";
export interface VisualizerSettings {
  haze: number;
  ambient: number;
  /** Floor grid in the 3D views. */
  grid?: boolean;
  default_stage_added?: boolean;
}
export type Material = "custom" | "black_stage" | "painted_wall" | "wood" | "red_curtain" | "black_drape" | "metal_truss" | "carpet" | "led_screen" | "glass";
/** One piece of a split model (suite_core::show::ModelPart). */
export interface ModelPart {
  id: number;
  name: string;
  path: string;
  color: string;
  material: Material;
  roughness: number;
  visible: boolean;
  locked: boolean;
  /** Kept (not drawn) so a re-import leaves it out. */
  deleted: boolean;
  min: [number, number, number];
  max: [number, number, number];
  triangles: number;
}
/** src-tauri models.rs: an imported (split) STL. */
export interface ImportedPart { name: string; path: string; min: [number, number, number]; max: [number, number, number]; triangles: number; matched: number | null }
export interface ModelImport { name: string; source: string; size: [number, number, number]; parts: ImportedPart[]; merged: boolean; folder: string }
export interface Scenery {
  id: number;
  name: string;
  kind: SceneryKind;
  /** Centre of the bottom face, metres. */
  position: [number, number, number];
  /** Width, height, thickness (m). */
  size: [number, number, number];
  rotation: [number, number, number];
  color: string;
  model_path: string;
  model_unit: string;
  model_z_up: boolean;
  visible?: boolean;
  locked?: boolean;
  material?: Material;
  roughness?: number;
  /** Split model pieces (empty = the whole file as one piece). */
  parts?: ModelPart[];
}
export interface Countdown { label: string; ends_at_unix_ms: number; show_on_audience: boolean }
export interface Layers {
  media: number | null;
  audio: number | null;
  audio_loop: boolean;
  countdown: Countdown | null;
  props: number[];
  /** Note to the stage displays ("2 minutes"); Clear All leaves it. */
  stage_message?: string | null;
}

export interface TempoSettings {
  /** once you tap, songs going live don't change the tempo */
  tap_overrides_song: boolean;
  /** keyboard key for TAP ("t"); "" = none */
  tap_key: string;
  follow_midi_clock: boolean;
}
export type TempoSource = "tap" | "manual" | "song" | "cue" | "action" | "midi_clock";

export interface Show {
  name: string;
  stage: { width: number; depth: number; trim_height: number };
  profiles: FixtureProfile[];
  fixtures: Fixture[];
  groups: Group[];
  positions: PositionPreset[];
  cues: Cue[];
  dmx_outputs: DmxOutput[];
  presentations: Presentation[];
  playlist: number[];
  themes: Theme[];
  media: MediaItem[];
  media_playlists: MediaPlaylist[];
  props: Prop[];
  macros: Macro[];
  scenery: Scenery[];
  visualizer: VisualizerSettings;
  mixer: MixerConfig | null;
  effects: Effect[];
  /** effect presets the owner saved */
  effect_presets: Effect[];
  match_background: MatchSettings;
  show_page: ShowPage;
  lyric_follow: FollowSettings;
  /** Libraries the operator made; "Default", "Songs", "Scripture" always exist. */
  libraries: string[];
  ccli: CcliSettings;
  midi_triggers: MidiTrigger[];
  cue_list: CueListEntry[];
  /** Folders for recorded cues, in order (Cue.group names one). */
  cue_groups: CueGroup[];
  screens: ScreenOutput[];
  tempo: TempoSettings;
  /** Stage display layouts; empty = the built-in one. */
  stage_layouts?: StageLayout[];
}

export type Action =
  | { type: "intensity"; value: number }
  | { type: "color"; value: string }
  | { type: "gobo"; value: number }
  | { type: "position"; value: string }
  | { type: "off" }
  | { type: "effect"; value: EffectRequest }
  | { type: "stop_effects" }
  | { type: "match_background"; value: boolean };
export interface EffectRequest { preset: string; multiplier: number | null; colours: string[] }
export interface Intent { target: string; actions: Action[] }
export interface ParseOutput { intents: Intent[]; unknown: string[] }

export type Command =
  | { type: "go_slide"; presentation: number; slide: number }
  | { type: "clear_slide" }
  | { type: "set_media"; media: number | null }
  | { type: "next_slide" }
  | { type: "set_stage_message"; text: string | null }
  | { type: "previous_slide" }
  | { type: "play_audio"; audio: number | null; looped: boolean }
  | { type: "start_countdown"; label: string; seconds: number; show_on_audience: boolean }
  | { type: "clear_countdown" }
  | { type: "clear_all" }
  | { type: "set_prop"; prop: number; on: boolean }
  | { type: "clear_props" }
  | { type: "run_macro"; id: number }
  | { type: "go_cue"; cue: number }
  | { type: "release_cue" }
  | { type: "blackout"; on: boolean }
  | { type: "grand_master"; level: number }
  | { type: "clear_programmer" }
  | { type: "apply_text"; text: string }
  | { type: "apply_intents"; intents: Intent[]; unknown: string[]; source: string | null }
  | { type: "set_fixture_state"; fixtures: number[]; state: Partial<FixtureState> }
  | { type: "merge_programmer"; look: Look }
  | { type: "set_effect"; effect: number; on: boolean }
  | { type: "set_effect_size"; effect: number; size: number }
  | { type: "match_background"; on: boolean; fade_ms: number | null; groups: string[] }
  | { type: "match_frame"; look: Look; fade_ms: number | null }
  | { type: "cue_list_go" }
  | { type: "cue_list_back" }
  | { type: "cue_list_jump"; entry: number }
  | { type: "group_master"; group: string; level: number }
  | { type: "trigger_show_item"; item: number; value: number }
  | { type: "midi_input"; message: MidiMessage }
  | { type: "tap_tempo" }
  | { type: "set_bpm"; bpm: number }
  | { type: "scale_bpm"; factor: number }
  | { type: "midi_clock"; start: boolean }
  | { type: "record_cue"; name: string; fade_ms: number; group?: string }
  | { type: "delete_cue"; cue: number }
  | { type: "load_cue"; cue: number }
  | { type: "set_shared_link"; presentation: number; link: { file: string } | null }
  | { type: "update_cue"; cue: number; mode: CueUpdate }
  | { type: "release_fixture_params"; fixtures: number[]; params: string[] }
  | { type: "record_position"; name: string; aliases?: string[] }
  | { type: "move_fixture"; fixture: number; position: [number, number, number]; rotation: [number, number, number] }
  | { type: "mixer"; command: MixerCommand }
  | { type: "load_show"; show: Show }
  | { type: "replace_show"; show: Show };

export type EngineEvent =
  | { type: "show_changed" }
  | { type: "layers_changed"; layers: Layers }
  | { type: "slide_live"; presentation: number; slide: number; title: string; label: string; text: string; next?: [number, number] | null; index?: number | null }
  | { type: "slide_cleared" }
  | { type: "cue_fired"; cue: number; name: string }
  | { type: "cue_released" }
  | { type: "programmer_changed"; look: Look }
  | { type: "scene_built"; applied: string[]; issues: string[]; unknown: string[] }
  | { type: "blackout_changed"; on: boolean }
  | { type: "effects_changed"; active: number[]; sizes: EffectSize[] }
  | { type: "tempo_changed"; bpm: number; beat_phase: number; source: TempoSource }
  | { type: "cue_list_changed"; entry: number | null }
  | { type: "masters_changed"; grand_master: number; groups: GroupLevel[] }
  | { type: "midi_received"; message: MidiMessage }
  | { type: "match_background_changed"; state: MatchState | null }
  | { type: "mixer_out"; command: MixerCommand }
  | { type: "log"; level: "info" | "warn"; message: string };

export interface EngineStatus {
  active_cue: number | null;
  live_slide: [number, number] | null;
  programmer: Look;
  layers: Layers;
  show_path: string | null;
  active_effects: number[];
  effect_sizes: EffectSize[];
  grand_master: number;
  group_levels: GroupLevel[];
  blackout: boolean;
  cue_list_entry: number | null;
  bpm: number;
  /** 0..1 into the current beat, when this was read */
  beat_phase: number;
  tempo_source: TempoSource;
  match_background: MatchState | null;
  live_next?: [number, number] | null;
  live_index?: number | null;
}
export interface GroupLevel { group: string; level: number }

export type EffectRate = "master" | "fixed" | "free";
export type EffectLayer = "intensity" | "colour" | "position";
export type Waveform = "sine" | "triangle" | "ramp_up" | "ramp_down" | "square" | "step" | "random" | "smooth_random";
export type FixtureOrder = "left_to_right" | "group" | "centre_out" | "random" | "odd_even";
export type EffectDirection = "forward" | "reverse" | "bounce";
export type IntensityMode = "multiply" | "replace";
export type ColourBlend = "snap" | "fade";
export type MoveShape = "circle" | "figure8" | "pan_sweep" | "tilt_wave" | "fan" | "cross" | "ballyhoo";
export type MoveCentre = { type: "current" } | { type: "preset"; name: string };
export type LegacyEffectKind = "rainbow" | "chase" | "pulse" | "strobe" | "two_colour";
export interface Effect {
  id: number;
  name: string;
  /** off = kept but never plays */
  enabled: boolean;
  layer: EffectLayer;
  /** groups + fixtures; both empty = every light the layer can move */
  groups: string[];
  fixtures: number[];
  order: FixtureOrder;
  seed: number;
  wave: Waveform;
  /** square: part of the cycle that's on, 0..1 */
  duty: number;
  /** master = follows the tempo × multiplier; fixed = own bpm × multiplier; free = speed */
  rate: EffectRate;
  /** 1/8 … 8; ×1 = one cycle per bar (4 beats) */
  multiplier: number;
  bpm: number;
  /** cycles per second (rate "free") */
  speed: number;
  /** phase spread, fraction of a cycle (1 = 360°) */
  spread: number;
  blocks: number;
  wings: number;
  direction: EffectDirection;
  intensity_mode: IntensityMode;
  min: number;
  max: number;
  palette: Rgb[];
  blend: ColourBlend;
  shape: MoveShape;
  centre: MoveCentre;
  /** degrees */
  width: number;
  height: number;
  fade_in_ms: number;
  fade_out_ms: number;
  /** only in files from before v0.19 (upgraded on load) */
  kind?: LegacyEffectKind;
  group?: string;
  color?: Rgb;
  color2?: Rgb;
  level?: number;
}
export interface EffectPreset { name: string; aliases: string[]; effect: Effect }
export interface EffectSize { effect: number; size: number }
export type ShowItemKind =
  | { type: "cue"; cue: number }
  | { type: "effect"; effect: number }
  | { type: "grand_master" }
  | { type: "group_master"; group: string }
  | { type: "blackout" }
  | { type: "release" }
  | { type: "match_background" }
  | { type: "cue_list_go" }
  | { type: "cue_list_back" }
  | { type: "tap_tempo" };
export type MidiControlKind = "note" | "cc" | "program";
export interface MidiControl { kind: MidiControlKind; channel: number; number: number }
export interface ShowItem { id: number; kind: ShowItemKind; label: string; color: string; midi: MidiControl | null }
export interface ShowPage { items: ShowItem[] }
export type MidiMessage =
  | { type: "note_on"; channel: number; note: number; velocity: number }
  | { type: "note_off"; channel: number; note: number }
  | { type: "control_change"; channel: number; controller: number; value: number }
  | { type: "program_change"; channel: number; program: number };
export interface MidiStatus { available: string[]; connected: string[]; errors: string[] }

export interface FixtureVisual { id: number; intensity: number; color: Rgb; pan: number; tilt: number; gobo: number }
export interface VizFrame { source: "internal" | "external"; fixtures: FixtureVisual[] }
export type VizSource =
  | { type: "internal" }
  | { type: "art_net"; interface: string | null }
  | { type: "sacn"; universes: number; interface: string | null };

export interface MixerStatus {
  connected: boolean;
  config: MixerConfig | null;
  input_channels: number;
  supports_processing: boolean;
  capabilities: Capabilities | null;
  kinds: [MixerKind, string][];
}
/** Signal meters from the desk, dB (levels: dBFS, -90 = nothing; gain reduction ≥ 0). */
export interface MixerMeters { levels: number[]; gate_gr: number[]; comp_gr: number[] }
export interface MixerFeedback { address: string; value: number | null; update: ChannelUpdate | null; mix: MixParam | null }

export interface AudioDevice {
  host: string;
  name: string;
  input_channels: number;
  output_channels: number;
  sample_rate: number | null;
  is_default_input: boolean;
  is_default_output: boolean;
  matches_mixer: string | null;
}

export interface SerialPortInfo {
  name: string;
  vid: number | null;
  pid: number | null;
  product: string | null;
  serial: string | null;
  likely_dmx: boolean;
}

export interface MonitorInfo { index: number; name: string | null; width: number; height: number; x: number; y: number; scale: number }
export interface MediaSummary { id: number; name: string; kind: string; description: string }
export interface MediaRanking { picks: { id: number; reason: string }[]; target: string | null }
export interface SceneResult { engine: "offline" | "llm"; parsed: ParseOutput }
export interface AiStatus { has_api_key: boolean; model: string }

// ── Lyric Follow (Presenter: listen to the singer, advance slides)
export type FollowMode = "off" | "assist" | "auto";
export interface FollowSettings {
  mode: FollowMode;
  words_early: number;
  min_confidence: number;
  min_slide_ms: number;
  manual_hold_ms: number;
  bias_prompt: boolean;
  /** Move on word by word between transcriptions, at most one word past what was heard. */
  predict: boolean;
  /** Follow the leader to another part of the song (back to the bridge, a skipped verse…). */
  jump: boolean;
}
export interface FollowInput { device: string; channel: number; model: string; gate_db: number }
export interface FollowStatus {
  running: boolean;
  mode: FollowMode | null;
  input: FollowInput | null;
  error: string | null;
  level_db: number;
  voice: boolean;
  heard: string;
  confidence: number;
  live: [number, number] | null;
  next: [number, number] | null;
  sung_word: number | null;
  trigger_word: number | null;
  in_previous: boolean;
  ready: boolean;
  blocked: string | null;
  reason: string | null;
  latency_ms: number;
  /** The singer went somewhere else in the song: this slide (Assist: Enter takes it). */
  jump: [number, number] | null;
  /** A rehearsal recording (audio + what was heard and decided) is running. */
  recording: boolean;
}
/** Presenter › Library › ☁ Shared: the shared folder and the presentations in it. */
export interface SharedItem { file: string; title: string; kind: PresentationKind; slides: number; updated_ms: number; updated_by: string; in_show: number | null }
export interface SharedStatus { folder: string | null; items: SharedItem[]; error: string | null; computer: string }
/** "shared-sync" event: in = read the other computer's changes, out = wrote ours, conflict, error. */
export interface SharedSyncNote { title: string; direction: "in" | "out" | "conflict" | "error"; by: string; message: string | null }
export interface SpeechModel { name: string; size_mb: number; note: string; path: string; downloaded: boolean }
export interface ModelProgress { name: string; downloaded: number; total: number | null }

/** A show opened or saved on this computer (Presenter › Services). */
export interface RecentShow { path: string; name: string; used_at: number; exists: boolean; current: boolean }

// ── CCLI / SongSelect / Planning Center / MIDI triggers
export type CcliFooter = "first" | "last" | "all" | "off";
export interface CcliSettings {
  /** Copyright licence # (room screens). */
  license: string;
  /** Streaming licence # (stream output; "" = use `license`). */
  streaming_license: string;
  /** Where the notice goes on audience screens. */
  footer: CcliFooter;
  /** Where the notice goes on the stream output. */
  stream_footer: CcliFooter;
}
export type MidiAction =
  | { type: "next_slide" }
  | { type: "previous_slide" }
  | { type: "go_group"; group: string }
  | { type: "go_slide_index"; index: number }
  | { type: "go_service_item"; index: number }
  | { type: "go_slide"; presentation: number; slide: number }
  | { type: "trigger"; trigger: SlideTrigger };
export interface MidiTrigger { id: number; name: string; control: MidiControl | null; number_is_index: boolean; action: MidiAction }
export type SongFormat = "song_select" | "chord_pro" | "open_lyrics" | "pro_presenter6" | "planning_center" | "plain";
/** A section of an imported song; lines "" = a slide break the file asked for. chords = same lines with [chords] (empty = none). */
export interface SongSection { label: string; lines: string[]; chords: string[] }
/** Everything read from a song file (suite_core::presenter::song_import). */
export interface ImportedSong {
  title: string;
  sections: SongSection[];
  /** Section labels in sung order (repeats included). */
  arrangement: string[];
  arrangements: Arrangement[];
  ccli: string | null;
  authors: string[];
  copyright: string;
  /** Church licence # printed in a SongSelect footer. */
  license: string | null;
  key: string | null;
  bpm: number | null;
  time: string | null;
  format: SongFormat;
}
/** One file read by import_song_files. */
export interface ImportedFile { path: string; song: ImportedSong | null; presentation: Presentation | null; error: string | null }
/** `song-file-found` event (Downloads watcher). */
export interface FoundSong { file: ImportedFile; moved_to: string | null }
/** `ccli-download` event: a file downloaded in the in-app SongSelect window. */
export interface CcliDownload { file: string; outcome: "song" | "opened" | "failed"; error: string | null }
export interface SongWatch { enabled: boolean; folder: string | null; move_imported: boolean }
export interface SongWatchStatus { config: SongWatch; folder: string; active: boolean; error: string | null }
export interface UsageEntry {
  at: number;
  title: string;
  ccli: string | null;
  authors: string;
  copyright: string;
  show: string;
  /** Shown on the stream output (Streaming licence), not in the room. */
  stream: boolean;
}
export interface PcoStatus { signed_in: boolean; app_id: string }
export interface PcoServiceType { id: string; name: string }
export interface PcoPlan { id: string; title: string; dates: string; series: string }
export type PcoItemKind = "song" | "header" | "item" | "media";
export interface PcoItem {
  kind: PcoItemKind;
  title: string;
  key: string;
  ccli: string | null;
  authors: string;
  copyright: string;
  arrangement: string;
  lyrics: string;
  sequence: string[];
  /** arrangement tempo */
  bpm: number | null;
}
export interface PcoPlanImport { title: string; dates: string; items: PcoItem[] }

/** Lighting cue list step: several scenes (+ effects) at once, with a fade and notes. */
export interface CueListEntry { id: number; name: string; scenes: number[]; effects: number[]; fade_ms: number; notes: string }
export type ScreenKind = "audience" | "stage" | "stream";
/** A Presenter output; `theme` "" = each presentation's own theme. Display is chosen per computer. */
export interface ScreenOutput {
  id: number;
  name: string;
  kind: ScreenKind;
  theme: string;
  /** Stage screens: which of Show.stage_layouts (null = the first, or the built-in one). */
  stage_layout?: number | null;
}

// ── Stage display layouts (suite_core::presenter::stage)
export type StageItemKind = "current_slide" | "next_slide" | "title" | "key" | "clock" | "countdown" | "message" | "section_map" | "song_timer" | "notes";
export interface StageItem {
  id: number;
  kind: StageItemKind;
  /** fractions of the screen */
  x: number;
  y: number;
  w: number;
  h: number;
  /** text size, % of the screen height */
  size: number;
  color: string;
  align: TextAlign;
  bold: boolean;
  visible: boolean;
  caption: boolean;
  text: string;
  fill: string;
}
export interface StageLayout { id: number; name: string; background: string; items: StageItem[] }

// ── Patch import (suite_core::lighting::patch_import)
export type ImportField = "name" | "manufacturer" | "model" | "mode" | "universe" | "address" | "channels" | "group" | "count" | "pos_x" | "pos_y";
export interface ImportColumn { header: string; field: ImportField | null }
export interface ImportRow {
  line: number;
  name: string;
  manufacturer: string;
  model: string;
  mode: string;
  universe: number | null;
  address: number | null;
  channels: number | null;
  group: string;
  /** stage-plan position from the file (any units) */
  x: number | null;
  y: number | null;
}
export interface ParsedPatch {
  delimiter: "comma" | "tab" | "semicolon" | string;
  header_line: number;
  columns: ImportColumn[];
  rows: ImportRow[];
  skipped: [number, string][];
  notes: string[];
}
export interface Candidate { key: string; manufacturer: string; model: string; mode: string; channels: number }
export type MatchKind = "exact" | "fuzzy" | "needs_profile";
export type MatchSource = "library" | "show";
export interface RowMatch { kind: MatchKind; source: MatchSource | null; key: string | null; label: string; score: number; footprint: number; note: string }
export interface PreviewRow {
  row: ImportRow;
  matched: RowMatch;
  universe: number;
  address: number;
  address_assigned: boolean;
  overlaps_file: string[];
  overlaps_patch: string[];
  past_end: boolean;
}
export interface ImportPreview { parsed: ParsedPatch; rows: PreviewRow[] }
