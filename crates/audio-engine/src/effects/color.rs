//! Tone-shaping effects: equalizer, robot, distortion.

use std::f32::consts::TAU;

use super::filters::{Biquad, DelayLine, OnePole};
use super::{Effect, EffectConfig};
use crate::dsp::db_to_gain;

/// Three-band EQ: low shelf 250 Hz, mid peak 1.5 kHz, high shelf 5 kHz.
pub struct Equalizer {
    sr: f32,
    low: Biquad,
    mid: Biquad,
    high: Biquad,
}

impl Equalizer {
    pub fn new(sr: f32) -> Self {
        Self {
            sr,
            low: Biquad::default(),
            mid: Biquad::default(),
            high: Biquad::default(),
        }
    }
}

impl Effect for Equalizer {
    fn process(&mut self, buf: &mut [f32]) {
        for s in buf.iter_mut() {
            *s = self.high.tick(self.mid.tick(self.low.tick(*s)));
        }
    }

    fn set(&mut self, config: &EffectConfig) {
        if let EffectConfig::Equalizer {
            low_db,
            mid_db,
            high_db,
        } = *config
        {
            let c = |db: f32| db.clamp(-18.0, 18.0);
            self.low.low_shelf(self.sr, 250.0, c(low_db));
            self.mid.peaking(self.sr, 1500.0, 0.8, c(mid_db));
            self.high.high_shelf(self.sr, 5000.0, c(high_db));
        }
    }

    fn reset(&mut self) {
        self.low.reset();
        self.mid.reset();
        self.high.reset();
    }
}

/// Ring modulator followed by a short resonant comb: the ring mod removes the natural pitch
/// contour, the comb adds the metallic resonance people expect from a "robot".
pub struct Robot {
    sr: f32,
    phase: f32,
    inc: f32,
    mix: f32,
    comb: DelayLine,
    comb_delay: f32,
}

const COMB_FEEDBACK: f32 = 0.55;

impl Robot {
    pub fn new(sr: f32) -> Self {
        let comb_delay = (0.006 * sr).round();
        Self {
            sr,
            phase: 0.0,
            inc: 0.0,
            mix: 1.0,
            comb: DelayLine::new(comb_delay as usize + 2),
            comb_delay,
        }
    }
}

impl Effect for Robot {
    fn process(&mut self, buf: &mut [f32]) {
        for s in buf.iter_mut() {
            let ring = *s * (TAU * self.phase).sin();
            self.phase = (self.phase + self.inc).fract();
            let y = ring + COMB_FEEDBACK * self.comb.read(self.comb_delay - 1.0);
            self.comb.push(y);
            // (1 - fb) normalizes the comb's peak gain.
            *s = *s * (1.0 - self.mix) + y * (1.0 - COMB_FEEDBACK) * 1.6 * self.mix;
        }
    }

    fn set(&mut self, config: &EffectConfig) {
        if let EffectConfig::Robot { frequency_hz, mix } = *config {
            self.inc = frequency_hz.clamp(10.0, 500.0) / self.sr;
            self.mix = mix.clamp(0.0, 1.0);
        }
    }

    fn reset(&mut self) {
        self.phase = 0.0;
        self.comb.reset();
    }
}

/// tanh waveshaper with level compensation and a 7 kHz post filter to tame fizz.
pub struct Distortion {
    drive: f32,
    compensation: f32,
    mix: f32,
    tone: OnePole,
}

impl Distortion {
    pub fn new(sr: f32) -> Self {
        let mut tone = OnePole::default();
        tone.set_cutoff(sr, 7000.0);
        Self {
            drive: 1.0,
            compensation: 1.0,
            mix: 1.0,
            tone,
        }
    }
}

impl Effect for Distortion {
    fn process(&mut self, buf: &mut [f32]) {
        for s in buf.iter_mut() {
            let wet = self.tone.tick((*s * self.drive).tanh() * self.compensation);
            *s = *s * (1.0 - self.mix) + wet * self.mix;
        }
    }

    fn set(&mut self, config: &EffectConfig) {
        if let EffectConfig::Distortion { drive_db, mix } = *config {
            self.drive = db_to_gain(drive_db.clamp(0.0, 40.0));
            // Roughly constant loudness for a speech-level (~0.1) input.
            self.compensation = (0.1 / (0.1 * self.drive).tanh()).clamp(0.25, 1.0);
            self.mix = mix.clamp(0.0, 1.0);
        }
    }

    fn reset(&mut self) {
        self.tone.reset();
    }
}
