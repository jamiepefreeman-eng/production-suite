//! Fixture profiles, patched fixtures, groups and position presets.

use super::Rgb;

/// What a single DMX channel of a fixture does.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
pub enum Attr {
    Dimmer,
    Red,
    Green,
    Blue,
    White,
    Amber,
    Uv,
    Pan,
    PanFine,
    Tilt,
    TiltFine,
    ColorWheel,
    Gobo,
    GoboRotation,
    Prism,
    Focus,
    Shutter,
    Strobe,
    Speed,
    Control,
    Unused,
    // Added with the fixture library (v0.4):
    DimmerFine,
    Cyan,
    Magenta,
    Yellow,
    Lime,
    Zoom,
    Iris,
    Frost,
    ColorTemp,
    Effect,
    /// Anything else (see the channel's `name`).
    Other,
}

impl Attr {
    /// Every attribute, in the order the profile editor lists them.
    pub const ALL: [Attr; 32] = [
        Attr::Dimmer, Attr::DimmerFine, Attr::Red, Attr::Green, Attr::Blue, Attr::White, Attr::Amber, Attr::Uv, Attr::Lime,
        Attr::Cyan, Attr::Magenta, Attr::Yellow, Attr::ColorWheel, Attr::ColorTemp, Attr::Pan, Attr::PanFine, Attr::Tilt,
        Attr::TiltFine, Attr::Speed, Attr::Gobo, Attr::GoboRotation, Attr::Prism, Attr::Focus, Attr::Zoom, Attr::Iris,
        Attr::Frost, Attr::Shutter, Attr::Strobe, Attr::Effect, Attr::Control, Attr::Other, Attr::Unused,
    ];

    /// The snake_case name used in show files ("gobo_rotation").
    pub fn key(&self) -> &'static str {
        match self {
            Attr::Dimmer => "dimmer",
            Attr::Red => "red",
            Attr::Green => "green",
            Attr::Blue => "blue",
            Attr::White => "white",
            Attr::Amber => "amber",
            Attr::Uv => "uv",
            Attr::Pan => "pan",
            Attr::PanFine => "pan_fine",
            Attr::Tilt => "tilt",
            Attr::TiltFine => "tilt_fine",
            Attr::ColorWheel => "color_wheel",
            Attr::Gobo => "gobo",
            Attr::GoboRotation => "gobo_rotation",
            Attr::Prism => "prism",
            Attr::Focus => "focus",
            Attr::Shutter => "shutter",
            Attr::Strobe => "strobe",
            Attr::Speed => "speed",
            Attr::Control => "control",
            Attr::Unused => "unused",
            Attr::DimmerFine => "dimmer_fine",
            Attr::Cyan => "cyan",
            Attr::Magenta => "magenta",
            Attr::Yellow => "yellow",
            Attr::Lime => "lime",
            Attr::Zoom => "zoom",
            Attr::Iris => "iris",
            Attr::Frost => "frost",
            Attr::ColorTemp => "color_temp",
            Attr::Effect => "effect",
            Attr::Other => "other",
        }
    }

    pub fn from_key(k: &str) -> Option<Attr> {
        Attr::ALL.iter().find(|a| a.key() == k).cloned()
    }
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ChannelDef {
    pub attr: Attr,
    /// Label from the fixture library ("Pan fine", "Macro"); empty for hand-made profiles.
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "String::is_empty"))]
    pub name: String,
    /// Value sent when nothing in the look controls this channel
    /// (e.g. shutter open = 255 on many movers).
    pub default: u8,
}

#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
pub enum FixtureKind {
    Wash,
    Par,
    /// Small floor/wall uplighter (LED puck).
    Puck,
    Strip,
    MovingSpot,
    MovingWash,
    Generic,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ColorSlot {
    pub name: String,
    pub dmx: u8,
    pub rgb: Rgb,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct FixtureProfile {
    pub id: String,
    pub manufacturer: String,
    pub model: String,
    pub mode: String,
    pub kind: FixtureKind,
    pub channels: Vec<ChannelDef>,
    /// DMX value for gobo 1, 2, 3 … (index 0 = open).
    pub gobo_slots: Vec<u8>,
    /// Color wheel slots for fixtures without RGB mixing.
    pub color_wheel: Vec<ColorSlot>,
    /// Pan / tilt range in degrees, for the Visualizer.
    pub pan_range: f32,
    pub tilt_range: f32,
    /// Beam angle in degrees, for the Visualizer.
    pub beam_angle: f32,
    /// True when the profile was entered from memory/guesswork and must be
    /// checked against the fixture manual before a show.
    pub needs_verification: bool,
    /// Placeholder made by a patch import when no profile matched: generic channels of the file's
    /// footprint so the addresses stay reserved. Shown as "needs profile" until edited or replaced.
    #[cfg_attr(feature = "serde", serde(default))]
    pub needs_profile: bool,
}

impl FixtureProfile {
    pub fn footprint(&self) -> u16 {
        self.channels.len() as u16
    }

    /// 0-based offset of the first channel with this attribute.
    pub fn offset(&self, attr: &Attr) -> Option<u16> {
        self.channels.iter().position(|c| &c.attr == attr).map(|i| i as u16)
    }

    pub fn has(&self, attr: &Attr) -> bool {
        self.offset(attr).is_some()
    }

    pub fn has_cmy(&self) -> bool {
        self.has(&Attr::Cyan) && self.has(&Attr::Magenta) && self.has(&Attr::Yellow)
    }

    pub fn has_rgb(&self) -> bool {
        self.has(&Attr::Red) && self.has(&Attr::Green) && self.has(&Attr::Blue)
    }

    pub fn is_moving(&self) -> bool {
        self.has(&Attr::Pan) || self.has(&Attr::Tilt)
    }
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Fixture {
    pub id: u32,
    pub name: String,
    pub profile_id: String,
    pub universe: u16,
    /// 1-based DMX start address.
    pub address: u16,
    /// Stage position in metres: x = stage left/right, y = height, z = upstage(-)/downstage(+).
    pub position: [f32; 3],
    /// Mounting rotation in degrees (x, y, z), applied to a beam that points straight
    /// up (+y) at 0,0,0. Hung fixtures pointing down are x = 180; a front-of-house
    /// fixture aimed back at the stage is about x = -135.
    pub rotation: [f32; 3],
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Group {
    pub name: String,
    /// What the group is for (decides e.g. whether it follows "match background").
    /// `None` = guessed from the name ([`GroupRole::guess`]).
    #[cfg_attr(feature = "serde", serde(default))]
    pub role: Option<GroupRole>,
    /// Other ways people say it: "front spots", "fronts", "front wash" …
    pub aliases: Vec<String>,
    pub fixtures: Vec<u32>,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PanTilt {
    pub fixture: u32,
    /// Normalised 0..1 (0.5 = centre of travel).
    pub pan: f32,
    pub tilt: f32,
}

/// A stored focus point such as "Centre Stage" or "Pulpit".
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PositionPreset {
    pub name: String,
    pub aliases: Vec<String>,
    pub values: Vec<PanTilt>,
}

/// What a group of lights is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
pub enum GroupRole {
    /// Stage colour (the default).
    #[default]
    Stage,
    BackWall,
    Side,
    /// Room / audience lighting.
    House,
    /// Lights the people on stage (faces must stay lit and white).
    FrontWash,
    /// Followspots / specials on a person.
    Spot,
    /// Moving heads, strobes, lasers…
    Effects,
}

impl GroupRole {
    pub const ALL: [GroupRole; 7] =
        [GroupRole::Stage, GroupRole::BackWall, GroupRole::Side, GroupRole::House, GroupRole::FrontWash, GroupRole::Spot, GroupRole::Effects];

    /// A sensible role from a group's name ("Front Wash" → front wash, "House Lights" → house).
    pub fn guess(name: &str) -> GroupRole {
        let n = name.to_lowercase();
        let has = |w: &[&str]| w.iter().any(|x| n.contains(x));
        if has(&["house", "audience", "room", "congregation"]) {
            GroupRole::House
        } else if has(&["front", "face", "key light", "keylight", "podium", "pulpit"]) {
            GroupRole::FrontWash
        } else if has(&["follow", "spot", "special"]) {
            GroupRole::Spot
        } else if has(&["back wall", "backwall", "curtain", "cyc", "backdrop", "upstage"]) {
            GroupRole::BackWall
        } else if has(&["side"]) {
            GroupRole::Side
        } else if has(&["mover", "moving", "effect", "strobe", "laser", "beam"]) {
            GroupRole::Effects
        } else {
            GroupRole::Stage
        }
    }

    /// Does a group with this role follow "match background" unless told otherwise?
    /// House lights, the front wash and spots light people, so they stay as they are.
    pub fn follows_background(self) -> bool {
        !matches!(self, GroupRole::House | GroupRole::FrontWash | GroupRole::Spot)
    }
}

impl Group {
    pub fn role(&self) -> GroupRole {
        self.role.unwrap_or_else(|| GroupRole::guess(&self.name))
    }
}
