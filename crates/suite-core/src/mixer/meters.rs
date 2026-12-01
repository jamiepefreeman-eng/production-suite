//! Signal meters from Behringer / Midas desks (the LED strips on the console).
//!
//! The desk streams meters for ~10 s after `/meters ,s "/meters/1"`; send it again every few
//! seconds to keep them coming (`MixerConnection` does). Replies are `/meters/1` with one OSC blob:
//!
//! * **X32 / M32** — int32 count (little-endian), then `count` float32 LE, linear 0..1 (1.0 = 0 dBFS):
//!   32 input channels, 32 gate gain-reduction, 32 compressor gain-reduction (96 values).
//! * **X Air** — int32 count (LE), then `count` int16 LE in 1/256 dB; the first 16 are the channels.
//!   No gain-reduction in this packet.
//!
//! From the community "Unofficial X32/M32 OSC Remote Protocol" and X Air notes. VERIFY on a real
//! desk: byte order, count, and whether X32 gain-reduction is "gain" (1.0 = no reduction, used here).

use super::osc::{encode, OscArg};

/// Silence (meters don't go lower).
pub const FLOOR_DB: f32 = -90.0;

/// Latest meter frame, all in dB.
#[derive(Debug, Clone, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct MixerMeters {
    /// Input channel 1.. level in dBFS (`FLOOR_DB` = nothing). Pre-fader, post-gain.
    pub levels: Vec<f32>,
    /// Gate gain reduction per channel, dB ≥ 0. Empty when the desk doesn't report it.
    pub gate_gr: Vec<f32>,
    /// Compressor gain reduction per channel, dB ≥ 0. Empty when the desk doesn't report it.
    pub comp_gr: Vec<f32>,
}

pub fn request() -> Vec<u8> {
    encode("/meters", &[OscArg::Str("/meters/1".into())])
}

fn lin_to_db(v: f32) -> f32 {
    if v.is_finite() && v > 0.0 {
        (20.0 * v.log10()).clamp(FLOOR_DB, 12.0)
    } else {
        FLOOR_DB
    }
}

/// Gain (1.0 = untouched) → dB of reduction.
fn gain_to_gr(v: f32) -> f32 {
    if !v.is_finite() || v <= 0.0 || v >= 1.0 {
        0.0
    } else {
        (-20.0 * v.log10()).clamp(0.0, 80.0)
    }
}

fn blob<'a>(address: &str, args: &'a [OscArg]) -> Option<&'a [u8]> {
    if address != "/meters/1" {
        return None;
    }
    match args.first()? {
        OscArg::Blob(b) => Some(b),
        _ => None,
    }
}

fn count(b: &[u8]) -> Option<usize> {
    Some(i32::from_le_bytes(b.get(0..4)?.try_into().ok()?).max(0) as usize)
}

pub fn decode_x32(address: &str, args: &[OscArg]) -> Option<MixerMeters> {
    let b = blob(address, args)?;
    let n = count(b)?.min((b.len() - 4) / 4);
    if n < 32 {
        return None;
    }
    let vals: Vec<f32> =
        (0..n).map(|i| f32::from_le_bytes(b[4 + i * 4..8 + i * 4].try_into().unwrap())).collect();
    let part = |r: std::ops::Range<usize>, f: fn(f32) -> f32| -> Vec<f32> {
        if vals.len() >= r.end {
            vals[r].iter().map(|v| f(*v)).collect()
        } else {
            vec![]
        }
    };
    Some(MixerMeters { levels: part(0..32, lin_to_db), gate_gr: part(32..64, gain_to_gr), comp_gr: part(64..96, gain_to_gr) })
}

pub fn decode_xair(address: &str, args: &[OscArg]) -> Option<MixerMeters> {
    let b = blob(address, args)?;
    let n = count(b)?.min((b.len() - 4) / 2);
    if n < 16 {
        return None;
    }
    let levels = (0..16)
        .map(|i| (i16::from_le_bytes([b[4 + i * 2], b[5 + i * 2]]) as f32 / 256.0).clamp(FLOOR_DB, 12.0))
        .collect();
    Some(MixerMeters { levels, gate_gr: vec![], comp_gr: vec![] })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mixer::osc::decode;

    fn x32_packet(vals: &[f32]) -> Vec<u8> {
        let mut b = (vals.len() as i32).to_le_bytes().to_vec();
        for v in vals {
            b.extend_from_slice(&v.to_le_bytes());
        }
        encode("/meters/1", &[OscArg::Blob(b)])
    }

    #[test]
    fn x32_levels_and_gain_reduction() {
        let mut vals = vec![0.0f32; 96];
        vals[0] = 1.0; // ch1 at 0 dBFS
        vals[1] = 0.1; // ch2 at -20
        vals[32] = 0.5; // ch1 gate pulling ~6 dB
        vals[33] = 1.0; // ch2 gate open
        vals[64 + 1] = 0.25; // ch2 compressor ~12 dB
        let (a, args) = decode(&x32_packet(&vals)).unwrap();
        let m = decode_x32(&a, &args).unwrap();
        assert_eq!(m.levels.len(), 32);
        assert!((m.levels[0] - 0.0).abs() < 0.01);
        assert!((m.levels[1] + 20.0).abs() < 0.01);
        assert_eq!(m.levels[2], FLOOR_DB);
        assert!((m.gate_gr[0] - 6.02).abs() < 0.05);
        assert_eq!(m.gate_gr[1], 0.0);
        assert!((m.comp_gr[1] - 12.04).abs() < 0.05);
        assert_eq!(m.comp_gr[0], 0.0); // 0.0 read as "nothing reported"
    }

    #[test]
    fn xair_levels_in_256ths_of_a_db() {
        let mut b = 40i32.to_le_bytes().to_vec();
        for i in 0..40i16 {
            let db: i16 = if i == 0 { -18 * 256 } else if i == 1 { 0 } else { -90 * 256 };
            b.extend_from_slice(&db.to_le_bytes());
        }
        let (a, args) = decode(&encode("/meters/1", &[OscArg::Blob(b)])).unwrap();
        let m = decode_xair(&a, &args).unwrap();
        assert_eq!(m.levels.len(), 16);
        assert_eq!(m.levels[0], -18.0);
        assert_eq!(m.levels[1], 0.0);
        assert_eq!(m.levels[5], FLOOR_DB);
        assert!(m.gate_gr.is_empty());
    }

    #[test]
    fn ignores_other_messages_and_short_blobs() {
        assert!(decode_x32("/ch/01/mix/fader", &[OscArg::Float(0.5)]).is_none());
        assert!(decode_x32("/meters/1", &[OscArg::Blob(vec![1, 0, 0, 0, 0, 0, 0, 0])]).is_none());
        assert!(decode_xair("/meters/1", &[OscArg::Blob(vec![])]).is_none());
        let (a, _) = decode(&request()).unwrap();
        assert_eq!(a, "/meters");
    }
}
