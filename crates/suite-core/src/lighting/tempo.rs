//! The master tempo: one clock (BPM + where the beat is) that every effect follows.
//!
//! Times are seconds since the engine started (`f64`), so the clock is a pure value that
//! tests can drive. The beat count is continuous: changing the BPM, tapping or nudging never
//! makes running effects jump — only their speed changes from that moment on.

pub const MIN_BPM: f32 = 20.0;
pub const MAX_BPM: f32 = 300.0;
pub const DEFAULT_BPM: f32 = 120.0;
/// A tap more than this long after the previous one starts a new count.
pub const TAP_RESET_S: f64 = 2.0;
/// How many tap intervals are averaged (the brief asks for the last 4–8).
pub const TAP_INTERVALS: usize = 8;
/// MIDI clock: 24 ticks per beat. Average over two beats so jitter doesn't wobble the BPM.
const MIDI_TICKS_PER_BEAT: usize = 24;
const MIDI_WINDOW: usize = 48;

pub fn clamp_bpm(bpm: f32) -> f32 {
    if bpm.is_finite() {
        bpm.clamp(MIN_BPM, MAX_BPM)
    } else {
        DEFAULT_BPM
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct TempoClock {
    bpm: f32,
    /// Time (s) at which the beat count was 0.
    anchor: f64,
    taps: Vec<f64>,
    midi_ticks: Vec<f64>,
}

impl Default for TempoClock {
    fn default() -> Self {
        Self::new(DEFAULT_BPM)
    }
}

impl TempoClock {
    pub fn new(bpm: f32) -> Self {
        Self { bpm: clamp_bpm(bpm), anchor: 0.0, taps: Vec::new(), midi_ticks: Vec::new() }
    }

    pub fn bpm(&self) -> f32 {
        self.bpm
    }

    /// Beats since the start (fractional). Effects use this, not wall-clock time.
    pub fn beat_at(&self, t: f64) -> f64 {
        (t - self.anchor) * self.bpm as f64 / 60.0
    }

    /// Where we are in a cycle of `beats_per_cycle` beats, 0..1.
    pub fn phase(&self, t: f64, beats_per_cycle: f64) -> f32 {
        if beats_per_cycle <= 0.0 {
            return 0.0;
        }
        (self.beat_at(t) / beats_per_cycle).rem_euclid(1.0) as f32
    }

    /// 0..1 inside the current beat (0 = on the beat) — drives the flashing tempo light.
    pub fn beat_phase(&self, t: f64) -> f32 {
        self.phase(t, 1.0)
    }

    /// Change the BPM from time `t` on, keeping the beat count continuous.
    pub fn set_bpm(&mut self, bpm: f32, t: f64) {
        let beat = self.beat_at(t);
        self.bpm = clamp_bpm(bpm);
        self.anchor = t - beat * 60.0 / self.bpm as f64;
    }

    /// Tap tempo. Returns the new BPM once there are two taps close enough together.
    /// Averages the last [`TAP_INTERVALS`] intervals, starts again after a [`TAP_RESET_S`] gap,
    /// and puts the beat ("1") on the tap.
    pub fn tap(&mut self, t: f64) -> Option<f32> {
        if self.taps.last().is_some_and(|last| t - last > TAP_RESET_S || t <= *last) {
            self.taps.clear();
        }
        self.taps.push(t);
        if self.taps.len() > TAP_INTERVALS + 1 {
            self.taps.remove(0);
        }
        if self.taps.len() >= 2 {
            let span = self.taps.last().unwrap() - self.taps[0];
            let avg = span / (self.taps.len() - 1) as f64;
            self.set_bpm((60.0 / avg) as f32, t);
        }
        self.align_to_beat(t);
        (self.taps.len() >= 2).then_some(self.bpm)
    }

    /// How many taps are in the current count (for "tap again…" hints).
    pub fn tap_count(&self) -> usize {
        self.taps.len()
    }

    /// Put a beat exactly at `t` (rounding the count), so the tap / MIDI start is the "1".
    pub fn align_to_beat(&mut self, t: f64) {
        let beat = self.beat_at(t).round();
        self.anchor = t - beat * 60.0 / self.bpm as f64;
    }

    /// One MIDI clock tick (0xF8). Returns the BPM when it has moved by ≥ 0.5 BPM.
    pub fn midi_tick(&mut self, t: f64) -> Option<f32> {
        if self.midi_ticks.last().is_some_and(|last| t - last > 1.0 || t <= *last) {
            self.midi_ticks.clear(); // the clock stopped, or time went backwards
        }
        self.midi_ticks.push(t);
        if self.midi_ticks.len() > MIDI_WINDOW + 1 {
            self.midi_ticks.remove(0);
        }
        if self.midi_ticks.len() <= MIDI_TICKS_PER_BEAT {
            return None;
        }
        let span = self.midi_ticks.last().unwrap() - self.midi_ticks[0];
        let per_tick = span / (self.midi_ticks.len() - 1) as f64;
        let bpm = clamp_bpm((60.0 / (per_tick * MIDI_TICKS_PER_BEAT as f64)) as f32);
        if (bpm - self.bpm).abs() >= 0.5 {
            self.set_bpm((bpm * 10.0).round() / 10.0, t);
            Some(self.bpm)
        } else {
            None
        }
    }

    /// MIDI Start (0xFA): the next beat is "1", and old ticks no longer count.
    pub fn midi_start(&mut self, t: f64) {
        self.midi_ticks.clear();
        self.align_to_beat(t);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-6
    }

    #[test]
    fn beats_follow_bpm_and_stay_continuous() {
        let mut c = TempoClock::new(120.0);
        assert!(close(c.beat_at(1.0), 2.0));
        assert!((c.phase(1.0, 4.0) - 0.5).abs() < 1e-6, "2 of 4 beats");
        // Halve the tempo at t = 1: the count carries on from 2 beats.
        c.set_bpm(60.0, 1.0);
        assert!(close(c.beat_at(1.0), 2.0));
        assert!(close(c.beat_at(2.0), 3.0));
        c.set_bpm(1000.0, 2.0);
        assert_eq!(c.bpm(), MAX_BPM);
        c.set_bpm(f32::NAN, 2.0);
        assert_eq!(c.bpm(), DEFAULT_BPM);
    }

    #[test]
    fn tap_averages_resets_and_sets_the_downbeat() {
        let mut c = TempoClock::new(120.0);
        assert_eq!(c.tap(10.0), None, "one tap isn't a tempo yet");
        assert_eq!(c.tap(10.5), Some(120.0));
        // Slightly uneven taps average out: intervals 0.6, 0.4 → 0.5 s = 120 BPM… then 100 BPM taps.
        let mut c = TempoClock::new(90.0);
        for t in [0.0, 0.6, 1.0, 1.6, 2.0] {
            c.tap(t);
        }
        assert!((c.bpm() - 120.0).abs() < 0.01, "{}", c.bpm());
        assert!(c.beat_phase(2.0) < 1e-4, "the last tap is on the beat");
        // A pause longer than 2 s starts a new count.
        c.tap(5.0);
        assert_eq!(c.tap_count(), 1);
        for t in [5.6, 6.2, 6.8] {
            c.tap(t);
        }
        assert!((c.bpm() - 100.0).abs() < 0.01);
        // Only the last 8 intervals count.
        let mut c = TempoClock::new(120.0);
        for i in 0..20 {
            c.tap(i as f64 * 0.5);
        }
        assert_eq!(c.tap_count(), TAP_INTERVALS + 1);
    }

    #[test]
    fn midi_clock_sets_tempo() {
        let mut c = TempoClock::new(120.0);
        // 128 BPM = 24 ticks every 60/128 s.
        let dt = 60.0 / 128.0 / 24.0;
        let mut got = None;
        for i in 0..60 {
            if let Some(b) = c.midi_tick(1.0 + i as f64 * dt) {
                got = Some(b);
            }
        }
        assert_eq!(got, Some(128.0));
        // A steady clock doesn't keep re-announcing the same tempo.
        assert_eq!(c.midi_tick(1.0 + 60.0 * dt), None);
        c.midi_start(5.0);
        assert!(c.beat_phase(5.0) < 1e-4);
    }
}
