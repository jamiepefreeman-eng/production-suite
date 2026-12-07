//! Desk-wide parameters beyond one channel strip: input source / patching,
//! head amps addressed by the INPUT they belong to, aux sends, mix buses,
//! DCAs, mute groups, the FX rack — plus [`Capabilities`], which tells the UI
//! what each desk really has (and a one-line reason for what it hasn't).
//!
//! Every desk-specific detail stays in this file (X32 / X Air OSC) or in
//! `allen_heath.rs` (SQ / Avantis MIDI): the UI only deals in [`MixParam`]
//! values in real units and [`Capabilities`].
//!
//! VERIFY on a real desk (owner has an X32 without stage box and an XR18):
//! * X32 `/ch/NN/config/source` numbering (0 off, 1-32 In, 33-38 Aux In, 39-40 USB, 41-48 FX returns, 49-64 buses)
//! * X32 `/config/routing/IN/1-8…25-32` values (0-3 local, 4-9 AES50-A, 10-15 AES50-B, 16-19 card)
//! * X Air `/ch/NN/config/insrc` (0-15 inputs 1-16, 16/17 aux) and `/ch/NN/preamp/rtnsw` (USB return)
//! * X Air sends 07-10 = FX 1-4 sends; X Air sends have no on/off switch
//! * X32 FX N fed by the mix bus in `/fx/N/source/l` (1-16 = bus 1-16)

use super::fx::{self, FxTypeInfo};
use super::osc::{encode, OscArg};
use super::processing::OscDesk;

/// One desk setting outside the channel-strip processing.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(tag = "param", rename_all = "snake_case"))]
pub enum MixParam {
    /// Which input feeds the channel — an index into `Capabilities.sources`.
    InputSource { channel: u8, source: u16 },
    /// X Air: channel takes its USB return instead of the analogue input.
    UsbReturn { channel: u8, on: bool },
    /// X32 input routing block (1 = In 1-8 … 4 = In 25-32) → `Capabilities.routing` value. Read only.
    InputRouting { block: u8, value: u16 },
    /// Head-amp gain -12..+60 dB, by the desk's head-amp number (X32 000-127, X Air 01-24).
    PreampGain { headamp: u16, db: f32 },
    /// 48 V on a head amp.
    Phantom { headamp: u16, on: bool },
    /// Channel → mix bus send, 0..1 of fader travel (same law as faders).
    SendLevel { channel: u8, bus: u8, level: f32 },
    SendOn { channel: u8, bus: u8, on: bool },
    BusFader { bus: u8, level: f32 },
    BusMute { bus: u8, muted: bool },
    BusName { bus: u8, name: String },
    /// X32: mix bus also feeds the main LR (= used as a subgroup).
    BusToMain { bus: u8, on: bool },
    DcaFader { dca: u8, level: f32 },
    DcaMute { dca: u8, muted: bool },
    DcaName { dca: u8, name: String },
    /// Which DCAs a channel is in: bit 0 = DCA 1.
    DcaAssign { channel: u8, mask: u16 },
    /// Which mute groups a channel is in: bit 0 = group 1.
    MuteGroupAssign { channel: u8, mask: u16 },
    /// Mute group switched on (its channels muted).
    MuteGroup { group: u8, on: bool },
    /// FX type number — see `fx::catalogue`.
    FxType { fx: u8, kind: u16 },
    /// FX parameter `index` (1-based) as the desk's own 0..1 value.
    FxParam { fx: u8, index: u8, value: f32 },
    /// X32: what feeds FX N (0 = insert, 1-16 = mix bus 1-16). Read only.
    FxSource { fx: u8, source: u16 },
    FxReturnFader { fx: u8, level: f32 },
    FxReturnMute { fx: u8, muted: bool },
    /// Channel → FX send level (X Air: its own sends 7-10). 0..1 of fader travel.
    FxSend { channel: u8, fx: u8, level: f32 },
}

/// What to read back from the desk; the answers arrive as feedback.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(tag = "scope", rename_all = "snake_case"))]
pub enum MixQuery {
    /// Channel sources, input routing and the local head amps.
    Routing,
    /// One head amp (e.g. an AES50 input a channel was patched to).
    Headamp { headamp: u16 },
    /// A mix bus: master, name and every channel's send to it.
    Bus { bus: u8 },
    /// DCAs, mute groups and every channel's assignments.
    Dcas,
    /// One FX unit: type, parameters, source, return and sends.
    Fx { fx: u8 },
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct SourceInfo {
    /// Value used in `MixParam::InputSource`.
    pub index: u16,
    pub label: String,
    /// Fixed head amp (X Air local inputs). None = no remote pre-amp, or see `block`.
    pub headamp: Option<u16>,
    /// X32 "In 1-32": which routing block decides where it comes from (0-based), and the input within it.
    pub block: Option<u8>,
    pub offset: u8,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct RoutingOption {
    pub value: u16,
    /// "Local 1-8", "AES50-A 9-16", "Card 1-8".
    pub label: String,
    /// "Local", "AES50-A", "Card".
    pub port: String,
    /// Number of the block's first input on that port (1, 9, 17…).
    pub first: u16,
    /// Head amp of the block's first input. None = no remote pre-amp (card).
    pub headamp_base: Option<u16>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
pub enum FxSendRoute {
    /// No FX sends over the protocol.
    None,
    /// Channels have their own FX send levels (`MixParam::FxSend`, X Air).
    Direct,
    /// The FX is fed by a mix bus (`MixParam::FxSource`); sends are that bus's `SendLevel` (X32).
    ViaBus,
}

/// A feature this desk (or its protocol) doesn't offer, with a one-line reason for the UI.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct CapNote {
    /// "input_source", "preamp", "sends", "send_on", "groups", "dca", "dca_assign", "mute_groups",
    /// "fx", "fx_params", "fx_sends", "fx_returns", "readback" (current values aren't read back).
    pub feature: String,
    pub reason: String,
}

/// What one desk model can do over its remote protocol.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Capabilities {
    pub inputs: u8,
    /// Mix buses that take channel sends (aux / monitor mixes).
    pub aux_buses: u8,
    /// FX units shown in the FX rack.
    pub fx_units: u8,
    pub fx_returns: u8,
    pub dcas: u8,
    /// Dedicated subgroup buses (X32: none — any mix bus can be a subgroup, see `bus_to_main`).
    pub groups: u8,
    pub matrices: u8,
    pub mute_groups: u8,
    pub input_source_select: bool,
    pub usb_return_switch: bool,
    pub preamp_remote: bool,
    pub fx_params_remote: bool,
    pub send_on_switch: bool,
    pub bus_to_main: bool,
    pub processing: bool,
    /// Bus / DCA names can be read and set remotely.
    pub names: bool,
    pub fx_send: FxSendRoute,
    /// Head-amp gain step in dB.
    pub gain_step: f32,
    pub sources: Vec<SourceInfo>,
    /// X32 input routing choices per block of 8 (empty = fixed inputs).
    pub routing: Vec<RoutingOption>,
    /// Routing value per block when the desk hasn't told us yet (factory default).
    pub default_routing: Vec<u16>,
    pub fx_types: Vec<FxTypeInfo>,
    pub unsupported: Vec<CapNote>,
    /// Features mapped from documentation only — shown as "untested" in the UI.
    pub untested: Vec<String>,
}

const READBACK: &str =
    "This app can't read the desk's current levels back from A&H desks yet — faders here start at 0 dB until you move them.";

fn note(feature: &str, reason: &str) -> CapNote {
    CapNote { feature: feature.into(), reason: reason.into() }
}

impl Capabilities {
    /// The head amp a channel source uses, given the desk's input routing (per block; missing = default).
    pub fn headamp_for(&self, source: u16, routing: &[u16]) -> Option<u16> {
        let s = self.sources.iter().find(|s| s.index == source)?;
        if let Some(b) = s.block {
            let v = routing.get(b as usize).or(self.default_routing.get(b as usize))?;
            let opt = self.routing.iter().find(|o| o.value == *v)?;
            return opt.headamp_base.map(|h| h + s.offset as u16);
        }
        s.headamp
    }

    pub fn x32() -> Self {
        let mut sources = vec![SourceInfo { index: 0, label: "Off".into(), headamp: None, block: None, offset: 0 }];
        for i in 0..32u16 {
            sources.push(SourceInfo {
                index: i + 1,
                label: format!("In {}", i + 1),
                headamp: None,
                block: Some((i / 8) as u8),
                offset: (i % 8) as u8,
            });
        }
        let mut push = |index: u16, label: String| sources.push(SourceInfo { index, label, headamp: None, block: None, offset: 0 });
        for i in 0..6 {
            push(33 + i, format!("Aux In {}", i + 1));
        }
        push(39, "USB L".into());
        push(40, "USB R".into());
        for i in 0..8u16 {
            push(41 + i, format!("FX {} {}", i / 2 + 1, if i % 2 == 0 { "L" } else { "R" }));
        }
        for i in 0..16 {
            push(49 + i, format!("Bus {}", i + 1));
        }
        let mut routing = Vec::new();
        let mut port = |base: u16, count: u16, name: &str, headamp: Option<u16>| {
            for k in 0..count {
                let first = k * 8 + 1;
                routing.push(RoutingOption {
                    value: base + k,
                    label: format!("{name} {first}-{}", first + 7),
                    port: name.into(),
                    first,
                    headamp_base: headamp.map(|h| h + k * 8),
                });
            }
        };
        port(0, 4, "Local", Some(0));
        port(4, 6, "AES50-A", Some(32));
        port(10, 6, "AES50-B", Some(80));
        port(16, 4, "Card", None);
        Capabilities {
            inputs: 32,
            aux_buses: 16,
            fx_units: 4,
            fx_returns: 4,
            dcas: 8,
            groups: 0,
            matrices: 6,
            mute_groups: 6,
            input_source_select: true,
            usb_return_switch: false,
            preamp_remote: true,
            fx_params_remote: true,
            send_on_switch: true,
            bus_to_main: true,
            processing: true,
            names: true,
            fx_send: FxSendRoute::ViaBus,
            gain_step: 2.5,
            sources,
            routing,
            default_routing: vec![0, 1, 2, 3],
            fx_types: fx::catalogue(),
            unsupported: vec![
                note("groups", "The X32 has no separate group buses — any mix bus sent to Main LR works as a subgroup (Buses › “To main”)."),
                note("fx", "FX 5–8 only take insert effects (EQ / dynamics) and aren't shown here."),
            ],
            untested: vec!["input_source".into(), "fx".into(), "dca".into(), "sends".into()],
        }
    }

    pub fn xair() -> Self {
        let mut sources = Vec::new();
        for i in 0..16u16 {
            sources.push(SourceInfo { index: i, label: format!("In {}", i + 1), headamp: Some(i + 1), block: None, offset: 0 });
        }
        sources.push(SourceInfo { index: 16, label: "Aux In L (17)".into(), headamp: None, block: None, offset: 0 });
        sources.push(SourceInfo { index: 17, label: "Aux In R (18)".into(), headamp: None, block: None, offset: 0 });
        Capabilities {
            inputs: 16,
            aux_buses: 6,
            fx_units: 4,
            fx_returns: 4,
            dcas: 4,
            groups: 0,
            matrices: 0,
            mute_groups: 4,
            input_source_select: true,
            usb_return_switch: true,
            preamp_remote: true,
            fx_params_remote: true,
            send_on_switch: false,
            bus_to_main: false,
            processing: true,
            names: true,
            fx_send: FxSendRoute::Direct,
            gain_step: 0.5,
            sources,
            routing: vec![],
            default_routing: vec![],
            fx_types: fx::catalogue(),
            unsupported: vec![
                note("groups", "X Air desks have no subgroups — use a DCA to control several channels together."),
                note("send_on", "X Air sends have no on/off switch — pull the send level down instead."),
            ],
            untested: vec!["input_source".into(), "fx".into(), "dca".into(), "sends".into()],
        }
    }

    pub fn sq() -> Self {
        Capabilities {
            inputs: 48,
            aux_buses: 12,
            fx_units: 0,
            fx_returns: 0,
            dcas: 8,
            groups: 0,
            matrices: 3,
            mute_groups: 0,
            input_source_select: false,
            usb_return_switch: false,
            preamp_remote: false,
            fx_params_remote: false,
            send_on_switch: false,
            bus_to_main: false,
            processing: false,
            names: false,
            fx_send: FxSendRoute::None,
            gain_step: 1.0,
            sources: vec![],
            routing: vec![],
            default_routing: vec![],
            fx_types: vec![],
            unsupported: vec![
                note("readback", READBACK),
                note("input_source", "A&H's MIDI protocol has no input patching — patch inputs on the desk."),
                note("preamp", "A&H's MIDI protocol has no pre-amp gain or 48 V — set them on the desk or in SQ MixPad."),
                note("fx", "FX types and settings aren't in A&H's MIDI protocol — set them on the desk."),
                note("fx_sends", "FX send / return levels aren't mapped yet for the SQ (needs A&H's table checked)."),
                note("groups", "Group assignments aren't mapped yet for the SQ (needs A&H's table checked)."),
                note("mute_groups", "Mute groups aren't mapped yet for the SQ."),
                note("dca_assign", "A&H's MIDI protocol has no DCA assignment — assign channels on the desk."),
                note("send_on", "Send on/off isn't mapped yet for the SQ — pull the send level down instead."),
            ],
            untested: vec!["sends".into(), "dca".into()],
        }
    }

    pub fn avantis() -> Self {
        let not_yet = "isn't mapped yet for Avantis (needs A&H's protocol table checked on a desk).";
        Capabilities {
            inputs: 64,
            aux_buses: 0,
            fx_units: 0,
            fx_returns: 0,
            dcas: 0,
            groups: 0,
            matrices: 0,
            mute_groups: 0,
            input_source_select: false,
            usb_return_switch: false,
            preamp_remote: false,
            fx_params_remote: false,
            send_on_switch: false,
            bus_to_main: false,
            processing: false,
            names: false,
            fx_send: FxSendRoute::None,
            gain_step: 1.0,
            sources: vec![],
            routing: vec![],
            default_routing: vec![],
            fx_types: vec![],
            unsupported: vec![
                note("readback", READBACK),
                note("input_source", "A&H's MIDI protocol has no input patching — patch inputs on the desk."),
                note("preamp", "A&H's MIDI protocol has no pre-amp gain or 48 V — set them on the desk or in Director."),
                note("fx", "FX types and settings aren't in A&H's MIDI protocol — set them on the desk."),
                note("sends", &format!("Aux sends {not_yet}")),
                note("dca", &format!("DCAs {not_yet}")),
                note("groups", &format!("Groups {not_yet}")),
                note("mute_groups", &format!("Mute groups {not_yet}")),
            ],
            untested: vec![],
        }
    }

    pub fn for_desk(desk: OscDesk) -> Self {
        match desk {
            OscDesk::X32 => Self::x32(),
            OscDesk::XAir => Self::xair(),
        }
    }
}

// ── X32 / X Air OSC ────────────────────────────────────────────────────────

struct Shape {
    inputs: u8,
    buses: u8,
    dcas: u8,
    fx: u8,
    mute_groups: u8,
    sources: u16,
}

fn shape(desk: OscDesk) -> Shape {
    match desk {
        OscDesk::X32 => Shape { inputs: 32, buses: 16, dcas: 8, fx: 4, mute_groups: 6, sources: 64 },
        OscDesk::XAir => Shape { inputs: 16, buses: 6, dcas: 4, fx: 4, mute_groups: 4, sources: 17 },
    }
}

fn in_range(v: u8, max: u8) -> bool {
    (1..=max).contains(&v)
}

fn ch(n: u8) -> String {
    format!("{n:02}")
}
fn bus(desk: OscDesk, n: u8) -> String {
    match desk {
        OscDesk::X32 => format!("/bus/{n:02}"),
        OscDesk::XAir => format!("/bus/{n}"),
    }
}
fn headamp(desk: OscDesk, h: u16) -> String {
    match desk {
        OscDesk::X32 => format!("/headamp/{h:03}"),
        OscDesk::XAir => format!("/headamp/{h:02}"),
    }
}
fn headamp_ok(desk: OscDesk, h: u16) -> bool {
    match desk {
        OscDesk::X32 => h <= 127,
        OscDesk::XAir => (1..=24).contains(&h),
    }
}
/// FX return channel(s) for FX N: X32 has mono returns in L/R pairs (`/fxrtn/01..08`), X Air one stereo `/rtn/N`.
fn fx_returns(desk: OscDesk, fx: u8) -> Vec<String> {
    match desk {
        OscDesk::X32 => vec![format!("/fxrtn/{:02}", fx * 2 - 1), format!("/fxrtn/{:02}", fx * 2)],
        OscDesk::XAir => vec![format!("/rtn/{fx}")],
    }
}
const X32_ROUTING_BLOCKS: [&str; 4] = ["1-8", "9-16", "17-24", "25-32"];

/// The `(address, value)` packets for one setting; empty when this desk doesn't have it.
fn parts(desk: OscDesk, p: &MixParam) -> Vec<(String, OscArg)> {
    use MixParam::*;
    use OscArg::{Float as F, Int as I};
    let s = shape(desk);
    let b = |on: bool| I(on as i32);
    let one = |a: String, v: OscArg| vec![(a, v)];
    match p {
        InputSource { channel, source } if in_range(*channel, s.inputs) && *source <= s.sources => {
            let k = if desk == OscDesk::X32 { "source" } else { "insrc" };
            one(format!("/ch/{}/config/{k}", ch(*channel)), I(*source as i32))
        }
        UsbReturn { channel, on } if desk == OscDesk::XAir && in_range(*channel, s.inputs) => {
            one(format!("/ch/{}/preamp/rtnsw", ch(*channel)), b(*on))
        }
        PreampGain { headamp: h, db } if headamp_ok(desk, *h) => {
            one(format!("{}/gain", headamp(desk, *h)), F(((db + 12.0) / 72.0).clamp(0.0, 1.0)))
        }
        Phantom { headamp: h, on } if headamp_ok(desk, *h) => one(format!("{}/phantom", headamp(desk, *h)), b(*on)),
        SendLevel { channel, bus, level } if in_range(*channel, s.inputs) && in_range(*bus, s.buses) => {
            one(format!("/ch/{}/mix/{:02}/level", ch(*channel), bus), F(level.clamp(0.0, 1.0)))
        }
        SendOn { channel, bus, on } if desk == OscDesk::X32 && in_range(*channel, s.inputs) && in_range(*bus, s.buses) => {
            one(format!("/ch/{}/mix/{:02}/on", ch(*channel), bus), b(*on))
        }
        BusFader { bus: n, level } if in_range(*n, s.buses) => one(format!("{}/mix/fader", bus(desk, *n)), F(level.clamp(0.0, 1.0))),
        BusMute { bus: n, muted } if in_range(*n, s.buses) => one(format!("{}/mix/on", bus(desk, *n)), b(!muted)),
        BusName { bus: n, name } if in_range(*n, s.buses) => {
            one(format!("{}/config/name", bus(desk, *n)), OscArg::Str(name.chars().take(12).collect()))
        }
        BusToMain { bus: n, on } if desk == OscDesk::X32 && in_range(*n, s.buses) => one(format!("{}/mix/st", bus(desk, *n)), b(*on)),
        DcaFader { dca, level } if in_range(*dca, s.dcas) => one(format!("/dca/{dca}/fader"), F(level.clamp(0.0, 1.0))),
        DcaMute { dca, muted } if in_range(*dca, s.dcas) => one(format!("/dca/{dca}/on"), b(!muted)),
        DcaName { dca, name } if in_range(*dca, s.dcas) => {
            one(format!("/dca/{dca}/config/name"), OscArg::Str(name.chars().take(12).collect()))
        }
        DcaAssign { channel, mask } if in_range(*channel, s.inputs) => {
            one(format!("/ch/{}/grp/dca", ch(*channel)), I((*mask as i32) & ((1 << s.dcas) - 1)))
        }
        MuteGroupAssign { channel, mask } if in_range(*channel, s.inputs) => {
            one(format!("/ch/{}/grp/mute", ch(*channel)), I((*mask as i32) & ((1 << s.mute_groups) - 1)))
        }
        MuteGroup { group, on } if in_range(*group, s.mute_groups) => one(format!("/config/mute/{group}"), b(*on)),
        FxType { fx, kind } if in_range(*fx, s.fx) && (*kind as usize) < fx::catalogue().len() => {
            one(format!("/fx/{fx}/type"), I(*kind as i32))
        }
        FxParam { fx, index, value } if in_range(*fx, s.fx) && in_range(*index, 64) => {
            one(format!("/fx/{fx}/par/{index:02}"), F(value.clamp(0.0, 1.0)))
        }
        FxReturnFader { fx, level } if in_range(*fx, s.fx) => {
            fx_returns(desk, *fx).into_iter().map(|a| (format!("{a}/mix/fader"), F(level.clamp(0.0, 1.0)))).collect()
        }
        FxReturnMute { fx, muted } if in_range(*fx, s.fx) => {
            fx_returns(desk, *fx).into_iter().map(|a| (format!("{a}/mix/on"), b(!muted))).collect()
        }
        FxSend { channel, fx, level } if desk == OscDesk::XAir && in_range(*channel, s.inputs) && in_range(*fx, s.fx) => {
            one(format!("/ch/{}/mix/{:02}/level", ch(*channel), 6 + fx), F(level.clamp(0.0, 1.0)))
        }
        _ => vec![],
    }
}

pub fn mix_set(desk: OscDesk, p: &MixParam) -> Vec<Vec<u8>> {
    parts(desk, p).into_iter().map(|(a, v)| encode(&a, &[v])).collect()
}

/// The addresses a query asks for (sending an address with no value makes the desk answer).
pub fn query_addresses(desk: OscDesk, q: &MixQuery) -> Vec<String> {
    let s = shape(desk);
    let chans = 1..=s.inputs;
    let mut v = Vec::new();
    match q {
        MixQuery::Routing => {
            if desk == OscDesk::X32 {
                v.extend(X32_ROUTING_BLOCKS.iter().map(|b| format!("/config/routing/IN/{b}")));
            }
            for c in chans {
                match desk {
                    OscDesk::X32 => v.push(format!("/ch/{}/config/source", ch(c))),
                    OscDesk::XAir => {
                        v.push(format!("/ch/{}/config/insrc", ch(c)));
                        v.push(format!("/ch/{}/preamp/rtnsw", ch(c)));
                    }
                }
            }
            let heads: Vec<u16> = match desk {
                OscDesk::X32 => (0..32).collect(),
                OscDesk::XAir => (1..=16).collect(),
            };
            for h in heads {
                v.push(format!("{}/gain", headamp(desk, h)));
                v.push(format!("{}/phantom", headamp(desk, h)));
            }
        }
        MixQuery::Headamp { headamp: h } if headamp_ok(desk, *h) => {
            v.push(format!("{}/gain", headamp(desk, *h)));
            v.push(format!("{}/phantom", headamp(desk, *h)));
        }
        MixQuery::Bus { bus: n } if in_range(*n, s.buses) => {
            let b = bus(desk, *n);
            v.extend(["mix/fader", "mix/on", "config/name"].iter().map(|k| format!("{b}/{k}")));
            if desk == OscDesk::X32 {
                v.push(format!("{b}/mix/st"));
            }
            for c in chans {
                v.push(format!("/ch/{}/mix/{n:02}/level", ch(c)));
                if desk == OscDesk::X32 {
                    v.push(format!("/ch/{}/mix/{n:02}/on", ch(c)));
                }
            }
        }
        MixQuery::Dcas => {
            for d in 1..=s.dcas {
                v.extend(["fader", "on", "config/name"].iter().map(|k| format!("/dca/{d}/{k}")));
            }
            for g in 1..=s.mute_groups {
                v.push(format!("/config/mute/{g}"));
            }
            for c in chans {
                v.push(format!("/ch/{}/grp/dca", ch(c)));
                v.push(format!("/ch/{}/grp/mute", ch(c)));
            }
        }
        MixQuery::Fx { fx } if in_range(*fx, s.fx) => {
            v.push(format!("/fx/{fx}/type"));
            if desk == OscDesk::X32 {
                v.push(format!("/fx/{fx}/source/l"));
            }
            for a in fx_returns(desk, *fx).iter().take(1) {
                v.push(format!("{a}/mix/fader"));
                v.push(format!("{a}/mix/on"));
            }
            for i in 1..=16 {
                v.push(format!("/fx/{fx}/par/{i:02}"));
            }
            if desk == OscDesk::XAir {
                for c in chans {
                    v.push(format!("/ch/{}/mix/{:02}/level", ch(c), 6 + fx));
                }
            }
        }
        _ => {}
    }
    v
}

pub fn mix_query(desk: OscDesk, q: &MixQuery) -> Vec<Vec<u8>> {
    query_addresses(desk, q).iter().map(|a| encode(a, &[])).collect()
}

/// Turn a reply / live change from the desk into a typed setting.
pub fn mix_decode(desk: OscDesk, address: &str, args: &[OscArg]) -> Option<MixParam> {
    use MixParam::*;
    let s = shape(desk);
    let arg = args.first()?;
    let f = || match arg {
        OscArg::Float(x) => Some(*x),
        OscArg::Int(i) => Some(*i as f32),
        _ => None,
    };
    let i = || match arg {
        OscArg::Int(i) => Some(*i),
        OscArg::Float(x) => Some(x.round() as i32),
        _ => None,
    };
    let on = || i().map(|v| v != 0);
    let text = || match arg {
        OscArg::Str(s) => Some(s.clone()),
        _ => None,
    };
    let parts: Vec<&str> = address.trim_start_matches('/').split('/').collect();
    let num = |k: usize| parts.get(k).and_then(|x| x.parse::<u16>().ok());
    match parts.as_slice() {
        ["ch", c, rest @ ..] => {
            let channel = c.parse::<u8>().ok().filter(|c| in_range(*c, s.inputs))?;
            match rest {
                ["config", "source"] if desk == OscDesk::X32 => Some(InputSource { channel, source: i()?.max(0) as u16 }),
                ["config", "insrc"] if desk == OscDesk::XAir => Some(InputSource { channel, source: i()?.max(0) as u16 }),
                ["preamp", "rtnsw"] if desk == OscDesk::XAir => Some(UsbReturn { channel, on: on()? }),
                ["grp", "dca"] => Some(DcaAssign { channel, mask: i()?.max(0) as u16 }),
                ["grp", "mute"] => Some(MuteGroupAssign { channel, mask: i()?.max(0) as u16 }),
                ["mix", m, k] => {
                    let m: u8 = m.parse().ok()?;
                    match (desk, *k) {
                        (OscDesk::XAir, "level") if (7..=10).contains(&m) => Some(FxSend { channel, fx: m - 6, level: f()? }),
                        (_, "level") if in_range(m, s.buses) => Some(SendLevel { channel, bus: m, level: f()? }),
                        (OscDesk::X32, "on") if in_range(m, s.buses) => Some(SendOn { channel, bus: m, on: on()? }),
                        _ => None,
                    }
                }
                _ => None,
            }
        }
        ["headamp", _, k] => {
            let h = num(1).filter(|h| headamp_ok(desk, *h))?;
            match *k {
                "gain" => Some(PreampGain { headamp: h, db: f()?.clamp(0.0, 1.0) * 72.0 - 12.0 }),
                "phantom" => Some(Phantom { headamp: h, on: on()? }),
                _ => None,
            }
        }
        ["config", "routing", "IN", b] if desk == OscDesk::X32 => {
            let block = X32_ROUTING_BLOCKS.iter().position(|x| x == b)? as u8 + 1;
            Some(InputRouting { block, value: i()?.max(0) as u16 })
        }
        ["config", "mute", _] => {
            let group = num(2).filter(|g| in_range(*g as u8, s.mute_groups))? as u8;
            Some(MuteGroup { group, on: on()? })
        }
        ["bus", _, rest @ ..] => {
            let n = num(1).filter(|n| in_range(*n as u8, s.buses))? as u8;
            match rest {
                ["mix", "fader"] => Some(BusFader { bus: n, level: f()? }),
                ["mix", "on"] => Some(BusMute { bus: n, muted: !on()? }),
                ["mix", "st"] if desk == OscDesk::X32 => Some(BusToMain { bus: n, on: on()? }),
                ["config", "name"] => Some(BusName { bus: n, name: text()? }),
                _ => None,
            }
        }
        ["dca", _, rest @ ..] => {
            let dca = num(1).filter(|n| in_range(*n as u8, s.dcas))? as u8;
            match rest {
                ["fader"] => Some(DcaFader { dca, level: f()? }),
                ["on"] => Some(DcaMute { dca, muted: !on()? }),
                ["config", "name"] => Some(DcaName { dca, name: text()? }),
                _ => None,
            }
        }
        ["fx", _, rest @ ..] => {
            let fx = num(1).filter(|n| in_range(*n as u8, s.fx))? as u8;
            match rest {
                ["type"] => Some(FxType { fx, kind: i()?.max(0) as u16 }),
                ["source", "l"] if desk == OscDesk::X32 => Some(FxSource { fx, source: i()?.max(0) as u16 }),
                ["par", n] => Some(FxParam { fx, index: n.parse().ok().filter(|n| in_range(*n, 64))?, value: f()? }),
                _ => None,
            }
        }
        // X32: FX N's return is the odd channel of its L/R pair; the even one mirrors it.
        ["fxrtn", _, "mix", k] if desk == OscDesk::X32 => {
            let r = num(1).filter(|r| (1..=8).contains(r) && r % 2 == 1)?;
            let fx = r.div_ceil(2) as u8;
            if fx > s.fx {
                return None;
            }
            match *k {
                "fader" => Some(FxReturnFader { fx, level: f()? }),
                "on" => Some(FxReturnMute { fx, muted: !on()? }),
                _ => None,
            }
        }
        ["rtn", _, "mix", k] if desk == OscDesk::XAir => {
            let fx = num(1).filter(|n| in_range(*n as u8, s.fx))? as u8;
            match *k {
                "fader" => Some(FxReturnFader { fx, level: f()? }),
                "on" => Some(FxReturnMute { fx, muted: !on()? }),
                _ => None,
            }
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mixer::osc::decode;

    fn sent(desk: OscDesk, p: &MixParam) -> Vec<(String, OscArg)> {
        mix_set(desk, p)
            .iter()
            .map(|pk| {
                let (a, mut args) = decode(pk).unwrap();
                (a, args.remove(0))
            })
            .collect()
    }

    #[test]
    fn x32_addresses() {
        use MixParam::*;
        let d = OscDesk::X32;
        assert_eq!(sent(d, &InputSource { channel: 5, source: 33 }), vec![("/ch/05/config/source".into(), OscArg::Int(33))]);
        assert_eq!(sent(d, &PreampGain { headamp: 40, db: 24.0 }), vec![("/headamp/040/gain".into(), OscArg::Float(0.5))]);
        assert_eq!(sent(d, &SendLevel { channel: 1, bus: 16, level: 0.75 }), vec![("/ch/01/mix/16/level".into(), OscArg::Float(0.75))]);
        assert_eq!(sent(d, &SendOn { channel: 32, bus: 2, on: false }), vec![("/ch/32/mix/02/on".into(), OscArg::Int(0))]);
        assert_eq!(sent(d, &BusMute { bus: 3, muted: true }), vec![("/bus/03/mix/on".into(), OscArg::Int(0))]);
        assert_eq!(sent(d, &BusToMain { bus: 9, on: true }), vec![("/bus/09/mix/st".into(), OscArg::Int(1))]);
        assert_eq!(sent(d, &DcaFader { dca: 8, level: 0.5 }), vec![("/dca/8/fader".into(), OscArg::Float(0.5))]);
        assert_eq!(sent(d, &DcaAssign { channel: 2, mask: 0b1_0000_0101 }), vec![("/ch/02/grp/dca".into(), OscArg::Int(0b101))]);
        assert_eq!(sent(d, &MuteGroup { group: 6, on: true }), vec![("/config/mute/6".into(), OscArg::Int(1))]);
        assert_eq!(sent(d, &FxType { fx: 1, kind: 10 }), vec![("/fx/1/type".into(), OscArg::Int(10))]);
        assert_eq!(sent(d, &FxParam { fx: 2, index: 3, value: 0.25 }), vec![("/fx/2/par/03".into(), OscArg::Float(0.25))]);
        // FX 2 returns on fxrtn 03 + 04 (stereo pair).
        let r = sent(d, &FxReturnFader { fx: 2, level: 0.6 });
        assert_eq!(r.iter().map(|x| x.0.as_str()).collect::<Vec<_>>(), ["/fxrtn/03/mix/fader", "/fxrtn/04/mix/fader"]);
        // Not on an X32 / out of range: nothing is sent.
        assert!(sent(d, &UsbReturn { channel: 1, on: true }).is_empty());
        assert!(sent(d, &FxSend { channel: 1, fx: 1, level: 0.5 }).is_empty());
        assert!(sent(d, &SendLevel { channel: 1, bus: 17, level: 0.5 }).is_empty());
        assert!(sent(d, &DcaFader { dca: 9, level: 0.5 }).is_empty());
        assert!(sent(d, &FxType { fx: 5, kind: 0 }).is_empty());
        assert!(sent(d, &PreampGain { headamp: 128, db: 0.0 }).is_empty());
    }

    #[test]
    fn xair_addresses() {
        use MixParam::*;
        let d = OscDesk::XAir;
        assert_eq!(sent(d, &InputSource { channel: 3, source: 16 }), vec![("/ch/03/config/insrc".into(), OscArg::Int(16))]);
        assert_eq!(sent(d, &UsbReturn { channel: 3, on: true }), vec![("/ch/03/preamp/rtnsw".into(), OscArg::Int(1))]);
        assert_eq!(sent(d, &PreampGain { headamp: 1, db: -12.0 }), vec![("/headamp/01/gain".into(), OscArg::Float(0.0))]);
        assert_eq!(sent(d, &BusFader { bus: 6, level: 0.75 }), vec![("/bus/6/mix/fader".into(), OscArg::Float(0.75))]);
        assert_eq!(sent(d, &FxSend { channel: 2, fx: 1, level: 0.5 }), vec![("/ch/02/mix/07/level".into(), OscArg::Float(0.5))]);
        assert_eq!(sent(d, &FxReturnMute { fx: 4, muted: false }), vec![("/rtn/4/mix/on".into(), OscArg::Int(1))]);
        assert!(sent(d, &SendLevel { channel: 1, bus: 7, level: 0.5 }).is_empty(), "bus 7 is FX 1 on X Air");
        assert!(sent(d, &SendOn { channel: 1, bus: 1, on: true }).is_empty());
        assert!(sent(d, &BusToMain { bus: 1, on: true }).is_empty());
        assert!(sent(d, &DcaFader { dca: 5, level: 0.5 }).is_empty());
        assert!(sent(d, &InputSource { channel: 17, source: 0 }).is_empty());
        assert!(sent(d, &PreampGain { headamp: 0, db: 0.0 }).is_empty());
    }

    #[test]
    fn everything_sent_decodes_back() {
        use MixParam::*;
        for (desk, params) in [
            (
                OscDesk::X32,
                vec![
                    InputSource { channel: 4, source: 40 },
                    PreampGain { headamp: 80, db: 30.0 },
                    Phantom { headamp: 3, on: true },
                    SendLevel { channel: 9, bus: 12, level: 0.25 },
                    SendOn { channel: 9, bus: 12, on: true },
                    BusFader { bus: 16, level: 0.8 },
                    BusMute { bus: 1, muted: true },
                    BusName { bus: 2, name: "Wedge 2".into() },
                    BusToMain { bus: 13, on: false },
                    DcaFader { dca: 1, level: 0.1 },
                    DcaMute { dca: 2, muted: false },
                    DcaName { dca: 3, name: "Band".into() },
                    DcaAssign { channel: 1, mask: 3 },
                    MuteGroupAssign { channel: 1, mask: 32 },
                    MuteGroup { group: 1, on: false },
                    FxType { fx: 4, kind: 13 },
                    FxParam { fx: 1, index: 12, value: 0.5 },
                    FxReturnFader { fx: 3, level: 0.7 },
                    FxReturnMute { fx: 1, muted: true },
                ],
            ),
            (
                OscDesk::XAir,
                vec![
                    InputSource { channel: 16, source: 17 },
                    UsbReturn { channel: 1, on: true },
                    PreampGain { headamp: 16, db: 60.0 },
                    SendLevel { channel: 1, bus: 6, level: 0.5 },
                    FxSend { channel: 2, fx: 4, level: 0.4 },
                    BusMute { bus: 6, muted: false },
                    DcaFader { dca: 4, level: 0.5 },
                    DcaAssign { channel: 16, mask: 15 },
                    FxType { fx: 2, kind: 5 },
                    FxReturnFader { fx: 4, level: 0.3 },
                ],
            ),
        ] {
            for p in params {
                let pk = mix_set(desk, &p);
                assert!(!pk.is_empty(), "{desk:?} {p:?}");
                let (a, args) = decode(&pk[0]).unwrap();
                let back = mix_decode(desk, &a, &args).unwrap_or_else(|| panic!("{desk:?} no decode for {a}"));
                match (&p, &back) {
                    (PreampGain { headamp: h1, db: a }, PreampGain { headamp: h2, db: b }) => {
                        assert_eq!(h1, h2);
                        assert!((a - b).abs() < 1e-3, "{a} {b}");
                    }
                    _ => assert_eq!(p, back),
                }
            }
        }
    }

    #[test]
    fn every_query_is_answerable() {
        for desk in [OscDesk::X32, OscDesk::XAir] {
            for q in [MixQuery::Routing, MixQuery::Headamp { headamp: 5 }, MixQuery::Bus { bus: 2 }, MixQuery::Dcas, MixQuery::Fx { fx: 1 }] {
                let addrs = query_addresses(desk, &q);
                assert!(!addrs.is_empty(), "{desk:?} {q:?}");
                for a in addrs {
                    let arg = if a.ends_with("name") { OscArg::Str("x".into()) } else { OscArg::Int(1) };
                    assert!(mix_decode(desk, &a, &[arg]).is_some(), "{desk:?} {a}");
                }
            }
        }
        // X32 routing read = 4 blocks + 32 sources + 32 head amps × 2.
        assert_eq!(query_addresses(OscDesk::X32, &MixQuery::Routing).len(), 4 + 32 + 64);
        assert!(query_addresses(OscDesk::X32, &MixQuery::Bus { bus: 17 }).is_empty());
    }

    #[test]
    fn source_decides_the_head_amp() {
        let c = Capabilities::x32();
        // Default routing: In 1 = local 1 (head amp 000), In 32 = local 32 (031).
        assert_eq!(c.headamp_for(1, &[]), Some(0));
        assert_eq!(c.headamp_for(32, &[]), Some(31));
        // In 9-16 patched to AES50-A 1-8 (routing value 4): In 10 → head amp 033.
        assert_eq!(c.headamp_for(10, &[0, 4, 2, 3]), Some(33));
        // AES50-B 9-16 (value 11) on block 1: In 1 → head amp 088.
        assert_eq!(c.headamp_for(1, &[11]), Some(88));
        // Card inputs, USB, FX returns, buses: no remote pre-amp.
        assert_eq!(c.headamp_for(1, &[16]), None);
        assert_eq!(c.headamp_for(39, &[]), None);
        assert_eq!(c.headamp_for(0, &[]), None);
        let x = Capabilities::xair();
        assert_eq!(x.headamp_for(0, &[]), Some(1));
        assert_eq!(x.headamp_for(15, &[]), Some(16));
        assert_eq!(x.headamp_for(16, &[]), None);
        // Routing labels.
        assert_eq!(c.routing.iter().find(|o| o.value == 5).unwrap().label, "AES50-A 9-16");
        assert_eq!(c.routing.len(), 20);
        assert_eq!(c.sources.len(), 65);
    }

    #[test]
    fn decode_ignores_other_addresses() {
        let d = OscDesk::X32;
        assert!(mix_decode(d, "/ch/01/mix/fader", &[OscArg::Float(0.5)]).is_none());
        assert!(mix_decode(d, "/ch/01/eq/1/f", &[OscArg::Float(0.5)]).is_none());
        assert!(mix_decode(d, "/fxrtn/02/mix/fader", &[OscArg::Float(0.5)]).is_none(), "even return mirrors the odd one");
        assert!(mix_decode(OscDesk::XAir, "/ch/01/mix/11/level", &[OscArg::Float(0.5)]).is_none());
        assert!(mix_decode(d, "/ch/33/config/source", &[OscArg::Int(1)]).is_none());
        let fxs = mix_decode(OscDesk::XAir, "/ch/05/mix/09/level", &[OscArg::Float(0.5)]).unwrap();
        assert_eq!(fxs, MixParam::FxSend { channel: 5, fx: 3, level: 0.5 });
    }
}
