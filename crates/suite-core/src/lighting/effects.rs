//! The effects engine: moving looks the engine plays on top of cues and the programmer.
//!
//! An effect works on ONE attribute layer — intensity, colour or position (pan/tilt) — of a set of
//! lights. A waveform runs once per cycle; each light gets a phase offset from its place in the
//! order (left → right, group order, centre-out or a seeded random order), shaped by blocks
//! (N lights together), wings (mirrored from the centre) and direction (forward, reverse, bounce).
//!
//! * Intensity multiplies the look's level (or replaces it) between `min` and `max`.
//! * Colour replaces the colour with a point on the `palette` (snap or fade between colours).
//! * Position moves pan/tilt around a centre (the current position or a stored one) by
//!   `width` × `height` degrees, in a shape (circle, figure 8, sweeps, fan, cross, ballyhoo).
//!
//! Everything is a pure function of the cycle count, so every window and the DMX thread agree.
//! The engine owns on/off, fade in/out and the live "size" (how much of the effect is applied).

use super::look::Look;
use super::Rgb;
use crate::show::Show;
use std::f32::consts::TAU;

/// The kind of effect files from before v0.19 stored. Read once and turned into the new model
/// ([`Effect::upgrade`]); never written again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
pub enum LegacyKind {
    Rainbow,
    Chase,
    Pulse,
    Strobe,
    TwoColour,
}

/// Which attribute an effect drives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
pub enum EffectLayer {
    #[default]
    Intensity,
    Colour,
    Position,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
pub enum Waveform {
    #[default]
    Sine,
    Triangle,
    RampUp,
    RampDown,
    /// On for `duty` of the cycle.
    Square,
    /// One light (or block) at a time: on for 1/N of the cycle.
    Step,
    /// A new random level every cycle.
    Random,
    /// Random levels that glide into each other.
    SmoothRandom,
}

impl Waveform {
    pub const ALL: [Waveform; 8] = [
        Waveform::Sine,
        Waveform::Triangle,
        Waveform::RampUp,
        Waveform::RampDown,
        Waveform::Square,
        Waveform::Step,
        Waveform::Random,
        Waveform::SmoothRandom,
    ];
}

/// The order the phase runs through the lights.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
pub enum FixtureOrder {
    /// Stage left to right (by the fixture's x position).
    #[default]
    LeftToRight,
    /// The order the lights are listed in their group(s).
    Group,
    /// From the middle outwards (pairs either side together).
    CentreOut,
    /// A shuffled order (the same every time for the same `seed`).
    Random,
    /// Every other light (left to right): odds, then evens, half a cycle apart at full spread.
    OddEven,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
pub enum Direction {
    #[default]
    Forward,
    Reverse,
    /// There and back again.
    Bounce,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
pub enum IntensityMode {
    /// Scale the look's level (a light at 50 % breathes between 0 and 50 %).
    #[default]
    Multiply,
    /// Ignore the look's level.
    Replace,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
pub enum ColourBlend {
    /// Jump from colour to colour.
    Snap,
    /// Fade smoothly between neighbouring colours.
    #[default]
    Fade,
}

/// Shape of a position (pan/tilt) effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
pub enum MoveShape {
    #[default]
    Circle,
    Figure8,
    /// Pan side to side (follows the waveform).
    PanSweep,
    /// Tilt up and down (follows the waveform).
    TiltWave,
    /// Beams spread out from the centre and close again.
    Fan,
    /// Left and right halves sweep across each other.
    Cross,
    /// Big, irregular-looking sweeps.
    Ballyhoo,
}

/// Where a position effect moves around.
#[derive(Debug, Clone, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(tag = "type", rename_all = "snake_case"))]
pub enum MoveCentre {
    /// Wherever the lights are pointing (cue / programmer); centre of travel if nothing set.
    #[default]
    Current,
    /// A stored position preset ("Centre Stage").
    Preset { name: String },
}

/// What sets an effect's speed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
pub enum EffectRate {
    /// The master tempo × `multiplier` (tap tempo, song BPM…). One cycle = one bar (4 beats) at ×1.
    #[default]
    Master,
    /// Its own BPM (`bpm` × `multiplier`), whatever the master tempo is.
    Fixed,
    /// Not tied to a tempo: `speed` cycles per second.
    Free,
}

/// Multipliers offered in the UI (1/8 … 8).
pub const MULTIPLIERS: [f32; 7] = [0.125, 0.25, 0.5, 1.0, 2.0, 4.0, 8.0];
/// Beats in one effect cycle at ×1 (a bar of 4/4).
pub const BEATS_PER_CYCLE: f64 = 4.0;
/// Pan / tilt range assumed when a profile doesn't say.
const DEFAULT_PAN_RANGE: f32 = 540.0;
const DEFAULT_TILT_RANGE: f32 = 270.0;

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct Effect {
    pub id: u32,
    pub name: String,
    /// Off = kept in the show but never plays.
    pub enabled: bool,
    pub layer: EffectLayer,

    // ── Which lights, in which order ──
    /// Group names. With no groups and no fixtures the effect plays on every light it can.
    pub groups: Vec<String>,
    pub fixtures: Vec<u32>,
    pub order: FixtureOrder,
    /// Seed for the random order and the random waveforms.
    pub seed: u32,

    // ── Timing ──
    pub wave: Waveform,
    /// Square wave: part of the cycle that's "on" (0..1).
    pub duty: f32,
    pub rate: EffectRate,
    /// ×1/8 … ×8 on the master / fixed tempo (1 = one cycle per bar).
    pub multiplier: f32,
    /// Tempo when `rate` is Fixed.
    pub bpm: f32,
    /// Cycles per second when `rate` is Free.
    pub speed: f32,
    /// Phase spread across the lights as a fraction of a cycle (1 = 360°).
    pub spread: f32,
    /// N lights move together (1 = each on its own).
    pub blocks: u32,
    /// Mirror from the centre (2 = two wings; 1 = off).
    pub wings: u32,
    pub direction: Direction,

    // ── Intensity ──
    pub intensity_mode: IntensityMode,
    /// Levels 0..1 the wave moves between. `max` is also the brightness of colour effects on lights
    /// that had no level.
    pub min: f32,
    pub max: f32,

    // ── Colour ── (an intensity effect uses the first colour, if any, as its colour)
    pub palette: Vec<Rgb>,
    pub blend: ColourBlend,

    // ── Position ──
    pub shape: MoveShape,
    pub centre: MoveCentre,
    /// Size of the movement in degrees.
    pub width: f32,
    pub height: f32,

    /// Fade in / out when the effect starts / stops (ms).
    pub fade_in_ms: u32,
    pub fade_out_ms: u32,

    // ── Read from older show files only ──
    #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
    pub kind: Option<LegacyKind>,
    #[cfg_attr(feature = "serde", serde(skip_serializing_if = "String::is_empty"))]
    pub group: String,
    #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
    pub color: Option<Rgb>,
    #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
    pub color2: Option<Rgb>,
    #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
    pub level: Option<f32>,
}

impl Default for Effect {
    fn default() -> Self {
        Effect {
            id: 0,
            name: "Effect".into(),
            enabled: true,
            layer: EffectLayer::Intensity,
            groups: Vec::new(),
            fixtures: Vec::new(),
            order: FixtureOrder::LeftToRight,
            seed: 1,
            wave: Waveform::Sine,
            duty: 0.5,
            rate: EffectRate::Master,
            multiplier: 1.0,
            bpm: 120.0,
            speed: 0.25,
            spread: 1.0,
            blocks: 1,
            wings: 1,
            direction: Direction::Forward,
            intensity_mode: IntensityMode::Multiply,
            min: 0.0,
            max: 1.0,
            palette: Vec::new(),
            blend: ColourBlend::Fade,
            shape: MoveShape::Circle,
            centre: MoveCentre::Current,
            width: 60.0,
            height: 30.0,
            fade_in_ms: 0,
            fade_out_ms: 0,
            kind: None,
            group: String::new(),
            color: None,
            color2: None,
            level: None,
        }
    }
}

/// The colour wheel as a palette (fade through it with a ramp = hue rotate).
pub fn rainbow() -> Vec<Rgb> {
    (0..6).map(|i| hue(i as f32 / 6.0)).collect()
}

impl Effect {
    /// Turn an effect from an older show file (`kind`, `group`, `color`, `color2`, `level`) into the
    /// current model, keeping how it looked. Does nothing to current effects.
    pub fn upgrade(&mut self) {
        if !self.group.is_empty() {
            let g = std::mem::take(&mut self.group);
            if !self.groups.contains(&g) {
                self.groups.push(g);
            }
        }
        let Some(kind) = self.kind.take() else {
            self.color = None;
            self.color2 = None;
            self.level = None;
            return;
        };
        let c1 = self.color.take().unwrap_or(Rgb::new(1.0, 0.0, 0.0));
        let c2 = self.color2.take().unwrap_or(Rgb::new(0.0, 0.0, 1.0));
        self.max = self.level.take().unwrap_or(1.0).clamp(0.0, 1.0);
        self.min = 0.0;
        // The old effects set the level outright.
        self.intensity_mode = IntensityMode::Replace;
        match kind {
            LegacyKind::Rainbow => {
                self.layer = EffectLayer::Colour;
                self.wave = Waveform::RampUp;
                self.palette = rainbow();
                self.blend = ColourBlend::Fade;
            }
            LegacyKind::TwoColour => {
                self.layer = EffectLayer::Colour;
                self.wave = Waveform::Square;
                self.duty = 0.5;
                self.palette = vec![c1, c2];
                self.blend = ColourBlend::Snap;
            }
            LegacyKind::Chase => {
                self.layer = EffectLayer::Intensity;
                self.wave = Waveform::Step;
                self.spread = 1.0;
                self.palette = vec![c1];
            }
            LegacyKind::Pulse => {
                self.layer = EffectLayer::Intensity;
                self.wave = Waveform::Sine;
                self.palette = vec![c1];
            }
            LegacyKind::Strobe => {
                self.layer = EffectLayer::Intensity;
                self.wave = Waveform::Square;
                self.duty = 0.15;
                self.palette = vec![c1];
            }
        }
    }
}

/// Hue 0..1 → full-saturation colour.
pub fn hue(h: f32) -> Rgb {
    let h = h.rem_euclid(1.0) * 6.0;
    let x = 1.0 - (h % 2.0 - 1.0).abs();
    let (r, g, b) = match h as u32 {
        0 => (1.0, x, 0.0),
        1 => (x, 1.0, 0.0),
        2 => (0.0, 1.0, x),
        3 => (0.0, x, 1.0),
        4 => (x, 0.0, 1.0),
        _ => (1.0, 0.0, x),
    };
    Rgb::new(r, g, b)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn lerp_rgb(a: Rgb, b: Rgb, t: f32) -> Rgb {
    Rgb::new(lerp(a.r, b.r, t), lerp(a.g, b.g, t), lerp(a.b, b.b, t))
}

/// Small deterministic hash → 0..1 (no `rand` in the core).
fn hash01(seed: u32, a: u32, b: i64) -> f32 {
    let mut x = (seed as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (a as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F)
        ^ (b as u64).wrapping_mul(0x1656_67B1_9E37_79F9);
    x ^= x >> 33;
    x = x.wrapping_mul(0xFF51_AFD7_ED55_8CCD);
    x ^= x >> 33;
    x = x.wrapping_mul(0xC4CE_B9FE_1A85_EC53);
    x ^= x >> 33;
    (x >> 40) as f32 / (1u64 << 24) as f32
}

/// The waveform's value 0..1 at `x` cycles (the whole count matters for the random ones).
/// `slots` = how many separate lights / blocks the phase runs through (for Step);
/// `slot` = this one (for the random waves).
pub fn wave_value(wave: Waveform, x: f64, duty: f32, slots: usize, seed: u32, slot: u32) -> f32 {
    let p = x.rem_euclid(1.0) as f32;
    match wave {
        Waveform::Sine => 0.5 - 0.5 * (p * TAU).cos(),
        Waveform::Triangle => {
            if p < 0.5 {
                p * 2.0
            } else {
                2.0 - p * 2.0
            }
        }
        Waveform::RampUp => p,
        Waveform::RampDown => 1.0 - p,
        Waveform::Square => {
            if p < duty.clamp(0.0, 1.0) {
                1.0
            } else {
                0.0
            }
        }
        Waveform::Step => {
            if p < 1.0 / slots.max(1) as f32 {
                1.0
            } else {
                0.0
            }
        }
        Waveform::Random => hash01(seed, slot, x.floor() as i64),
        Waveform::SmoothRandom => {
            let n = x.floor() as i64;
            let (a, b) = (hash01(seed, slot, n), hash01(seed, slot, n + 1));
            let s = p * p * (3.0 - 2.0 * p); // smoothstep
            lerp(a, b, s)
        }
    }
}

/// A point `x` (0..1) along the palette. Fade wraps round (so a ramp loops smoothly back to the
/// first colour); snap picks one colour.
pub fn palette_at(palette: &[Rgb], blend: ColourBlend, x: f32) -> Option<Rgb> {
    let n = palette.len();
    if n == 0 {
        return None;
    }
    let x = x.clamp(0.0, 1.0);
    match blend {
        ColourBlend::Snap => Some(palette[((x * n as f32).floor() as usize).min(n - 1)]),
        ColourBlend::Fade => {
            let pos = x * n as f32;
            let i = (pos.floor() as usize) % n;
            Some(lerp_rgb(palette[i], palette[(i + 1) % n], pos - pos.floor()))
        }
    }
}

/// The lights an effect plays on (filtered to the ones its layer can move), in its order.
pub fn effect_fixtures(show: &Show, e: &Effect) -> Vec<u32> {
    let mut ids: Vec<u32> = Vec::new();
    let mut add = |id: u32| {
        if !ids.contains(&id) {
            ids.push(id)
        }
    };
    let mut groups = e.groups.clone();
    if !e.group.is_empty() {
        groups.push(e.group.clone());
    }
    for g in &groups {
        if let Some(g) = show.groups.iter().find(|x| x.name.eq_ignore_ascii_case(g)) {
            g.fixtures.iter().for_each(|id| add(*id));
        }
    }
    e.fixtures.iter().for_each(|id| add(*id));
    if groups.is_empty() && e.fixtures.is_empty() {
        show.fixtures.iter().for_each(|f| add(f.id));
    }
    ids.retain(|id| match (show.fixture_profile(*id), e.layer) {
        (None, _) => false,
        (Some(p), EffectLayer::Position) => p.is_moving(),
        (Some(p), EffectLayer::Colour) => p.has_rgb() || p.has_cmy() || !p.color_wheel.is_empty(),
        _ => true,
    });
    let x = |id: &u32| show.fixture(*id).map(|f| f.position[0]).unwrap_or(0.0);
    let by_x = |a: &u32, b: &u32| x(a).partial_cmp(&x(b)).unwrap_or(std::cmp::Ordering::Equal).then(a.cmp(b));
    match e.order {
        FixtureOrder::Group => {}
        FixtureOrder::LeftToRight | FixtureOrder::OddEven => ids.sort_by(by_x),
        FixtureOrder::CentreOut => {
            ids.sort_by(by_x);
            let n = ids.len();
            // Distance from the middle of the line-up; left before right within a pair.
            let mut ranked: Vec<(f32, usize, u32)> =
                ids.iter().enumerate().map(|(i, id)| ((i as f32 - (n as f32 - 1.0) / 2.0).abs(), i, *id)).collect();
            ranked.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal).then(a.1.cmp(&b.1)));
            ids = ranked.into_iter().map(|r| r.2).collect();
        }
        FixtureOrder::Random => {
            ids.sort();
            let mut keyed: Vec<(f32, u32)> = ids.iter().map(|id| (hash01(e.seed, *id, -1), *id)).collect();
            keyed.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal).then(a.1.cmp(&b.1)));
            ids = keyed.into_iter().map(|k| k.1).collect();
        }
    }
    ids
}

/// Phase slot of each light: `(slot, slots)`. Lights in the same block share a slot; with wings the
/// slots mirror from the centre; centre-out pairs the two lights either side of the middle.
pub fn slots(e: &Effect, n: usize) -> (Vec<usize>, usize) {
    if n == 0 {
        return (Vec::new(), 1);
    }
    if e.order == FixtureOrder::OddEven {
        return ((0..n).map(|i| i % 2).collect(), if n > 1 { 2 } else { 1 });
    }
    let block = e.blocks.max(1) as usize;
    let nblocks = n.div_ceil(block);
    let mut slot: Vec<usize> = (0..n).map(|i| i / block).collect();
    let mut count = nblocks;
    let wings = e.wings.max(1) as usize;
    if wings >= 2 && nblocks >= 2 {
        // Split the blocks into `wings` parts; every other part runs backwards (mirror).
        let per = nblocks.div_ceil(wings);
        for s in slot.iter_mut() {
            let (w, k) = (*s / per, *s % per);
            *s = if w % 2 == 1 { per - 1 - k.min(per - 1) } else { k };
        }
        // An odd count leaves the last wing short; mirror it about its own end.
        let last = nblocks - (wings - 1) * per;
        if wings == 2 && last < per {
            for s in slot.iter_mut().skip((wings - 1) * per * block) {
                *s -= per - last;
            }
        }
        count = per;
    }
    if e.order == FixtureOrder::CentreOut {
        // The ordered list runs outwards, alternating left/right of centre: pair them up
        // (with an odd count the middle one is alone).
        let odd = count % 2;
        slot = slot.iter().map(|s| (s + odd) / 2).collect();
        count = count.div_ceil(2);
    }
    (slot, count.max(1))
}

/// How many cycles the effect has run at time `t` (seconds since start), from its rate:
/// the master tempo, its own fixed BPM, or free-running.
pub fn cycles(e: &Effect, clock: &super::tempo::TempoClock, t: f64) -> f64 {
    let m = if e.multiplier.is_finite() && e.multiplier > 0.0 { e.multiplier as f64 } else { 1.0 };
    match e.rate {
        EffectRate::Master => clock.beat_at(t) * m / BEATS_PER_CYCLE,
        EffectRate::Fixed => t * super::tempo::clamp_bpm(e.bpm) as f64 / 60.0 * m / BEATS_PER_CYCLE,
        EffectRate::Free => t * e.speed.max(0.0) as f64,
    }
}

/// Where in the cycle light number `slot` (of `count`) is, as a cycle count (whole part kept so the
/// random waves know which cycle they're in).
fn light_phase(e: &Effect, cycles: f64, slot: usize, count: usize) -> f64 {
    let frac = slot as f64 / count as f64;
    let frac = match e.direction {
        Direction::Reverse => (count - 1 - slot) as f64 / count as f64,
        _ => frac,
    };
    let base = match e.direction {
        Direction::Bounce => {
            // Forward on even cycles, back on odd ones — the whole count still advances.
            let whole = cycles.floor();
            let f = cycles - whole;
            whole + if (whole as i64).rem_euclid(2) == 1 { 1.0 - f } else { f }
        }
        _ => cycles,
    };
    base - frac * e.spread.clamp(0.0, 4.0) as f64
}

/// Offset in degrees (pan, tilt) for a position effect. `side` is -1 (stage left) … 1 (stage right).
fn move_offset(e: &Effect, x: f64, side: f32, slots: usize, slot: u32) -> (f32, f32) {
    let p = x.rem_euclid(1.0) as f32 * TAU;
    let (hw, hh) = (e.width / 2.0, e.height / 2.0);
    let w = |x: f64| wave_value(e.wave, x, e.duty, slots, e.seed, slot) * 2.0 - 1.0; // -1..1
    match e.shape {
        MoveShape::Circle => (hw * p.sin(), hh * p.cos()),
        MoveShape::Figure8 => (hw * p.sin(), hh * (2.0 * p).sin()),
        MoveShape::PanSweep => (hw * w(x), 0.0),
        MoveShape::TiltWave => (0.0, hh * w(x)),
        MoveShape::Fan => (hw * side * (w(x) + 1.0) / 2.0, 0.0),
        MoveShape::Cross => (-hw * side.signum() * w(x), 0.0),
        // A wobbling sweep against a tilt at twice the speed wander over the whole box without looking like a circle.
        MoveShape::Ballyhoo => (hw * p.sin() * (0.7 + 0.3 * (3.0 * p).cos()), hh * (2.0 * p + 0.7).sin()),
    }
}

/// Write the effect into `look`, `cycles` cycles in (see [`cycles`]). `amount` 0..1 is how much of it
/// to apply (live size × fade in/out); 0 leaves the look as it was.
pub fn apply(show: &Show, e: &Effect, cycles: f64, amount: f32, look: &mut Look) {
    let amount = if amount.is_finite() { amount.clamp(0.0, 1.0) } else { 0.0 };
    if !e.enabled || amount <= 0.0 {
        return;
    }
    let ids = effect_fixtures(show, e);
    let (slot_of, count) = slots(e, ids.len());
    let (lo, hi) = (e.min.clamp(0.0, 1.0), e.max.clamp(0.0, 1.0));
    for (i, id) in ids.iter().enumerate() {
        let slot = slot_of[i];
        let x = light_phase(e, cycles, slot, count);
        let v = wave_value(e.wave, x, e.duty, count, e.seed, slot as u32);
        let st = look.fixtures.entry(*id).or_default();
        match e.layer {
            EffectLayer::Intensity => {
                // A light with no level set is dark now, but an effect on it runs as if it were at full.
                let now = st.intensity.unwrap_or(0.0);
                let level = lerp(lo, hi, v);
                let target = match e.intensity_mode {
                    IntensityMode::Multiply => st.intensity.unwrap_or(1.0) * level,
                    IntensityMode::Replace => level,
                };
                st.intensity = Some(lerp(now, target, amount).clamp(0.0, 1.0));
                if let Some(c) = e.palette.first() {
                    st.color = Some(match st.color {
                        Some(b) => lerp_rgb(b, *c, amount),
                        None => *c,
                    });
                }
            }
            EffectLayer::Colour => {
                let Some(c) = palette_at(&e.palette, e.blend, v) else { continue };
                st.color = Some(match st.color {
                    Some(b) => lerp_rgb(b, c, amount),
                    None => c,
                });
                if st.intensity.is_none() {
                    st.intensity = Some(hi * amount);
                }
            }
            EffectLayer::Position => {
                let profile = show.fixture_profile(*id);
                let range = |r: f32, d: f32| if r > 0.0 { r } else { d };
                let pan_range = range(profile.map(|p| p.pan_range).unwrap_or(0.0), DEFAULT_PAN_RANGE);
                let tilt_range = range(profile.map(|p| p.tilt_range).unwrap_or(0.0), DEFAULT_TILT_RANGE);
                let (cp, ct) = match &e.centre {
                    MoveCentre::Preset { name } => show
                        .positions
                        .iter()
                        .find(|p| p.name.eq_ignore_ascii_case(name))
                        .and_then(|p| p.values.iter().find(|v| v.fixture == *id))
                        .map(|v| (v.pan, v.tilt))
                        .unwrap_or((st.pan.unwrap_or(0.5), st.tilt.unwrap_or(0.5))),
                    MoveCentre::Current => (st.pan.unwrap_or(0.5), st.tilt.unwrap_or(0.5)),
                };
                // Stage side (Fan / Cross need it).
                let side = position_side(show, *id, &ids);
                let (dp, dt) = move_offset(e, x, side, count, slot as u32);
                st.pan = Some((cp + dp / pan_range * amount).clamp(0.0, 1.0));
                st.tilt = Some((ct + dt / tilt_range * amount).clamp(0.0, 1.0));
            }
        }
    }
}

/// -1 (leftmost of `ids` on stage) … 1 (rightmost), from the lights' x positions.
fn position_side(show: &Show, id: u32, ids: &[u32]) -> f32 {
    let xs: Vec<f32> = ids.iter().filter_map(|i| show.fixture(*i)).map(|f| f.position[0]).collect();
    let (lo, hi) = xs.iter().fold((f32::MAX, f32::MIN), |(a, b), x| (a.min(*x), b.max(*x)));
    let x = show.fixture(id).map(|f| f.position[0]).unwrap_or(0.0);
    if hi - lo < 1e-3 {
        0.0
    } else {
        (x - lo) / (hi - lo) * 2.0 - 1.0
    }
}

/// A built-in starting point: opens with sensible settings the owner can change and save.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct EffectPreset {
    pub name: String,
    /// Other words for it, for the scene builder ("breathe" = "pulse").
    pub aliases: Vec<String>,
    pub effect: Effect,
}

fn preset(name: &str, aliases: &[&str], e: Effect) -> EffectPreset {
    EffectPreset {
        name: name.into(),
        aliases: aliases.iter().map(|a| a.to_string()).collect(),
        effect: Effect { name: name.into(), ..e },
    }
}

/// The built-in presets: dimmer, colour and position (movers).
pub fn presets() -> Vec<EffectPreset> {
    use EffectLayer::*;
    use Waveform::*;
    let dim = Effect { layer: Intensity, ..Effect::default() };
    let col = Effect { layer: Colour, palette: rainbow(), ..Effect::default() };
    let pos = Effect { layer: Position, ..Effect::default() };
    let red = Rgb::new(1.0, 0.0, 0.0);
    let blue = Rgb::new(0.0, 0.2, 1.0);
    let amber = Rgb::new(1.0, 0.55, 0.0);
    let magenta = Rgb::new(1.0, 0.0, 0.8);
    let cyan = Rgb::new(0.0, 0.9, 1.0);
    vec![
        // Dimmer
        preset("Breathe", &["pulse", "breathing", "breath"], Effect { wave: Sine, spread: 0.0, min: 0.15, ..dim.clone() }),
        preset("Sine wave", &["wave", "ripple"], Effect { wave: Sine, spread: 1.0, ..dim.clone() }),
        preset("Chase", &["dimmer chase", "run"], Effect { wave: Step, spread: 1.0, multiplier: 2.0, ..dim.clone() }),
        preset("Bounce", &["knight rider", "ping pong"], Effect { wave: Step, spread: 1.0, direction: Direction::Bounce, ..dim.clone() }),
        preset("Sparkle", &["random sparkle", "twinkle", "glitter"], Effect { wave: Random, spread: 1.0, multiplier: 8.0, min: 0.1, ..dim.clone() }),
        preset("Odd / even", &["alternate", "odd even"], Effect { wave: Square, duty: 0.5, spread: 1.0, order: FixtureOrder::OddEven, ..dim.clone() }),
        preset("Build", &["ramp", "ramp build", "build up"], Effect { wave: RampUp, spread: 0.0, multiplier: 0.25, ..dim.clone() }),
        preset("Soft strobe", &["strobe", "flash"], Effect { wave: Square, duty: 0.3, spread: 0.0, multiplier: 8.0, ..dim.clone() }),
        // Colour
        preset("Rainbow", &["rainbow fade", "hue"], Effect { wave: RampUp, spread: 0.0, multiplier: 0.25, ..col.clone() }),
        preset("Rainbow chase", &["rainbow wave", "rainbow across"], Effect { wave: RampUp, spread: 1.0, multiplier: 0.5, ..col.clone() }),
        preset("Palette chase", &["colour chase", "color chase"], Effect { wave: RampUp, spread: 1.0, blend: ColourBlend::Snap, palette: vec![red, amber, blue], ..col.clone() }),
        preset("Two-colour", &["two colour", "two color", "alternate colours"], Effect { wave: Square, spread: 0.5, blend: ColourBlend::Snap, palette: vec![red, blue], ..col.clone() }),
        preset("Colour fade", &["color fade", "palette fade", "slow fade"], Effect { wave: RampUp, spread: 0.0, multiplier: 0.125, palette: vec![blue, magenta, amber], ..col.clone() }),
        preset("Colour pops", &["random colour", "random color", "color pops"], Effect { wave: Random, spread: 1.0, blend: ColourBlend::Snap, multiplier: 4.0, palette: vec![red, blue, amber, magenta, cyan], ..col.clone() }),
        preset("Gradient", &["moving gradient", "gradient wave"], Effect { wave: RampUp, spread: 0.5, multiplier: 0.25, palette: vec![blue, magenta], ..col }),
        // Position (movers)
        preset("Circle", &["circles", "circling"], Effect { shape: MoveShape::Circle, spread: 0.25, width: 40.0, height: 25.0, ..pos.clone() }),
        preset("Figure 8", &["figure eight", "figure of eight", "eight"], Effect { shape: MoveShape::Figure8, spread: 0.0, width: 50.0, height: 20.0, ..pos.clone() }),
        preset("Pan sweep", &["sweep", "pan"], Effect { shape: MoveShape::PanSweep, wave: Sine, spread: 0.0, width: 90.0, ..pos.clone() }),
        preset("Tilt wave", &["tilt", "nod"], Effect { shape: MoveShape::TiltWave, wave: Sine, spread: 1.0, height: 40.0, ..pos.clone() }),
        preset("Fan", &["fan out", "fan in"], Effect { shape: MoveShape::Fan, wave: Sine, spread: 0.0, width: 60.0, ..pos.clone() }),
        preset("Cross", &["crossing", "x", "criss cross"], Effect { shape: MoveShape::Cross, wave: Sine, spread: 0.0, width: 70.0, ..pos.clone() }),
        preset("Ballyhoo", &["bally", "chaos"], Effect { shape: MoveShape::Ballyhoo, spread: 0.5, width: 120.0, height: 60.0, multiplier: 0.5, ..pos.clone() }),
        preset("Audience sweep", &["audience", "crowd sweep"], Effect { shape: MoveShape::PanSweep, wave: Triangle, spread: 0.0, width: 140.0, multiplier: 0.25, ..pos }),
    ]
}

/// Find a built-in preset (or one the owner saved in the show) by name or alias.
pub fn find_preset(show: &Show, name: &str) -> Option<Effect> {
    let n = |s: &str| s.trim().to_lowercase().replace("color", "colour").replace(['-', '/'], " ").split_whitespace().collect::<Vec<_>>().join(" ");
    let want = n(name);
    show.effect_presets
        .iter()
        .find(|e| n(&e.name) == want)
        .cloned()
        .or_else(|| presets().into_iter().find(|p| n(&p.name) == want || p.aliases.iter().any(|a| n(a) == want)).map(|p| p.effect))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lighting::look::FixtureState;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    fn back_wall(show: &Show) -> String {
        show.groups.iter().find(|g| g.name == "Back Wall").unwrap().name.clone()
    }

    #[test]
    fn waveform_shapes() {
        let w = |k, x| wave_value(k, x, 0.25, 4, 1, 0);
        assert!(close(w(Waveform::Sine, 0.0), 0.0) && close(w(Waveform::Sine, 0.5), 1.0));
        assert!(close(w(Waveform::Triangle, 0.25), 0.5) && close(w(Waveform::Triangle, 0.5), 1.0));
        assert!(close(w(Waveform::RampUp, 0.75), 0.75) && close(w(Waveform::RampDown, 0.75), 0.25));
        assert_eq!((w(Waveform::Square, 0.2), w(Waveform::Square, 0.3)), (1.0, 0.0), "duty 25 %");
        assert_eq!((w(Waveform::Step, 0.2), w(Waveform::Step, 0.3)), (1.0, 0.0), "1 of 4 slots");
        // Random: steady within a cycle, changes between cycles, 0..1, repeatable.
        let r = |x| w(Waveform::Random, x);
        assert_eq!(r(3.1), r(3.9));
        assert!((0..20).map(|c| r(c as f64)).collect::<Vec<_>>().windows(2).any(|p| p[0] != p[1]));
        assert!((0..100).all(|c| (0.0..=1.0).contains(&r(c as f64 * 0.37))));
        // Smooth random glides: a small step in time = a small change.
        let s = |x| w(Waveform::SmoothRandom, x);
        assert!((s(5.50) - s(5.51)).abs() < 0.05);
        assert!(close(s(6.0), r(6.0)), "passes through the random value at each whole cycle");
    }

    #[test]
    fn phase_spread_blocks_and_wings() {
        let e = Effect { spread: 1.0, ..Effect::default() };
        // 8 lights: phase steps of 1/8 left to right.
        let (s, n) = slots(&e, 8);
        assert_eq!((s.clone(), n), ((0..8).collect::<Vec<_>>(), 8));
        let ph: Vec<f64> = s.iter().map(|k| light_phase(&e, 0.0, *k, n)).collect();
        assert!((ph[1] - ph[0] + 0.125).abs() < 1e-9, "each light 1/8 cycle behind the last");
        // Spread 0 = all together.
        let e0 = Effect { spread: 0.0, ..e.clone() };
        assert!((0..8).all(|k| light_phase(&e0, 0.3, k, 8) == 0.3));
        // Blocks of 2: pairs move together.
        let b = Effect { blocks: 2, ..e.clone() };
        assert_eq!(slots(&b, 8), (vec![0, 0, 1, 1, 2, 2, 3, 3], 4));
        // Two wings: mirror from the centre.
        let w = Effect { wings: 2, ..e.clone() };
        assert_eq!(slots(&w, 8), (vec![0, 1, 2, 3, 3, 2, 1, 0], 4));
        assert_eq!(slots(&w, 7).0, vec![0, 1, 2, 3, 2, 1, 0], "odd count: the middle light is alone");
        // Blocks + wings.
        let bw = Effect { blocks: 2, wings: 2, ..e.clone() };
        assert_eq!(slots(&bw, 8), (vec![0, 0, 1, 1, 1, 1, 0, 0], 2));
        // Odd / even: every other light, two slots.
        let oe = Effect { order: FixtureOrder::OddEven, blocks: 3, ..e.clone() };
        assert_eq!(slots(&oe, 5), (vec![0, 1, 0, 1, 0], 2));
        // Reverse runs the other way; bounce goes there and back.
        let r = Effect { direction: Direction::Reverse, ..e.clone() };
        assert!(light_phase(&r, 0.0, 0, 8) < light_phase(&r, 0.0, 7, 8));
        let bo = Effect { direction: Direction::Bounce, spread: 0.0, ..e.clone() };
        assert!((light_phase(&bo, 0.25, 0, 1) - 0.25).abs() < 1e-9);
        assert!((light_phase(&bo, 1.25, 0, 1) - 1.75).abs() < 1e-9, "second cycle runs backwards");
    }

    #[test]
    fn chase_lights_one_at_a_time_and_centre_out_pairs() {
        let show = crate::demo::demo_show();
        let e = Effect { groups: vec![back_wall(&show)], wave: Waveform::Step, intensity_mode: IntensityMode::Replace, ..Effect::default() };
        let ids = effect_fixtures(&show, &e);
        assert!(ids.len() >= 6);
        let lit = |c: f64| {
            let mut look = Look::default();
            apply(&show, &e, c, 1.0, &mut look);
            ids.iter().filter(|id| look.fixtures[id].intensity == Some(1.0)).copied().collect::<Vec<_>>()
        };
        assert_eq!(lit(0.0).len(), 1);
        assert_ne!(lit(0.0), lit(0.5), "the lit light moves along");
        // Centre-out: the middle pair lights together.
        let c = Effect { order: FixtureOrder::CentreOut, ..e.clone() };
        let ids_c = effect_fixtures(&show, &c);
        let (s, n) = slots(&c, ids_c.len());
        assert_eq!(s[0], s[1], "the two middle lights share a slot");
        assert_eq!(n, ids_c.len().div_ceil(2));
        // Random order is a shuffle, the same each time.
        let r = Effect { order: FixtureOrder::Random, seed: 7, ..e.clone() };
        let a = effect_fixtures(&show, &r);
        assert_eq!(a, effect_fixtures(&show, &r));
        let mut sorted = a.clone();
        sorted.sort();
        let mut orig = ids.clone();
        orig.sort();
        assert_eq!(sorted, orig);
        assert_ne!(a, ids);
    }

    #[test]
    fn intensity_multiplies_colour_replaces_amount_scales() {
        let show = crate::demo::demo_show();
        let g = back_wall(&show);
        let ids = effect_fixtures(&show, &Effect { groups: vec![g.clone()], ..Effect::default() });
        let id = ids[0];
        let base = || {
            let mut l = Look::default();
            l.fixtures.insert(id, FixtureState { intensity: Some(0.5), color: Some(Rgb::new(1.0, 1.0, 1.0)), ..Default::default() });
            l
        };
        // Sine at 0.5 cycles = top of the wave: multiply keeps 50 %, replace goes to 100 %.
        let e = Effect { groups: vec![g.clone()], spread: 0.0, ..Effect::default() };
        let mut l = base();
        apply(&show, &e, 0.5, 1.0, &mut l);
        assert!(close(l.fixtures[&id].intensity.unwrap(), 0.5));
        let mut l = base();
        apply(&show, &e, 0.0, 1.0, &mut l);
        assert!(close(l.fixtures[&id].intensity.unwrap(), 0.0), "bottom of the wave");
        let mut l = base();
        apply(&show, &Effect { intensity_mode: IntensityMode::Replace, ..e.clone() }, 0.5, 1.0, &mut l);
        assert!(close(l.fixtures[&id].intensity.unwrap(), 1.0));
        // Half size: halfway between the look and the effect.
        let mut l = base();
        apply(&show, &e, 0.0, 0.5, &mut l);
        assert!(close(l.fixtures[&id].intensity.unwrap(), 0.25));
        // Size 0 or disabled: untouched.
        let mut l = base();
        apply(&show, &e, 0.0, 0.0, &mut l);
        assert_eq!(l, base());
        apply(&show, &Effect { enabled: false, ..e.clone() }, 0.0, 1.0, &mut l);
        assert_eq!(l, base());
        // Colour: replaces the colour, leaves the level alone, lights unlit fixtures.
        let c = Effect { groups: vec![g], layer: EffectLayer::Colour, palette: vec![Rgb::new(0.0, 0.0, 1.0)], spread: 0.0, ..Effect::default() };
        let mut l = base();
        apply(&show, &c, 0.3, 1.0, &mut l);
        assert_eq!(l.fixtures[&id].color, Some(Rgb::new(0.0, 0.0, 1.0)));
        assert_eq!(l.fixtures[&id].intensity, Some(0.5));
        assert_eq!(l.fixtures[&ids[1]].intensity, Some(1.0), "no level set → comes on");
    }

    #[test]
    fn palettes_snap_and_fade() {
        let (r, b) = (Rgb::new(1.0, 0.0, 0.0), Rgb::new(0.0, 0.0, 1.0));
        let p = [r, b];
        assert_eq!(palette_at(&p, ColourBlend::Snap, 0.2), Some(r));
        assert_eq!(palette_at(&p, ColourBlend::Snap, 1.0), Some(b), "square wave 'on' = second colour");
        assert_eq!(palette_at(&p, ColourBlend::Fade, 0.25), Some(Rgb::new(0.5, 0.0, 0.5)));
        assert_eq!(palette_at(&[], ColourBlend::Fade, 0.5), None);
        // A ramp through the rainbow palette is the colour wheel.
        let rb = rainbow();
        let c = palette_at(&rb, ColourBlend::Fade, 1.0 / 3.0).unwrap();
        assert!(close(c.g, 1.0) && close(c.r, 0.0));
    }

    #[test]
    fn position_effects_stay_in_range() {
        let show = crate::demo::demo_show();
        let movers: Vec<u32> = show.fixtures.iter().filter(|f| show.fixture_profile(f.id).unwrap().is_moving()).map(|f| f.id).collect();
        assert!(!movers.is_empty());
        for shape in [MoveShape::Circle, MoveShape::Figure8, MoveShape::PanSweep, MoveShape::TiltWave, MoveShape::Fan, MoveShape::Cross, MoveShape::Ballyhoo] {
            for wave in Waveform::ALL {
                let e = Effect { layer: EffectLayer::Position, shape, wave, width: 720.0, height: 400.0, ..Effect::default() };
                assert_eq!(effect_fixtures(&show, &e).len(), movers.len(), "only movers");
                for k in 0..40 {
                    let mut look = Look::default();
                    // Start pointing hard into a corner: the movement must clip, not wrap.
                    for id in &movers {
                        look.fixtures.insert(*id, FixtureState { pan: Some(0.98), tilt: Some(0.02), ..Default::default() });
                    }
                    apply(&show, &e, k as f64 * 0.137, 1.0, &mut look);
                    for id in &movers {
                        let st = &look.fixtures[id];
                        assert!((0.0..=1.0).contains(&st.pan.unwrap()) && (0.0..=1.0).contains(&st.tilt.unwrap()), "{shape:?} {wave:?}");
                    }
                }
            }
        }
        // A 40° circle on a 540° pan: ±20° = ±0.037 around the centre, smooth (not stepping).
        let e = Effect { layer: EffectLayer::Position, width: 40.0, height: 20.0, spread: 0.0, ..Effect::default() };
        let mut a = Look::default();
        apply(&show, &e, 0.25, 1.0, &mut a);
        let p = a.fixtures[&movers[0]].pan.unwrap();
        let range = show.fixture_profile(movers[0]).unwrap().pan_range;
        assert!(close(p, 0.5 + 20.0 / if range > 0.0 { range } else { 540.0 }), "{p}");
        // A stored position is the centre.
        let pre = &show.positions[0];
        let v = pre.values.iter().find(|v| v.fixture == movers[0]).unwrap();
        let e = Effect { centre: MoveCentre::Preset { name: pre.name.clone() }, ..e };
        let mut b = Look::default();
        apply(&show, &e, 0.0, 1.0, &mut b);
        assert!(close(b.fixtures[&movers[0]].pan.unwrap(), v.pan));
    }

    #[test]
    fn old_effects_upgrade_and_keep_their_look() {
        let mut e = Effect { kind: Some(LegacyKind::Chase), group: "Back Wall".into(), color: Some(Rgb::new(1.0, 0.0, 0.0)), level: Some(0.8), ..Effect::default() };
        e.upgrade();
        assert_eq!((e.layer, e.wave, e.groups.clone()), (EffectLayer::Intensity, Waveform::Step, vec!["Back Wall".to_string()]));
        assert_eq!((e.kind, e.group.as_str(), e.color, e.level), (None, "", None, None));
        assert_eq!(e.max, 0.8);
        let mut r = Effect { kind: Some(LegacyKind::Rainbow), ..Effect::default() };
        r.upgrade();
        assert_eq!((r.layer, r.palette.len()), (EffectLayer::Colour, 6));
        // Upgrading twice changes nothing.
        let again = {
            let mut x = r.clone();
            x.upgrade();
            x
        };
        assert_eq!(again, r);
    }

    #[test]
    fn presets_resolve_by_name_and_alias() {
        let show = crate::demo::demo_show();
        assert_eq!(find_preset(&show, "Rainbow Chase").unwrap().spread, 1.0);
        assert_eq!(find_preset(&show, "breathe").unwrap().layer, EffectLayer::Intensity);
        assert_eq!(find_preset(&show, "pulse").unwrap().name, "Breathe");
        assert_eq!(find_preset(&show, "figure-8").unwrap().shape, MoveShape::Figure8);
        assert!(find_preset(&show, "teleport").is_none());
        let names: Vec<String> = presets().into_iter().map(|p| p.name).collect();
        let mut d = names.clone();
        d.dedup();
        assert_eq!(names.len(), d.len());
    }

    #[test]
    fn speed_follows_master_tempo_fixed_or_free() {
        use super::super::tempo::TempoClock;
        let mut clock = TempoClock::new(120.0); // 2 beats a second
        let mut e = Effect::default();
        assert_eq!(e.rate, EffectRate::Master);
        assert!((cycles(&e, &clock, 2.0) - 1.0).abs() < 1e-9, "one bar = 4 beats = 2 s at 120");
        e.multiplier = 2.0;
        assert!((cycles(&e, &clock, 2.0) - 2.0).abs() < 1e-9);
        e.multiplier = 0.125;
        assert!((cycles(&e, &clock, 16.0) - 1.0).abs() < 1e-9);
        // Tap a new tempo: master effects follow, a fixed-BPM one doesn't.
        clock.set_bpm(60.0, 2.0);
        e.multiplier = 1.0;
        let before = cycles(&e, &clock, 2.0);
        assert!((cycles(&e, &clock, 6.0) - before - 1.0).abs() < 1e-9, "60 BPM: a bar takes 4 s");
        e.rate = EffectRate::Fixed;
        e.bpm = 120.0;
        assert!((cycles(&e, &clock, 2.0) - 1.0).abs() < 1e-9);
        e.rate = EffectRate::Free;
        e.speed = 0.5;
        assert!((cycles(&e, &clock, 4.0) - 2.0).abs() < 1e-9);
        // Nonsense multipliers fall back to ×1.
        e.rate = EffectRate::Master;
        e.multiplier = 0.0;
        assert!((cycles(&e, &clock, 6.0) - before - 1.0).abs() < 1e-9);
    }

    #[test]
    fn hue_wheel_primaries() {
        assert_eq!(hue(0.0), Rgb::new(1.0, 0.0, 0.0));
        assert_eq!(hue(1.0 / 3.0).g, 1.0);
        assert_eq!(hue(2.0 / 3.0).b, 1.0);
    }
}
