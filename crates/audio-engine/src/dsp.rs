//! Small DSP primitives shared by the mixer and effects.

/// One-pole smoother to remove zipper noise when a parameter jumps.
#[derive(Debug, Clone, Copy)]
pub struct Smoothed {
    current: f32,
    coeff: f32,
}

impl Smoothed {
    /// `time_ms` is the time constant (~63% of a step).
    pub fn new(value: f32, time_ms: f32, sample_rate: f32) -> Self {
        Self {
            current: value,
            coeff: 1.0 - (-1.0 / (time_ms * 0.001 * sample_rate)).exp(),
        }
    }
    #[inline]
    pub fn next(&mut self, target: f32) -> f32 {
        self.current += (target - self.current) * self.coeff;
        self.current
    }
}

const KNEE: f32 = 0.9;

/// Transparent below `KNEE`, then a tanh knee that never reaches 1.0.
/// Far less audible than hard clipping for occasional overs.
#[inline]
pub fn soft_clip(x: f32) -> f32 {
    let a = x.abs();
    if a <= KNEE {
        x
    } else {
        let range = 1.0 - KNEE;
        (KNEE + range * ((a - KNEE) / range).tanh()).copysign(x)
    }
}

#[inline]
pub fn db_to_gain(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn soft_clip_is_transparent_below_knee_and_bounded() {
        assert_eq!(soft_clip(0.5), 0.5);
        assert_eq!(soft_clip(-0.9), -0.9);
        for x in [1.0, 2.0, 10.0, 1e6] {
            assert!(soft_clip(x) <= 1.0 && soft_clip(x) > KNEE);
            assert_eq!(soft_clip(-x), -soft_clip(x));
        }
        let mut prev = 0.0;
        for i in 0..2000 {
            let y = soft_clip(i as f32 * 0.001);
            assert!(y >= prev, "not monotonic at {i}");
            prev = y;
        }
    }

    #[test]
    fn smoother_converges() {
        let mut s = Smoothed::new(0.0, 5.0, 48_000.0);
        let mut v = 0.0;
        for _ in 0..4800 {
            v = s.next(1.0);
        }
        assert!((v - 1.0).abs() < 1e-4);
    }
}
