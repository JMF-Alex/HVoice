//! Building blocks: biquads, one-pole filters, interpolating delay lines.

use std::f32::consts::{PI, TAU};

/// Keeps feedback loops out of the denormal range, which is very slow on x86.
pub const ANTI_DENORMAL: f32 = 1e-20;

/// Direct-form-I biquad with RBJ cookbook designs.
#[derive(Debug, Clone, Copy, Default)]
pub struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    x1: f32,
    x2: f32,
    y1: f32,
    y2: f32,
}

impl Biquad {
    fn set_normalized(&mut self, b: [f32; 3], a: [f32; 3]) {
        self.b0 = b[0] / a[0];
        self.b1 = b[1] / a[0];
        self.b2 = b[2] / a[0];
        self.a1 = a[1] / a[0];
        self.a2 = a[2] / a[0];
    }

    pub fn low_shelf(&mut self, sr: f32, freq: f32, gain_db: f32) {
        let a = 10f32.powf(gain_db / 40.0);
        let w = TAU * freq / sr;
        let (s, c) = w.sin_cos();
        // Shelf slope S = 1.
        let alpha = s / 2.0 * 2f32.sqrt();
        let sa = 2.0 * a.sqrt() * alpha;
        self.set_normalized(
            [
                a * ((a + 1.0) - (a - 1.0) * c + sa),
                2.0 * a * ((a - 1.0) - (a + 1.0) * c),
                a * ((a + 1.0) - (a - 1.0) * c - sa),
            ],
            [
                (a + 1.0) + (a - 1.0) * c + sa,
                -2.0 * ((a - 1.0) + (a + 1.0) * c),
                (a + 1.0) + (a - 1.0) * c - sa,
            ],
        );
    }

    pub fn high_shelf(&mut self, sr: f32, freq: f32, gain_db: f32) {
        let a = 10f32.powf(gain_db / 40.0);
        let w = TAU * freq / sr;
        let (s, c) = w.sin_cos();
        let alpha = s / 2.0 * 2f32.sqrt();
        let sa = 2.0 * a.sqrt() * alpha;
        self.set_normalized(
            [
                a * ((a + 1.0) + (a - 1.0) * c + sa),
                -2.0 * a * ((a - 1.0) + (a + 1.0) * c),
                a * ((a + 1.0) + (a - 1.0) * c - sa),
            ],
            [
                (a + 1.0) - (a - 1.0) * c + sa,
                2.0 * ((a - 1.0) - (a + 1.0) * c),
                (a + 1.0) - (a - 1.0) * c - sa,
            ],
        );
    }

    pub fn peaking(&mut self, sr: f32, freq: f32, q: f32, gain_db: f32) {
        let a = 10f32.powf(gain_db / 40.0);
        let w = TAU * freq / sr;
        let (s, c) = w.sin_cos();
        let alpha = s / (2.0 * q);
        self.set_normalized(
            [1.0 + alpha * a, -2.0 * c, 1.0 - alpha * a],
            [1.0 + alpha / a, -2.0 * c, 1.0 - alpha / a],
        );
    }

    #[inline]
    pub fn tick(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.b1 * self.x1 + self.b2 * self.x2
            - self.a1 * self.y1
            - self.a2 * self.y2
            + ANTI_DENORMAL;
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }

    pub fn reset(&mut self) {
        self.x1 = 0.0;
        self.x2 = 0.0;
        self.y1 = 0.0;
        self.y2 = 0.0;
    }
}

/// One-pole low-pass.
#[derive(Debug, Clone, Copy, Default)]
pub struct OnePole {
    coeff: f32,
    z: f32,
}

impl OnePole {
    pub fn set_cutoff(&mut self, sr: f32, freq: f32) {
        self.coeff = 1.0 - (-TAU * freq / sr).exp();
    }
    #[inline]
    pub fn tick(&mut self, x: f32) -> f32 {
        self.z += (x - self.z) * self.coeff + ANTI_DENORMAL;
        self.z
    }
    pub fn reset(&mut self) {
        self.z = 0.0;
    }
}

/// Circular buffer readable at fractional delays.
#[derive(Debug, Clone)]
pub struct DelayLine {
    buf: Vec<f32>,
    write: usize,
}

impl DelayLine {
    /// Allocates; call only off the audio thread.
    pub fn new(max_delay_samples: usize) -> Self {
        Self {
            buf: vec![0.0; max_delay_samples + 2],
            write: 0,
        }
    }

    pub fn max_delay(&self) -> f32 {
        (self.buf.len() - 2) as f32
    }

    #[inline]
    pub fn push(&mut self, x: f32) {
        self.buf[self.write] = x;
        self.write = (self.write + 1) % self.buf.len();
    }

    /// Sample written `delay` samples before the most recent push (0 = most recent).
    #[inline]
    pub fn read(&self, delay: f32) -> f32 {
        let delay = delay.clamp(0.0, self.max_delay());
        let len = self.buf.len();
        let pos = (self.write + len) as f32 - 1.0 - delay;
        let i = pos.floor();
        let frac = pos - i;
        let i = i as usize % len;
        let a = self.buf[i];
        let b = self.buf[(i + 1) % len];
        a + (b - a) * frac
    }

    pub fn reset(&mut self) {
        self.buf.fill(0.0);
    }
}

/// Sine LFO.
#[derive(Debug, Clone, Copy, Default)]
pub struct Lfo {
    phase: f32,
    inc: f32,
}

impl Lfo {
    pub fn set_rate(&mut self, sr: f32, hz: f32) {
        self.inc = hz / sr;
    }
    #[inline]
    pub fn tick(&mut self) -> f32 {
        let v = (TAU * self.phase).sin();
        self.phase = (self.phase + self.inc).fract();
        v
    }
    pub fn reset(&mut self) {
        self.phase = 0.0;
    }
}

/// sin^2(pi x): 0 at x = 0 and 1, and hann(x) + hann(x + 0.5) == 1.
pub fn hann(x: f32) -> f32 {
    let s = (PI * x).sin();
    s * s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effects::test_util::*;

    fn gain_at(f: &mut Biquad, freq: f32) -> f32 {
        let mut input = sine(freq, 0.5, 48_000);
        for s in input.iter_mut() {
            *s = f.tick(*s);
        }
        rms(&input[24_000..]) / rms(&sine(freq, 0.5, 48_000)[24_000..])
    }

    #[test]
    fn shelves_boost_their_band_only() {
        let mut low = Biquad::default();
        low.low_shelf(SR, 250.0, 6.0);
        assert!((gain_at(&mut low, 50.0) - 2.0).abs() < 0.1);
        low.reset();
        assert!((gain_at(&mut low, 8000.0) - 1.0).abs() < 0.05);

        let mut high = Biquad::default();
        high.high_shelf(SR, 5000.0, -6.0);
        assert!((gain_at(&mut high, 15000.0) - 0.5).abs() < 0.05);
        high.reset();
        assert!((gain_at(&mut high, 100.0) - 1.0).abs() < 0.05);
    }

    #[test]
    fn delay_line_reads_exact_and_fractional() {
        let mut d = DelayLine::new(8);
        for i in 0..5 {
            d.push(i as f32);
        }
        assert_eq!(d.read(0.0), 4.0);
        assert_eq!(d.read(3.0), 1.0);
        assert_eq!(d.read(1.5), 2.5);
    }
}
