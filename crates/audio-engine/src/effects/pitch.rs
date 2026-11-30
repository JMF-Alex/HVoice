//! Real-time pitch shifter.
//!
//! Classic dual-tap delay-line ("rotating tape head") design: the input is written into a
//! delay line and read back by two taps whose delay sweeps linearly. A tap sweeping at rate
//! `1 - ratio` samples/sample replays audio at `ratio` x speed, which shifts pitch by `ratio`.
//! When one tap wraps around the window, the other is at full gain; the two taps are
//! crossfaded with sin^2/cos^2 windows that sum to exactly 1.
//!
//! Latency is about half the window (~15 ms at the 30 ms window used here). Unlike phase
//! vocoders it needs no FFT block, which keeps latency low enough for live voice. The cost is
//! a mild "flutter" at the window rate, the usual trade-off of voice changers.

use super::filters::{DelayLine, hann};
use super::{Effect, EffectConfig};

const WINDOW_MS: f32 = 30.0;

pub struct PitchShifter {
    delay: DelayLine,
    window: f32,
    /// Tap phase in 0..1; tap A delay = phase * window, tap B is half a window apart.
    phase: f32,
    phase_inc: f32,
    bypass: bool,
}

impl PitchShifter {
    pub fn new(sr: f32) -> Self {
        let window = (WINDOW_MS * 0.001 * sr).round();
        Self {
            delay: DelayLine::new(window as usize + 4),
            window,
            phase: 0.0,
            phase_inc: 0.0,
            bypass: true,
        }
    }
}

impl Effect for PitchShifter {
    fn process(&mut self, buf: &mut [f32]) {
        if self.bypass {
            return;
        }
        for s in buf.iter_mut() {
            self.delay.push(*s);
            let pa = self.phase;
            let pb = (self.phase + 0.5).fract();
            let a = self.delay.read(pa * self.window + 1.0);
            let b = self.delay.read(pb * self.window + 1.0);
            // hann(p) is 0 where a tap's delay jumps, and hann(p) + hann(p + 0.5) == 1.
            *s = a * hann(pa) + b * hann(pb);
            self.phase = (self.phase + self.phase_inc).rem_euclid(1.0);
        }
    }

    fn set(&mut self, config: &EffectConfig) {
        if let EffectConfig::PitchShift { semitones } = *config {
            let semitones = semitones.clamp(-12.0, 12.0);
            // Exactly 0 is a true bypass: no added latency or flutter.
            self.bypass = semitones.abs() < 0.01;
            let ratio = 2f32.powf(semitones / 12.0);
            self.phase_inc = (1.0 - ratio) / self.window;
        }
    }

    fn reset(&mut self) {
        self.delay.reset();
        self.phase = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effects::test_util::*;

    fn shifted_freq(semitones: f32, input_hz: f32) -> f32 {
        let mut p = PitchShifter::new(SR);
        p.set(&EffectConfig::PitchShift { semitones });
        let mut buf = sine(input_hz, 0.5, 96_000);
        for block in buf.chunks_mut(256) {
            p.process(block);
        }
        freq(&buf[48_000..])
    }

    #[test]
    fn octave_up_and_down() {
        let up = shifted_freq(12.0, 220.0);
        assert!((up - 440.0).abs() < 440.0 * 0.05, "up: {up}");
        let down = shifted_freq(-12.0, 440.0);
        assert!((down - 220.0).abs() < 220.0 * 0.05, "down: {down}");
    }

    #[test]
    fn zero_semitones_is_bit_exact_bypass() {
        let mut p = PitchShifter::new(SR);
        p.set(&EffectConfig::PitchShift { semitones: 0.0 });
        let input = sine(300.0, 0.5, 1024);
        let mut buf = input.clone();
        p.process(&mut buf);
        assert_eq!(buf, input);
    }
}
