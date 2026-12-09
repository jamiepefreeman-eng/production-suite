//! Look -> DMX (for output) and DMX -> visual state (for the Visualizer).
//!
//! Because the Visualizer works from DMX rather than from the look, it shows
//! exactly what the rig receives — and it can also show DMX arriving from an
//! external console (e.g. Lightkey over sACN/Art-Net).

use super::{Attr, FixtureProfile, Look, Rgb};
use crate::dmx::DmxFrame;
use crate::show::Show;

const WHITE: Rgb = Rgb::new(1.0, 1.0, 1.0);

fn to_byte(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn put(frame: &mut DmxFrame, universe: u16, base: u16, profile: &FixtureProfile, attr: Attr, value: u8) {
    if let Some(off) = profile.offset(&attr) {
        frame.set(universe, base + off, value);
    }
}

fn put16(frame: &mut DmxFrame, universe: u16, base: u16, profile: &FixtureProfile, coarse: Attr, fine: Attr, v: f32) {
    let v = (v.clamp(0.0, 1.0) * 65535.0).round() as u16;
    put(frame, universe, base, profile, coarse, (v >> 8) as u8);
    put(frame, universe, base, profile, fine, (v & 0xFF) as u8);
}

pub fn render_look(show: &Show, look: &Look) -> DmxFrame {
    let mut frame = DmxFrame::default();
    for fx in &show.fixtures {
        let Some(p) = show.profile(&fx.profile_id) else { continue };
        let (u, base) = (fx.universe, fx.address);
        // Defaults first.
        for (i, ch) in p.channels.iter().enumerate() {
            frame.set(u, base + i as u16, ch.default);
        }
        let st = look.fixtures.get(&fx.id).cloned().unwrap_or_default();
        let intensity = st.intensity.unwrap_or(0.0).clamp(0.0, 1.0);
        let color = st.color.unwrap_or(WHITE);
        let has_dimmer = p.has(&Attr::Dimmer);

        if has_dimmer {
            put(&mut frame, u, base, p, Attr::Dimmer, to_byte(intensity));
        }
        if p.has_rgb() {
            let scale = if has_dimmer { 1.0 } else { intensity };
            let (mut r, mut g, mut b) = (color.r, color.g, color.b);
            if p.has(&Attr::White) {
                let w = r.min(g).min(b);
                r -= w;
                g -= w;
                b -= w;
                put(&mut frame, u, base, p, Attr::White, to_byte(w * scale));
            }
            put(&mut frame, u, base, p, Attr::Red, to_byte(r * scale));
            put(&mut frame, u, base, p, Attr::Green, to_byte(g * scale));
            put(&mut frame, u, base, p, Attr::Blue, to_byte(b * scale));
        } else if p.has_cmy() {
            // Subtractive mixing: cyan filters red, etc. Brightness comes from the dimmer.
            put(&mut frame, u, base, p, Attr::Cyan, to_byte(1.0 - color.r));
            put(&mut frame, u, base, p, Attr::Magenta, to_byte(1.0 - color.g));
            put(&mut frame, u, base, p, Attr::Yellow, to_byte(1.0 - color.b));
        } else if !p.color_wheel.is_empty() {
            if let Some(slot) = p
                .color_wheel
                .iter()
                .min_by(|a, b| a.rgb.distance(&color).total_cmp(&b.rgb.distance(&color)))
            {
                put(&mut frame, u, base, p, Attr::ColorWheel, slot.dmx);
            }
        }
        if let Some(g) = st.gobo {
            if let Some(v) = p.gobo_slots.get(g as usize) {
                put(&mut frame, u, base, p, Attr::Gobo, *v);
            }
        }
        if let Some(pan) = st.pan {
            put16(&mut frame, u, base, p, Attr::Pan, Attr::PanFine, pan);
        }
        if let Some(tilt) = st.tilt {
            put16(&mut frame, u, base, p, Attr::Tilt, Attr::TiltFine, tilt);
        }
        // Extras last, so they win over the automatic colour mix.
        for (k, v) in &st.params {
            if let Some(i) = k.strip_prefix("ch").and_then(|n| n.parse::<u16>().ok()) {
                if (i as usize) < p.channels.len() {
                    frame.set(u, base + i, to_byte(*v));
                }
            } else if let Some(a) = Attr::from_key(k) {
                put(&mut frame, u, base, p, a, to_byte(*v));
            }
        }
    }
    frame
}

/// What the Visualizer needs to draw one fixture.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct FixtureVisual {
    pub id: u32,
    pub intensity: f32,
    pub color: Rgb,
    pub pan: f32,
    pub tilt: f32,
    pub gobo: u8,
}

fn get(frame: &DmxFrame, u: u16, base: u16, p: &FixtureProfile, attr: Attr) -> Option<u8> {
    p.offset(&attr).map(|o| frame.get(u, base + o))
}

/// True when nothing on this universe gives out light: every patched fixture's dimmer is at 0
/// (or, without a dimmer, its colour/white emitters are), and unpatched channels are 0.
/// Pan/tilt, gobos and other defaults don't count — a parked mover with its dimmer closed is dark.
/// Used to let another console (Lightkey) take over while this app shows nothing.
pub fn universe_is_dark(show: &Show, universe: u16, data: &[u8]) -> bool {
    let at = |addr: u16| data.get(addr as usize - 1).copied().unwrap_or(0);
    let mut patched = vec![false; data.len()];
    for fx in show.fixtures.iter().filter(|f| f.universe == universe) {
        let Some(p) = show.profile(&fx.profile_id) else { continue };
        for i in 0..p.channels.len() {
            if let Some(m) = patched.get_mut(fx.address as usize - 1 + i) {
                *m = true;
            }
        }
        let emitters = [Attr::Red, Attr::Green, Attr::Blue, Attr::White, Attr::Amber, Attr::Uv, Attr::Lime];
        let lit = if let Some(o) = p.offset(&Attr::Dimmer) {
            at(fx.address + o) > 0
        } else if emitters.iter().any(|a| p.has(a)) {
            emitters.iter().filter_map(|a| p.offset(a)).any(|o| at(fx.address + o) > 0)
        } else {
            // No dimmer and no emitters (fogger, unknown): dark only at its defaults.
            p.channels.iter().enumerate().any(|(i, c)| at(fx.address + i as u16) != c.default)
        };
        if lit {
            return false;
        }
    }
    data.iter().zip(&patched).all(|(v, p)| *p || *v == 0)
}

pub fn decode_visuals(show: &Show, frame: &DmxFrame) -> Vec<FixtureVisual> {
    let mut out = Vec::with_capacity(show.fixtures.len());
    for fx in &show.fixtures {
        let Some(p) = show.profile(&fx.profile_id) else { continue };
        let (u, base) = (fx.universe, fx.address);
        let f = |a: Attr| get(frame, u, base, p, a).map(|v| v as f32 / 255.0);
        let w = f(Attr::White).unwrap_or(0.0);
        let mut color = if p.has_rgb() {
            Rgb::new(
                f(Attr::Red).unwrap_or(0.0) + w,
                f(Attr::Green).unwrap_or(0.0) + w,
                f(Attr::Blue).unwrap_or(0.0) + w,
            )
        } else if p.has_cmy() {
            Rgb::new(1.0 - f(Attr::Cyan).unwrap_or(0.0), 1.0 - f(Attr::Magenta).unwrap_or(0.0), 1.0 - f(Attr::Yellow).unwrap_or(0.0))
        } else if let Some(cw) = get(frame, u, base, p, Attr::ColorWheel) {
            p.color_wheel
                .iter()
                .min_by_key(|s| (s.dmx as i16 - cw as i16).abs())
                .map(|s| s.rgb)
                .unwrap_or(WHITE)
        } else {
            WHITE
        };
        let intensity = match f(Attr::Dimmer) {
            Some(d) => d,
            None => {
                // RGB-only fixture: brightness lives in the color channels.
                let m = color.r.max(color.g).max(color.b);
                if m > 0.0 {
                    color = Rgb::new(color.r / m, color.g / m, color.b / m);
                }
                m.min(1.0)
            }
        };
        let pt = |c: Attr, fi: Attr| -> f32 {
            match (get(frame, u, base, p, c), get(frame, u, base, p, fi)) {
                (Some(hi), Some(lo)) => ((hi as u16) << 8 | lo as u16) as f32 / 65535.0,
                (Some(hi), None) => hi as f32 / 255.0,
                _ => 0.5,
            }
        };
        let gobo_val = get(frame, u, base, p, Attr::Gobo).unwrap_or(0);
        let gobo = p
            .gobo_slots
            .iter()
            .enumerate()
            .min_by_key(|(_, v)| (**v as i16 - gobo_val as i16).abs())
            .map(|(i, _)| i as u8)
            .unwrap_or(0);
        out.push(FixtureVisual {
            id: fx.id,
            intensity,
            color: Rgb::new(color.r.min(1.0), color.g.min(1.0), color.b.min(1.0)),
            pan: pt(Attr::Pan, Attr::PanFine),
            tilt: pt(Attr::Tilt, Attr::TiltFine),
            gobo,
        });
    }
    out
}

#[cfg(test)]
mod cmy_tests {
    use super::*;
    use crate::lighting::{ChannelDef, Fixture, FixtureKind, FixtureState};

    #[test]
    fn dark_universe_ignores_pan_tilt_but_not_light() {
        let show = crate::demo::demo_show();
        let mut look = Look::default();
        let ids: Vec<u32> = show.fixtures.iter().map(|f| f.id).collect();
        for id in &ids {
            look.fixtures.insert(*id, FixtureState { intensity: Some(0.0), pan: Some(0.3), tilt: Some(0.7), ..Default::default() });
        }
        let frame = render_look(&show, &look);
        for u in frame.universes.keys() {
            assert!(universe_is_dark(&show, *u, &frame.universes[u]), "universe {u} is dark with dimmers at 0");
        }
        // One light at 50% makes its universe lit.
        let fx = &show.fixtures[0];
        look.fixtures.get_mut(&fx.id).unwrap().intensity = Some(0.5);
        let frame = render_look(&show, &look);
        assert!(!universe_is_dark(&show, fx.universe, &frame.universes[&fx.universe]));
        // An unpatched channel above 0 (e.g. the Flash test) counts as lit.
        let mut data = vec![0u8; 512];
        data[511] = 255;
        assert!(!universe_is_dark(&Show::default(), 1, &data));
        assert!(universe_is_dark(&Show::default(), 1, &[0u8; 512]));
    }

    /// Subtractive colour: red light = no cyan, full magenta and yellow — and it decodes back.
    #[test]
    fn cmy_fixture_mixes_and_decodes() {
        let ch = |attr| ChannelDef { attr, default: 0, name: String::new() };
        let mut show = Show::default();
        show.profiles.push(FixtureProfile {
            id: "cmy".into(),
            manufacturer: "T".into(),
            model: "CMY Spot".into(),
            mode: "4ch".into(),
            kind: FixtureKind::MovingSpot,
            channels: vec![ch(Attr::Dimmer), ch(Attr::Cyan), ch(Attr::Magenta), ch(Attr::Yellow)],
            gobo_slots: vec![],
            color_wheel: vec![],
            pan_range: 0.0,
            tilt_range: 0.0,
            beam_angle: 20.0,
            needs_verification: false,
            needs_profile: false,
        });
        show.fixtures.push(Fixture { id: 1, name: "A".into(), profile_id: "cmy".into(), universe: 1, address: 10, position: [0.0; 3], rotation: [0.0; 3] });
        let mut look = Look::default();
        *look.state_mut(1) = FixtureState { intensity: Some(1.0), color: Some(Rgb::new(1.0, 0.0, 0.0)), ..Default::default() };
        let frame = render_look(&show, &look);
        assert_eq!([frame.get(1, 10), frame.get(1, 11), frame.get(1, 12), frame.get(1, 13)], [255, 0, 255, 255]);
        let v = &decode_visuals(&show, &frame)[0];
        assert_eq!((v.color.r, v.color.g, v.color.b), (1.0, 0.0, 0.0));
    }

    #[test]
    fn extra_channels_by_attribute_or_number_override_the_mix() {
        use crate::lighting::{ChannelDef, Fixture, FixtureKind, FixtureState};
        let ch = |attr: Attr| ChannelDef { attr, name: String::new(), default: 0 };
        let profile = FixtureProfile {
            id: "p".into(),
            manufacturer: "M".into(),
            model: "Wash".into(),
            mode: "7ch".into(),
            kind: FixtureKind::Wash,
            channels: vec![ch(Attr::Dimmer), ch(Attr::Red), ch(Attr::Green), ch(Attr::Blue), ch(Attr::White), ch(Attr::Zoom), ch(Attr::Other)],
            gobo_slots: vec![],
            color_wheel: vec![],
            pan_range: 0.0,
            tilt_range: 0.0,
            beam_angle: 20.0,
            needs_verification: false,
            needs_profile: false,
        };
        let mut show = Show::default();
        show.profiles.push(profile);
        show.fixtures.push(Fixture { id: 1, name: "W".into(), profile_id: "p".into(), universe: 1, address: 10, position: [0.0; 3], rotation: [0.0; 3] });
        let mut st = FixtureState { intensity: Some(1.0), color: Some(Rgb::new(1.0, 1.0, 1.0)), ..Default::default() };
        st.params.insert("zoom".into(), 1.0);
        st.params.insert("white".into(), 0.0); // white off although the colour is white
        st.params.insert("ch6".into(), 0.5);
        st.params.insert("ch99".into(), 1.0); // past the footprint: ignored
        st.params.insert("prism".into(), 1.0); // the fixture has none: ignored
        let mut look = Look::default();
        look.fixtures.insert(1, st);
        let f = render_look(&show, &look);
        assert_eq!(f.get(1, 10 + 5), 255, "zoom");
        assert_eq!(f.get(1, 10 + 4), 0, "white overridden");
        assert_eq!(f.get(1, 10 + 6), 128, "channel 7 by number");
        assert_eq!(f.get(1, 10 + 7), 0, "nothing written past the fixture");
    }
}
