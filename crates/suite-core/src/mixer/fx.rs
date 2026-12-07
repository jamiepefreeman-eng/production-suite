//! FX rack catalogue for X32 / M32 and X Air: effect type numbers and named
//! parameter pages for the common types (reverbs, delay, chorus, flanger).
//!
//! The desk stores every FX parameter as a normalised float 0..1
//! (`/fx/N/par/01..`). This table only says what each number MEANS so the UI
//! can show "Decay 2.4 s" instead of "par 02 = 0.41" — the value sent and read
//! back is always the desk's own 0..1, so a wrong range here mislabels a knob
//! but never sends the desk something it didn't offer.
//!
//! VERIFY on a real desk: type numbers and parameter ranges come from the
//! community "Unofficial X32/M32 OSC Remote Protocol" and X Air OSC documents.
//! Types without a page here are still selectable and show "Parameter 1…N".

#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
pub enum FxCurve {
    Lin,
    Log,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct FxParamInfo {
    /// Parameter number on the desk (`/fx/N/par/NN`, 1-based).
    pub index: u8,
    pub name: String,
    /// "ms", "s", "Hz", "dB", "%" or "" (plain number).
    pub unit: String,
    pub lo: f32,
    pub hi: f32,
    pub curve: FxCurve,
    /// Named steps instead of a range (e.g. delay mode ST / X / M); `lo..hi` = 0..len-1.
    #[cfg_attr(feature = "serde", serde(default))]
    pub options: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct FxTypeInfo {
    /// Type number on the desk (`/fx/N/type`).
    pub index: u16,
    /// Desk's short code (HALL, PLAT, DLY…).
    pub code: String,
    pub name: String,
    /// "reverb", "delay", "modulation", "eq", "dynamics", "other" — for grouping in the picker.
    pub family: String,
    /// Named parameters; empty = page not mapped (the UI shows numbered 0..100 % controls).
    pub params: Vec<FxParamInfo>,
}

/// Normalised desk value (0..1) → real units.
pub fn to_value(p: &FxParamInfo, norm: f32) -> f32 {
    let x = norm.clamp(0.0, 1.0);
    if !p.options.is_empty() {
        return (x * (p.options.len() - 1) as f32).round();
    }
    match p.curve {
        FxCurve::Lin => p.lo + x * (p.hi - p.lo),
        FxCurve::Log => p.lo * (p.hi / p.lo).powf(x),
    }
}

/// Real units → normalised desk value (0..1).
pub fn to_norm(p: &FxParamInfo, value: f32) -> f32 {
    if !p.options.is_empty() {
        let n = (p.options.len() - 1).max(1) as f32;
        return (value.round() / n).clamp(0.0, 1.0);
    }
    let v = value.clamp(p.lo.min(p.hi), p.lo.max(p.hi));
    match p.curve {
        FxCurve::Lin => ((v - p.lo) / (p.hi - p.lo)).clamp(0.0, 1.0),
        FxCurve::Log => ((v / p.lo).ln() / (p.hi / p.lo).ln()).clamp(0.0, 1.0),
    }
}

fn p(index: u8, name: &str, unit: &str, lo: f32, hi: f32, curve: FxCurve) -> FxParamInfo {
    FxParamInfo { index, name: name.into(), unit: unit.into(), lo, hi, curve, options: vec![] }
}
fn opts(index: u8, name: &str, options: &[&str]) -> FxParamInfo {
    FxParamInfo {
        index,
        name: name.into(),
        unit: String::new(),
        lo: 0.0,
        hi: (options.len() - 1) as f32,
        curve: FxCurve::Lin,
        options: options.iter().map(|s| s.to_string()).collect(),
    }
}

use FxCurve::{Lin, Log};

/// Hall / Room / Ambience / Chamber / Vintage room share this page layout.
fn hall_page(decay_lo: f32, decay_hi: f32) -> Vec<FxParamInfo> {
    vec![
        p(1, "Pre-delay", "ms", 0.0, 200.0, Lin),
        p(2, "Decay", "s", decay_lo, decay_hi, Log),
        p(3, "Size", "", 2.0, 100.0, Lin),
        p(4, "Damping", "Hz", 1000.0, 20000.0, Log),
        p(5, "Diffusion", "", 1.0, 30.0, Lin),
        p(6, "Level", "dB", -12.0, 12.0, Lin),
        p(7, "Low cut", "Hz", 10.0, 500.0, Log),
        p(8, "High cut", "Hz", 200.0, 20000.0, Log),
        p(9, "Bass multiply", "×", 0.5, 2.0, Log),
        p(10, "Spread", "", 0.0, 50.0, Lin),
        p(11, "Shape", "", 0.0, 250.0, Lin),
        p(12, "Mod speed", "", 0.0, 100.0, Lin),
    ]
}

fn plate_page() -> Vec<FxParamInfo> {
    vec![
        p(1, "Pre-delay", "ms", 0.0, 200.0, Lin),
        p(2, "Decay", "s", 0.5, 10.0, Log),
        p(3, "Size", "", 2.0, 100.0, Lin),
        p(4, "Damping", "Hz", 1000.0, 20000.0, Log),
        p(5, "Diffusion", "", 1.0, 30.0, Lin),
        p(6, "Level", "dB", -12.0, 12.0, Lin),
        p(7, "Low cut", "Hz", 10.0, 500.0, Log),
        p(8, "High cut", "Hz", 200.0, 20000.0, Log),
        p(9, "Bass multiply", "×", 0.5, 2.0, Log),
        p(10, "Crossover", "Hz", 10.0, 500.0, Log),
        p(11, "Mod depth", "", 1.0, 50.0, Lin),
        p(12, "Mod speed", "", 0.0, 100.0, Lin),
    ]
}

fn delay_page() -> Vec<FxParamInfo> {
    vec![
        p(1, "Mix", "%", 0.0, 100.0, Lin),
        p(2, "Time", "ms", 1.0, 3000.0, Lin),
        opts(3, "Mode", &["Stereo", "Cross", "Mono"]),
        opts(4, "Factor L", &["1/4", "3/8", "1/2", "2/3", "1", "4/3", "3/2", "2", "3"]),
        opts(5, "Factor R", &["1/4", "3/8", "1/2", "2/3", "1", "4/3", "3/2", "2", "3"]),
        p(6, "Offset L/R", "ms", -100.0, 100.0, Lin),
        p(7, "Low cut", "Hz", 10.0, 500.0, Log),
        p(8, "High cut", "Hz", 200.0, 20000.0, Log),
        p(9, "Feedback low cut", "Hz", 10.0, 500.0, Log),
        p(10, "Feedback L", "%", 0.0, 100.0, Lin),
        p(11, "Feedback R", "%", 0.0, 100.0, Lin),
        p(12, "Feedback high cut", "Hz", 200.0, 20000.0, Log),
    ]
}

fn chorus_page() -> Vec<FxParamInfo> {
    vec![
        p(1, "Speed", "Hz", 0.05, 4.0, Log),
        p(2, "Depth L", "%", 0.0, 100.0, Lin),
        p(3, "Depth R", "%", 0.0, 100.0, Lin),
        p(4, "Delay L", "ms", 0.5, 50.0, Log),
        p(5, "Delay R", "ms", 0.5, 50.0, Log),
        p(6, "Mix", "%", 0.0, 100.0, Lin),
        p(7, "Low cut", "Hz", 10.0, 500.0, Log),
        p(8, "High cut", "Hz", 200.0, 20000.0, Log),
        p(9, "Phase", "°", 0.0, 180.0, Lin),
        opts(10, "Wave", &["Sine", "Triangle"]),
        p(11, "Spread", "%", 0.0, 100.0, Lin),
    ]
}

fn flanger_page() -> Vec<FxParamInfo> {
    vec![
        p(1, "Speed", "Hz", 0.05, 4.0, Log),
        p(2, "Depth L", "%", 0.0, 100.0, Lin),
        p(3, "Depth R", "%", 0.0, 100.0, Lin),
        p(4, "Delay L", "ms", 0.5, 20.0, Log),
        p(5, "Delay R", "ms", 0.5, 20.0, Log),
        p(6, "Mix", "%", 0.0, 100.0, Lin),
        p(7, "Low cut", "Hz", 10.0, 500.0, Log),
        p(8, "High cut", "Hz", 200.0, 20000.0, Log),
        p(9, "Phase", "°", 0.0, 180.0, Lin),
        p(10, "Feedback low cut", "Hz", 10.0, 500.0, Log),
        p(11, "Feedback high cut", "Hz", 200.0, 20000.0, Log),
        p(12, "Feedback", "%", -90.0, 90.0, Lin),
    ]
}

/// (code, name, family) in desk order — the position is the type number.
/// X32 FX slots 1–4 and the X Air FX 1–4 use this list.
const TYPES: [(&str, &str, &str); 61] = [
    ("HALL", "Hall reverb", "reverb"),
    ("AMBI", "Ambience", "reverb"),
    ("RPLT", "Rich plate", "reverb"),
    ("ROOM", "Room reverb", "reverb"),
    ("CHAM", "Chamber reverb", "reverb"),
    ("PLAT", "Plate reverb", "reverb"),
    ("VREV", "Vintage reverb", "reverb"),
    ("VRM", "Vintage room", "reverb"),
    ("GATE", "Gated reverb", "reverb"),
    ("RVRS", "Reverse reverb", "reverb"),
    ("DLY", "Stereo delay", "delay"),
    ("3TAP", "3-tap delay", "delay"),
    ("4TAP", "Rhythm delay", "delay"),
    ("CRS", "Stereo chorus", "modulation"),
    ("FLNG", "Stereo flanger", "modulation"),
    ("PHAS", "Stereo phaser", "modulation"),
    ("DIMC", "Dimensional chorus", "modulation"),
    ("FILT", "Mood filter", "modulation"),
    ("ROTA", "Rotary speaker", "modulation"),
    ("PAN", "Tremolo / panner", "modulation"),
    ("SUB", "Sub octaver", "other"),
    ("D/RV", "Delay + chamber", "delay"),
    ("CR/R", "Chorus + chamber", "modulation"),
    ("FL/R", "Flanger + chamber", "modulation"),
    ("D/CR", "Delay + chorus", "delay"),
    ("D/FL", "Delay + flanger", "delay"),
    ("MODD", "Modulation delay", "delay"),
    ("GEQ2", "Dual graphic EQ", "eq"),
    ("GEQ", "Stereo graphic EQ", "eq"),
    ("TEQ2", "Dual TruEQ", "eq"),
    ("TEQ", "Stereo TruEQ", "eq"),
    ("DES2", "Dual de-esser", "dynamics"),
    ("DES", "Stereo de-esser", "dynamics"),
    ("P1A", "Stereo Xtec EQ1", "eq"),
    ("P1A2", "Dual Xtec EQ1", "eq"),
    ("PQ5", "Stereo Xtec EQ5", "eq"),
    ("PQ5S", "Dual Xtec EQ5", "eq"),
    ("WAVD", "Wave designer", "dynamics"),
    ("LIM", "Precision limiter", "dynamics"),
    ("CMB", "Stereo combinator", "dynamics"),
    ("CMB2", "Dual combinator", "dynamics"),
    ("FAC", "Stereo fair compressor", "dynamics"),
    ("FAC1M", "M/S fair compressor", "dynamics"),
    ("FAC2", "Dual fair compressor", "dynamics"),
    ("LEC", "Stereo leisure compressor", "dynamics"),
    ("LEC2", "Dual leisure compressor", "dynamics"),
    ("ULC", "Stereo ultimo compressor", "dynamics"),
    ("ULC2", "Dual ultimo compressor", "dynamics"),
    ("ENH2", "Dual enhancer", "other"),
    ("ENH", "Stereo enhancer", "other"),
    ("EXC2", "Dual exciter", "other"),
    ("EXC", "Stereo exciter", "other"),
    ("IMG", "Stereo imager", "other"),
    ("EDI", "Edison EX1", "other"),
    ("SON", "Sound maxer", "other"),
    ("AMP2", "Dual guitar amp", "other"),
    ("AMP", "Stereo guitar amp", "other"),
    ("DRV2", "Dual tube stage", "other"),
    ("DRV", "Stereo tube stage", "other"),
    ("PIT2", "Dual pitch shifter", "other"),
    ("PIT", "Stereo pitch shifter", "other"),
];

/// Every FX type the desk's FX 1–4 offer, with parameter pages for the common ones.
pub fn catalogue() -> Vec<FxTypeInfo> {
    TYPES
        .iter()
        .enumerate()
        .map(|(i, (code, name, family))| {
            let params = match *code {
                "HALL" => hall_page(0.2, 5.0),
                "ROOM" | "CHAM" | "VRM" => hall_page(0.3, 29.0),
                "AMBI" => hall_page(0.2, 7.3),
                "PLAT" | "RPLT" | "VREV" => plate_page(),
                "DLY" => delay_page(),
                "CRS" | "DIMC" => chorus_page(),
                "FLNG" => flanger_page(),
                _ => vec![],
            };
            FxTypeInfo { index: i as u16, code: code.to_string(), name: name.to_string(), family: family.to_string(), params }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalogue_numbers_and_pages() {
        let c = catalogue();
        assert_eq!(c.len(), 61);
        assert_eq!((c[0].code.as_str(), c[0].index), ("HALL", 0));
        assert_eq!(c[10].code, "DLY");
        assert_eq!(c[13].code, "CRS");
        assert_eq!(c[60].code, "PIT");
        for t in &c {
            // Parameter numbers are unique and 1-based on every page.
            let mut seen = std::collections::HashSet::new();
            for p in &t.params {
                assert!(p.index >= 1 && seen.insert(p.index), "{} {}", t.code, p.name);
            }
        }
    }

    #[test]
    fn value_scaling_round_trips() {
        let hall = &catalogue()[0];
        let decay = hall.params.iter().find(|p| p.name == "Decay").unwrap();
        assert!((to_value(decay, 0.0) - 0.2).abs() < 1e-6);
        assert!((to_value(decay, 1.0) - 5.0).abs() < 1e-4);
        let n = to_norm(decay, 2.0);
        assert!((to_value(decay, n) - 2.0).abs() < 1e-3);
        let pre = &hall.params[0];
        assert!((to_norm(pre, 100.0) - 0.5).abs() < 1e-6);
        // Option lists snap to their steps.
        let mode = catalogue()[10].params.iter().find(|p| p.name == "Mode").cloned().unwrap();
        assert_eq!(to_value(&mode, 0.5), 1.0);
        assert_eq!(to_norm(&mode, 2.0), 1.0);
    }
}
