//! DMX universes and output protocols.
//!
//! * [`artnet`]  — Art-Net 4 ArtDmx / ArtPoll / ArtPollReply packets
//! * [`sacn`]    — ANSI E1.31 streaming ACN packets, sequence rule, one CID per install
//! * [`sources`] — who is sending each universe (own-CID filter, priority/HTP merge for inputs)
//! * [`enttec`]  — Enttec DMX USB Pro framing, and Open DMX timing notes.
//!   The serial port itself lives in the desktop app (needs the `serialport` crate).

pub mod artnet;
pub mod enttec;
pub mod sacn;
pub mod sources;

use std::collections::BTreeMap;
use std::io;

pub const UNIVERSE_SIZE: usize = 512;

/// One frame of output: universe number -> 512 channel values.
#[derive(Debug, Clone, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct DmxFrame {
    pub universes: BTreeMap<u16, Vec<u8>>,
}

impl DmxFrame {
    pub fn universe_mut(&mut self, u: u16) -> &mut Vec<u8> {
        self.universes.entry(u).or_insert_with(|| vec![0; UNIVERSE_SIZE])
    }

    pub fn get(&self, universe: u16, address: u16) -> u8 {
        if address == 0 || address as usize > UNIVERSE_SIZE {
            return 0;
        }
        self.universes
            .get(&universe)
            .map(|d| d[address as usize - 1])
            .unwrap_or(0)
    }

    /// Set a 1-based DMX address.
    pub fn set(&mut self, universe: u16, address: u16, value: u8) {
        if address == 0 || address as usize > UNIVERSE_SIZE {
            return;
        }
        self.universe_mut(universe)[address as usize - 1] = value;
    }

    /// Linear crossfade between two frames, `t` in 0..=1.
    pub fn lerp(from: &DmxFrame, to: &DmxFrame, t: f32) -> DmxFrame {
        let t = t.clamp(0.0, 1.0);
        let mut out = DmxFrame::default();
        let keys: std::collections::BTreeSet<u16> =
            from.universes.keys().chain(to.universes.keys()).copied().collect();
        for u in keys {
            let zero = vec![0u8; UNIVERSE_SIZE];
            let a = from.universes.get(&u).unwrap_or(&zero);
            let b = to.universes.get(&u).unwrap_or(&zero);
            let data = a
                .iter()
                .zip(b.iter())
                .map(|(&x, &y)| (x as f32 + (y as f32 - x as f32) * t).round() as u8)
                .collect();
            out.universes.insert(u, data);
        }
        out
    }
}

/// Anything that can put a universe on the wire.
pub trait DmxSink: Send {
    fn name(&self) -> String;
    fn send(&mut self, universe: u16, data: &[u8]) -> io::Result<()>;
}

/// Where a show wants its DMX to go. Several can be active at once.
/// Settings every output has live in [`DmxOutput`]; this is the protocol part.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(tag = "type", rename_all = "snake_case"))]
pub enum DmxOutputConfig {
    /// Art-Net to a node's IP (unicast), the network's broadcast (e.g. 192.168.1.255) or
    /// 255.255.255.255. `artnet_universe` is the 15-bit port address (0 = first universe).
    ArtNet { ip: String, universe: u16, artnet_universe: u16 },
    /// sACN multicast (or unicast when `unicast_ip` is set). Also feeds any external visualizer.
    Sacn {
        universe: u16,
        sacn_universe: u16,
        priority: u8,
        unicast_ip: Option<String>,
        /// Shown on other consoles / nodes ("" = "Production Control").
        #[cfg_attr(feature = "serde", serde(default))]
        source_name: String,
        /// E1.31 synchronisation universe (0 = off).
        #[cfg_attr(feature = "serde", serde(default))]
        sync_universe: u16,
    },
    /// Enttec DMX USB Pro (and Pro-compatible widgets). Reliable timing.
    EnttecPro { port: String, universe: u16 },
    /// Enttec Open DMX (FTDI "dumb" interface). Host generates timing — best effort.
    OpenDmx { port: String, universe: u16 },
}

impl DmxOutputConfig {
    pub fn show_universe(&self) -> u16 {
        match self {
            Self::ArtNet { universe, .. }
            | Self::Sacn { universe, .. }
            | Self::EnttecPro { universe, .. }
            | Self::OpenDmx { universe, .. } => *universe,
        }
    }

    pub fn label(&self) -> String {
        match self {
            Self::ArtNet { ip, artnet_universe, .. } => format!("Art-Net {artnet_universe} → {ip}"),
            Self::Sacn { sacn_universe, unicast_ip, .. } => match unicast_ip.as_deref().filter(|s| !s.is_empty()) {
                Some(ip) => format!("sACN {sacn_universe} → {ip}"),
                None => format!("sACN {sacn_universe} (multicast)"),
            },
            Self::EnttecPro { port, .. } => format!("Enttec Pro {port}"),
            Self::OpenDmx { port, .. } => format!("Open DMX {port}"),
        }
    }

    /// What actually leaves the computer: two enabled outputs with the same key send the same
    /// universe to the same place — receivers see two sources and flicker between them.
    fn wire_key(&self) -> String {
        match self {
            Self::ArtNet { ip, artnet_universe, .. } => format!("artnet:{artnet_universe}:{}", ip.trim()),
            Self::Sacn { sacn_universe, unicast_ip, .. } => {
                format!("sacn:{sacn_universe}:{}", unicast_ip.as_deref().map(str::trim).unwrap_or(""))
            }
            Self::EnttecPro { port, .. } | Self::OpenDmx { port, .. } => format!("usb:{port}"),
        }
    }
}

#[cfg(feature = "serde")]
fn yes() -> bool {
    true
}
#[cfg(feature = "serde")]
fn forty() -> u8 {
    40
}

/// One DMX output: the protocol part plus settings every output has.
/// Older show files (protocol fields only) load with the defaults below.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct DmxOutput {
    #[cfg_attr(feature = "serde", serde(flatten))]
    pub kind: DmxOutputConfig,
    #[cfg_attr(feature = "serde", serde(default))]
    pub name: String,
    #[cfg_attr(feature = "serde", serde(default = "yes"))]
    pub enabled: bool,
    /// IPv4 address of the network adapter to send from (None = let the computer choose).
    #[cfg_attr(feature = "serde", serde(default))]
    pub interface: Option<String>,
    /// Packets per second, 1..=44 (DMX's maximum); default 40.
    #[cfg_attr(feature = "serde", serde(default = "forty"))]
    pub refresh_hz: u8,
    /// Send only when something changes, plus a keep-alive every second.
    #[cfg_attr(feature = "serde", serde(default))]
    pub send_on_change: bool,
    /// What to do while this app has nothing lit on the universe (sharing with Lightkey etc.).
    #[cfg_attr(feature = "serde", serde(default))]
    pub when_dark: WhenDark,
}

/// Behaviour while nothing is lit on an output's universe.
///
/// Two consoles sending the same universe make the lights jump between them (most nodes switch
/// between sources, some merge). Going quiet when this app has nothing lit lets another console
/// (Lightkey) keep control without having to remember to pause the output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
pub enum WhenDark {
    /// Go quiet only while another console is heard on this universe (default).
    #[default]
    Auto,
    /// Go quiet whenever nothing is lit, heard or not (another console we can't hear, e.g. Art-Net unicast).
    Quiet,
    /// Always keep sending (a single console; nodes that black out or fixtures that go to
    /// sound-active mode when DMX stops).
    KeepSending,
}

/// How long the universe must stay dark before going quiet. Long enough that a fade to black
/// has finished and the receivers' "hold last look" holds black.
pub const QUIET_AFTER_MS: u64 = 1500;

/// Should an output stop sending now? `dark_for_ms` = how long it has had nothing lit
/// (None = something is lit); `others_heard` = another console is sending this universe.
pub fn should_go_quiet(mode: WhenDark, dark_for_ms: Option<u64>, others_heard: bool) -> bool {
    let dark = dark_for_ms.is_some_and(|ms| ms >= QUIET_AFTER_MS);
    match mode {
        WhenDark::KeepSending => false,
        WhenDark::Quiet => dark,
        WhenDark::Auto => dark && others_heard,
    }
}

impl From<DmxOutputConfig> for DmxOutput {
    fn from(kind: DmxOutputConfig) -> Self {
        Self { kind, name: String::new(), enabled: true, interface: None, refresh_hz: 40, send_on_change: false, when_dark: WhenDark::Auto }
    }
}

impl DmxOutput {
    pub fn show_universe(&self) -> u16 {
        self.kind.show_universe()
    }
    pub fn display_name(&self) -> String {
        if self.name.trim().is_empty() {
            self.kind.label()
        } else {
            self.name.clone()
        }
    }
}

/// A problem between outputs. `blocking` = two outputs would fight (duplicate source).
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct OutputConflict {
    pub a: usize,
    pub b: usize,
    pub blocking: bool,
    pub message: String,
}

fn conflict(a: usize, b: usize, blocking: bool, message: String) -> OutputConflict {
    OutputConflict { a, b, blocking, message }
}

/// Duplicate outputs (blocking) and risky combinations (warnings) among the enabled outputs.
pub fn output_conflicts(outputs: &[DmxOutput]) -> Vec<OutputConflict> {
    let mut out = Vec::new();
    for (a, oa) in outputs.iter().enumerate().filter(|(_, o)| o.enabled) {
        for (b, ob) in outputs.iter().enumerate().skip(a + 1).filter(|(_, o)| o.enabled) {
            if oa.kind.wire_key() == ob.kind.wire_key() {
                let what = match &oa.kind {
                    DmxOutputConfig::EnttecPro { .. } | DmxOutputConfig::OpenDmx { .. } => "use the same USB port".to_string(),
                    k => format!("both send {}", k.label()),
                };
                out.push(conflict(a, b, true, format!(
                    "Outputs {} and {} {what}. Receivers would flicker between them — remove or disable one.",
                    a + 1,
                    b + 1
                )));
            } else if oa.show_universe() == ob.show_universe()
                && matches!(
                    (&oa.kind, &ob.kind),
                    (DmxOutputConfig::Sacn { .. }, DmxOutputConfig::ArtNet { .. }) | (DmxOutputConfig::ArtNet { .. }, DmxOutputConfig::Sacn { .. })
                )
            {
                out.push(conflict(a, b, false, format!(
                    "Outputs {} and {} send show universe {} as both sACN and Art-Net. If one node listens to both it may merge or flip between them.",
                    a + 1,
                    b + 1,
                    oa.show_universe()
                )));
            }
        }
    }
    out
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_get_lerp() {
        let mut a = DmxFrame::default();
        let mut b = DmxFrame::default();
        a.set(1, 1, 0);
        b.set(1, 1, 200);
        b.set(1, 512, 100);
        let mid = DmxFrame::lerp(&a, &b, 0.5);
        assert_eq!(mid.get(1, 1), 100);
        assert_eq!(mid.get(1, 512), 50);
        assert_eq!(mid.get(1, 513), 0);
    }

    fn sacn(show: u16, u: u16, ip: Option<&str>) -> DmxOutput {
        DmxOutputConfig::Sacn { universe: show, sacn_universe: u, priority: 100, unicast_ip: ip.map(Into::into), source_name: String::new(), sync_universe: 0 }.into()
    }

    #[test]
    fn quiet_only_when_dark_long_enough() {
        use super::{should_go_quiet, WhenDark::*, QUIET_AFTER_MS as Q};
        assert!(!should_go_quiet(Auto, None, true), "something lit: keep sending");
        assert!(!should_go_quiet(Auto, Some(Q - 1), true), "fade still finishing");
        assert!(should_go_quiet(Auto, Some(Q), true), "dark + Lightkey heard: hand over");
        assert!(!should_go_quiet(Auto, Some(Q * 10), false), "alone: keep the lights black");
        assert!(should_go_quiet(Quiet, Some(Q), false));
        assert!(!should_go_quiet(KeepSending, Some(Q * 10), true));
    }

    #[test]
    fn duplicate_outputs_are_blocked() {
        // "+ sACN" pressed twice with the defaults.
        let c = output_conflicts(&[sacn(1, 1, None), sacn(1, 1, None)]);
        assert_eq!(c.len(), 1);
        assert!(c[0].blocking);
        // Different universes, or the same universe unicast to two different nodes: fine.
        assert!(output_conflicts(&[sacn(1, 1, None), sacn(2, 2, None)]).is_empty());
        assert!(output_conflicts(&[sacn(1, 1, Some("10.0.0.5")), sacn(1, 1, Some("10.0.0.6"))]).is_empty());
        // Two show universes into the same sACN universe also fight.
        assert!(output_conflicts(&[sacn(1, 1, None), sacn(2, 1, None)])[0].blocking);
        // A disabled duplicate is fine.
        let mut off = sacn(1, 1, None);
        off.enabled = false;
        assert!(output_conflicts(&[sacn(1, 1, None), off]).is_empty());
        // sACN + Art-Net of the same show universe: a warning, not a block.
        let art: DmxOutput = DmxOutputConfig::ArtNet { ip: "192.168.1.255".into(), universe: 1, artnet_universe: 0 }.into();
        let c = output_conflicts(&[sacn(1, 1, None), art]);
        assert_eq!(c.len(), 1);
        assert!(!c[0].blocking);
    }
}
