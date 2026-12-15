//! Presenter: songs, scripture and announcements as slides, and the
//! cross-module triggers a slide can fire when it goes live.

pub mod lyrics;

pub use lyrics::parse_lyrics;

/// A file in the media bin. Paths are absolute on the computer that added them.
pub mod follow;
pub mod shared;
pub mod song_import;
pub mod songselect;
pub mod stage;
mod xmlish;
pub use song_import::{ImportedSong, SongFormat, SongSection};
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct MediaItem {
    pub id: u32,
    pub name: String,
    pub path: String,
    pub kind: MediaKind,
    /// What the picture looks like (filled in by the app; used by the AI media search).
    #[cfg_attr(feature = "serde", serde(default))]
    pub analysis: Option<MediaAnalysis>,
    /// Run whenever this goes on screen as the background (lighting cue / effect, mixer scene…),
    /// whether from the bin or a slide's media cue.
    #[cfg_attr(feature = "serde", serde(default))]
    pub triggers: Vec<SlideTrigger>,
    /// Look, transition and playback (the media inspector).
    #[cfg_attr(feature = "serde", serde(default))]
    pub settings: MediaSettings,
    /// Small JPEG of a video's first moments (data: URL) so bin tiles don't each need a video player.
    #[cfg_attr(feature = "serde", serde(default))]
    pub thumb: Option<String>,
}

/// How a media item looks and plays (Presenter › media bin › inspector). Applied wherever it is shown
/// playing (outputs, Live preview, Visualizer screens); the engine only uses `end` = next slide.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct MediaSettings {
    /// 1 = as is (0..2).
    pub brightness: f32,
    pub contrast: f32,
    /// 0 = black and white.
    pub saturation: f32,
    /// Colour shift in degrees (-180..180).
    pub hue: f32,
    /// Softness, % of the picture height (0..5).
    pub blur: f32,
    /// 0..1
    pub sepia: f32,
    pub invert: bool,
    /// Colour wash over the picture ("#rrggbb").
    pub tint: Option<String>,
    /// 0..1
    pub tint_amount: f32,
    /// Darker edges, 0..1.
    pub vignette: f32,
    pub scale: MediaScale,
    pub flip_h: bool,
    pub flip_v: bool,
    /// How it comes on (and goes off) screen.
    pub transition: MediaTransition,
    pub transition_ms: u32,
    /// What a video does at its end (or `end_s`).
    pub end: MediaEnd,
    /// Start / end points in seconds (trim).
    pub start_s: f32,
    pub end_s: Option<f32>,
    /// Playback speed (0.25..2).
    pub rate: f32,
    /// Sound, 0 = muted (heard from the main window only, like the audio layer).
    pub volume: f32,
    /// Fade up from black when it starts / down before it ends (not while looping), ms.
    pub fade_in_ms: u32,
    pub fade_out_ms: u32,
}

impl Default for MediaSettings {
    fn default() -> Self {
        Self {
            brightness: 1.0,
            contrast: 1.0,
            saturation: 1.0,
            hue: 0.0,
            blur: 0.0,
            sepia: 0.0,
            invert: false,
            tint: None,
            tint_amount: 0.0,
            vignette: 0.0,
            scale: MediaScale::Fill,
            flip_h: false,
            flip_v: false,
            transition: MediaTransition::Dissolve,
            transition_ms: 500,
            end: MediaEnd::Loop,
            start_s: 0.0,
            end_s: None,
            rate: 1.0,
            volume: 0.0,
            fade_in_ms: 0,
            fade_out_ms: 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
pub enum MediaScale {
    /// Cover the screen (may crop the edges).
    #[default]
    Fill,
    /// Whole picture visible (may leave bars).
    Fit,
    Stretch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
pub enum MediaTransition {
    Cut,
    #[default]
    Dissolve,
    /// Through black.
    Dip,
    /// Dissolve with a gentle push in.
    Zoom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
pub enum MediaEnd {
    #[default]
    Loop,
    /// Stop on the last frame.
    Hold,
    /// Take it off screen.
    Clear,
    /// Go to the next slide in the running order.
    NextSlide,
}

/// Colours, brightness and motion of an image / video, measured from a few frames.
#[derive(Debug, Clone, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct MediaAnalysis {
    /// Main colours, most common first ("#rrggbb").
    pub colors: Vec<String>,
    /// Plain-language colour names ("orange", "deep blue").
    pub color_names: Vec<String>,
    /// 0..1
    pub brightness: f32,
    /// 0..1
    pub saturation: f32,
    /// 0..1: how much the picture changes between frames (0 for stills).
    pub motion: f32,
    /// Seconds (0 for stills).
    pub duration: f32,
    /// Words for searching: "warm", "fast", "dark", "bokeh"…
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
pub enum MediaKind {
    Image,
    Video,
    Audio,
    /// Live camera / capture card / NDI-as-webcam; `path` holds the device name.
    Input,
}

impl MediaKind {
    /// From a file extension, for files added to the bin.
    pub fn from_path(path: &str) -> Option<MediaKind> {
        let ext = path.rsplit('.').next()?.to_lowercase();
        match ext.as_str() {
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" => Some(MediaKind::Image),
            "mp4" | "mov" | "m4v" | "webm" => Some(MediaKind::Video),
            "mp3" | "wav" | "m4a" | "aac" | "ogg" | "flac" => Some(MediaKind::Audio),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
pub enum TextPosition {
    Top,
    #[default]
    Center,
    Bottom,
    /// Small text in a band at the bottom (stream / sermon notes look).
    LowerThird,
}

/// How slides look: text style and background. Presentations pick one by name.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct Theme {
    pub name: String,
    pub font: String,
    /// 1.0 = normal size.
    pub size: f32,
    /// CSS colour, e.g. "#ffffff".
    pub color: String,
    pub bold: bool,
    pub uppercase: bool,
    pub shadow: bool,
    pub position: TextPosition,
    /// CSS colour behind everything.
    pub background_color: String,
    /// Image or video from the media bin, drawn over `background_color`.
    pub background_media: Option<u32>,
    /// 0..1 darkening over the background so text stays readable.
    pub dim: f32,
}

impl Default for Theme {
    fn default() -> Self {
        Theme {
            name: "Default".into(),
            font: "Inter".into(),
            size: 1.0,
            color: "#ffffff".into(),
            bold: true,
            uppercase: false,
            shadow: true,
            position: TextPosition::Center,
            // No colour: the output stays see-through (black on a projector, keyable on a stream)
            // until a background is put up.
            background_color: String::new(),
            background_media: None,
            dim: 0.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
pub enum PresentationKind {
    Song,
    Scripture,
    #[default]
    Announcement,
    Media,
    /// A divider in the service order ("Main Show", "Post Show"); has no slides.
    Header,
}

/// What a slide does to the other modules when it goes live.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(tag = "type", rename_all = "snake_case"))]
pub enum SlideTrigger {
    LightingCue { cue: u32 },
    /// Run a plain-language lighting sentence through the AI parser.
    LightingText { text: String },
    Blackout,
    Mixer { command: crate::mixer::MixerCommand },
    /// Put media from the bin on the background layer (`None` clears it).
    Media { media: Option<u32> },
    /// Start (or stop, with `None`) audio from the bin.
    Audio { audio: Option<u32>, looped: bool },
    /// Show or hide a prop (logo, lower-third graphic…).
    Prop { prop: u32, on: bool },
    /// Run a macro (a saved list of these actions).
    Macro { id: u32 },
    /// Clear one presentation layer (or everything).
    Clear { layer: ClearLayer },
    /// Start or stop a lighting effect (rainbow, chase…).
    Effect { effect: u32, on: bool },
    /// Set the master tempo (BPM).
    Tempo { bpm: f32 },
    /// Lights follow the background on / off (fade; only these groups when given).
    MatchBackground {
        on: bool,
        #[cfg_attr(feature = "serde", serde(default))]
        fade_ms: Option<u32>,
        #[cfg_attr(feature = "serde", serde(default))]
        groups: Vec<String>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
pub enum ClearLayer {
    /// Slide, media, audio, props and timer.
    All,
    Slide,
    Media,
    Audio,
    Props,
    Timer,
    /// Release the lighting cue.
    Lights,
}

/// A song section ("Verse 1", "Chorus") with its colour. Slides belong to a
/// group by their `label`; groups listed here add colours and extra names.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct SlideGroup {
    pub name: String,
    /// CSS colour.
    pub color: String,
}

/// An order to play the groups in ("Intro, Verse 1, Chorus, Verse 2, Chorus, Bridge…").
/// Several can be saved per song (ProPresenter-style versions).
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Arrangement {
    pub name: String,
    pub sequence: Vec<String>,
}

/// An overlay shown on top of slides until hidden: logo bug, lower-third graphic, text.
/// Position and size are fractions of the screen (0..1).
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct Prop {
    pub id: u32,
    pub name: String,
    /// Image / video from the media bin.
    pub media: Option<u32>,
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// Text colour.
    pub color: String,
    /// Box colour behind the text (CSS, may be transparent).
    pub background: String,
}

impl Default for Prop {
    fn default() -> Self {
        Prop {
            id: 0,
            name: "Prop".into(),
            media: None,
            text: String::new(),
            x: 0.03,
            y: 0.04,
            w: 0.14,
            h: 0.1,
            color: "#ffffff".into(),
            background: "#00000000".into(),
        }
    }
}

/// One button that does several things.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Macro {
    pub id: u32,
    pub name: String,
    pub color: String,
    pub actions: Vec<SlideTrigger>,
}

/// A folder in the media bin.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct MediaPlaylist {
    pub name: String,
    pub items: Vec<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
pub enum TextAlign {
    Left,
    #[default]
    Center,
    Right,
}

/// This slide's own text formatting. Every `None` follows the presentation's theme.
#[derive(Debug, Clone, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct TextStyle {
    pub font: Option<String>,
    pub size: Option<f32>,
    pub color: Option<String>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub uppercase: Option<bool>,
    pub shadow: Option<bool>,
    pub position: Option<TextPosition>,
    pub align: Option<TextAlign>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
pub enum ElementKind {
    /// A text box.
    #[default]
    Text,
    /// Image, video or live input from the media bin.
    Media,
    /// A coloured box (also takes text).
    Shape,
}

/// Something placed on one slide: text box, picture, video, live feed, shape.
/// Position and size are fractions of the frame (0..1, from the top-left).
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct SlideElement {
    pub id: u32,
    pub kind: ElementKind,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub text: String,
    pub media: Option<u32>,
    pub font: String,
    /// Text height as % of the frame height.
    pub size: f32,
    pub color: String,
    pub bold: bool,
    pub italic: bool,
    pub align: TextAlign,
    /// CSS colour behind the element; "" = none.
    pub background: String,
    /// Corner rounding, % of the element's height.
    pub radius: f32,
    pub opacity: f32,
}

impl Default for SlideElement {
    fn default() -> Self {
        SlideElement {
            id: 0,
            kind: ElementKind::Text,
            x: 0.3,
            y: 0.4,
            w: 0.4,
            h: 0.2,
            text: String::new(),
            media: None,
            font: "Inter".into(),
            size: 6.0,
            color: "#ffffff".into(),
            bold: false,
            italic: false,
            align: TextAlign::Center,
            background: String::new(),
            radius: 0.0,
            opacity: 1.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Slide {
    pub id: u32,
    /// Section label: "Verse 1", "Chorus", "John 3:16".
    pub label: String,
    pub text: String,
    pub triggers: Vec<SlideTrigger>,
    /// Formatting for this slide's text (overrides the theme).
    #[cfg_attr(feature = "serde", serde(default))]
    pub style: TextStyle,
    /// Text boxes, pictures, videos and live feeds placed on this slide.
    #[cfg_attr(feature = "serde", serde(default))]
    pub elements: Vec<SlideElement>,
}

#[derive(Debug, Clone, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Presentation {
    pub id: u32,
    pub title: String,
    pub kind: PresentationKind,
    /// CCLI song number, for reporting.
    pub ccli: Option<String>,
    pub slides: Vec<Slide>,
    /// Name of a theme in the UI (fonts/background); styling lives in the front end.
    pub theme: String,
    /// Extra / recoloured groups (slides belong to a group by label).
    #[cfg_attr(feature = "serde", serde(default))]
    pub groups: Vec<SlideGroup>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub arrangements: Vec<Arrangement>,
    /// Arrangement in use; `None` = slides in their written order.
    #[cfg_attr(feature = "serde", serde(default))]
    pub arrangement: Option<String>,
    /// Which library it is filed in; empty = by kind (songs → "Songs", scripture → "Scripture",
    /// everything else → "Default").
    #[cfg_attr(feature = "serde", serde(default))]
    pub library: String,
    /// Writers, as SongSelect / Planning Center list them ("Chris Tomlin | John Newton").
    #[cfg_attr(feature = "serde", serde(default))]
    pub authors: String,
    /// Copyright line ("© 2006 sixsteps Music …"), shown with the CCLI licence on the slides.
    #[cfg_attr(feature = "serde", serde(default))]
    pub copyright: String,
    /// Song tempo: when the song goes live the master tempo is set to it (lights' effects follow).
    #[cfg_attr(feature = "serde", serde(default))]
    pub bpm: Option<f32>,
    /// Musical key ("E", "Bb"), from ChordPro / OpenLyrics / the review screen; shown on the stage display.
    #[cfg_attr(feature = "serde", serde(default))]
    pub key: Option<String>,
    /// Chords kept from a ChordPro / OpenLyrics file for a future chord chart (not shown on lyric slides).
    #[cfg_attr(feature = "serde", serde(default))]
    pub chart: Vec<ChartSection>,
    /// Where the song came from (SongSelect file, ChordPro…) and when it was imported.
    #[cfg_attr(feature = "serde", serde(default))]
    pub source: Option<SongSource>,
    /// Kept in step with a file in the shared folder (made on another computer, or shared from here).
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub shared: Option<shared::SharedLink>,
}

/// One section of a chord chart, lines in ChordPro style ("[G]Amazing [D]grace"); "" = slide break.
#[derive(Debug, Clone, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ChartSection {
    pub label: String,
    pub lines: Vec<String>,
}

/// How a song got into the library.
#[derive(Debug, Clone, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct SongSource {
    pub format: SongFormat,
    /// File name it was read from ("" for pasted text).
    pub file: String,
    /// Unix ms (set by the app; 0 = unknown).
    pub imported_at: u64,
}

impl Presentation {
    /// The library this is shown in.
    pub fn library_name(&self) -> &str {
        if !self.library.is_empty() {
            return &self.library;
        }
        match self.kind {
            PresentationKind::Song => "Songs",
            PresentationKind::Scripture => "Scripture",
            _ => "Default",
        }
    }

    pub fn slide(&self, id: u32) -> Option<&Slide> {
        self.slides.iter().find(|s| s.id == id)
    }

    pub fn slide_mut(&mut self, id: u32) -> Option<&mut Slide> {
        self.slides.iter_mut().find(|s| s.id == id)
    }
}

#[cfg(test)]
mod library_tests {
    #[test]
    fn library_by_kind_unless_filed() {
        let mut p = crate::presenter::lyrics::parse_lyrics(1, "Song", "a\nb", 2);
        assert_eq!(p.library_name(), "Songs");
        p.library = "Christmas".into();
        assert_eq!(p.library_name(), "Christmas");
    }
}
