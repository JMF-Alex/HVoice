//! Noise gate and compressor.

use super::{Effect, EffectConfig};
use crate::dsp::db_to_gain;

fn coeff(sr: f32, ms: f32) -> f32 {
    (-1.0 / (ms.max(0.05) * 0.001 * sr)).exp()
}

/// Peak-envelope gate with hysteresis and hold, so it does not chatter on decaying words.
pub struct NoiseGate {
    sr: f32,
    open_threshold: f32,
    close_threshold: f32,
    attack: f32,
    release: f32,
    env_release: f32,
    hold_samples: u32,
    env: f32,
    gain: f32,
    open: bool,
    hold: u32,
}

/// Fully closed gate attenuation (-80 dB). Not zero, so the transition stays smooth.
const FLOOR: f32 = 1e-4;

impl NoiseGate {
    pub fn new(sr: f32) -> Self {
        Self {
            sr,
            open_threshold: 0.0,
            close_threshold: 0.0,
            attack: 0.0,
            release: 0.0,
            env_release: coeff(sr, 20.0),
            hold_samples: (0.05 * sr) as u32,
            env: 0.0,
            gain: FLOOR,
            open: false,
            hold: 0,
        }
    }
}

impl Effect for NoiseGate {
    fn process(&mut self, buf: &mut [f32]) {
        for s in buf.iter_mut() {
            let level = s.abs();
            self.env = if level > self.env {
                level
            } else {
                level + (self.env - level) * self.env_release
            };
            if self.env >= self.open_threshold {
                self.open = true;
                self.hold = self.hold_samples;
            } else if self.env < self.close_threshold {
                if self.hold > 0 {
                    self.hold -= 1;
                } else {
                    self.open = false;
                }
            }
            let (target, c) = if self.open {
                (1.0, self.attack)
            } else {
                (FLOOR, self.release)
            };
            self.gain = target + (self.gain - target) * c;
            *s *= self.gain;
        }
    }

    fn set(&mut self, config: &EffectConfig) {
        if let EffectConfig::NoiseGate {
            threshold_db,
            attack_ms,
            release_ms,
        } = *config
        {
            let t = threshold_db.clamp(-90.0, 0.0);
            self.open_threshold = db_to_gain(t);
            // 4 dB hysteresis.
            self.close_threshold = db_to_gain(t - 4.0);
            self.attack = coeff(self.sr, attack_ms.clamp(0.1, 50.0));
            self.release = coeff(self.sr, release_ms.clamp(5.0, 2000.0));
        }
    }

    fn reset(&mut self) {
        self.env = 0.0;
        self.gain = FLOOR;
        self.open = false;
        self.hold = 0;
    }
}

/// Feed-forward compressor, log-domain gain computer with a 6 dB soft knee.
pub struct Compressor {
    sr: f32,
    threshold: f32,
    ratio: f32,
    attack: f32,
    release: f32,
    makeup: f32,
    /// Smoothed gain reduction in dB (>= 0).
    reduction: f32,
}

const KNEE_DB: f32 = 6.0;

impl Compressor {
    pub fn new(sr: f32) -> Self {
        Self {
            sr,
            threshold: 0.0,
            ratio: 1.0,
            attack: 0.0,
            release: 0.0,
            makeup: 1.0,
            reduction: 0.0,
        }
    }

    /// Static curve: desired gain reduction in dB for an input level in dB.
    fn computer(&self, level_db: f32) -> f32 {
        let over = level_db - self.threshold;
        let slope = 1.0 - 1.0 / self.ratio;
        if over <= -KNEE_DB / 2.0 {
            0.0
        } else if over >= KNEE_DB / 2.0 {
            over * slope
        } else {
            let x = over + KNEE_DB / 2.0;
            slope * x * x / (2.0 * KNEE_DB)
        }
    }
}

impl Effect for Compressor {
    fn process(&mut self, buf: &mut [f32]) {
        for s in buf.iter_mut() {
            let level_db = 20.0 * (s.abs() + 1e-9).log10();
            let target = self.computer(level_db);
            let c = if target > self.reduction {
                self.attack
            } else {
                self.release
            };
            self.reduction = target + (self.reduction - target) * c;
            *s *= db_to_gain(-self.reduction) * self.makeup;
        }
    }

    fn set(&mut self, config: &EffectConfig) {
        if let EffectConfig::Compressor {
            threshold_db,
            ratio,
            attack_ms,
            release_ms,
            makeup_db,
        } = *config
        {
            self.threshold = threshold_db.clamp(-60.0, 0.0);
            self.ratio = ratio.clamp(1.0, 20.0);
            self.attack = coeff(self.sr, attack_ms.clamp(0.1, 200.0));
            self.release = coeff(self.sr, release_ms.clamp(5.0, 2000.0));
            self.makeup = db_to_gain(makeup_db.clamp(0.0, 24.0));
        }
    }

    fn reset(&mut self) {
        self.reduction = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effects::test_util::*;

    #[test]
    fn gate_mutes_quiet_and_passes_loud() {
        let mut g = NoiseGate::new(SR);
        g.set(&EffectConfig::NoiseGate {
            threshold_db: -40.0,
            attack_ms: 1.0,
            release_ms: 50.0,
        });
        let mut quiet = sine(200.0, 0.001, 24_000); // -60 dB
        g.process(&mut quiet);
        assert!(rms(&quiet[12_000..]) < 1e-5);

        let mut loud = sine(200.0, 0.3, 24_000);
        g.process(&mut loud);
        let expected = rms(&sine(200.0, 0.3, 24_000)[12_000..]);
        assert!((rms(&loud[12_000..]) - expected).abs() < expected * 0.01);
    }

    #[test]
    fn compressor_reduces_loud_signal_by_ratio() {
        let mut c = Compressor::new(SR);
        c.set(&EffectConfig::Compressor {
            threshold_db: -20.0,
            ratio: 4.0,
            attack_ms: 1.0,
            release_ms: 1000.0,
            makeup_db: 0.0,
        });
        // Square-ish constant level at -4 dB: 16 dB over -> 12 dB reduction.
        let mut buf = vec![db_to_gain(-4.0); 48_000];
        c.process(&mut buf);
        let out_db = 20.0 * buf[47_999].log10();
        assert!((out_db - -16.0).abs() < 0.3, "got {out_db}");

        // Below threshold (and knee) is untouched.
        c.reset();
        let mut quiet = vec![db_to_gain(-40.0); 4800];
        c.process(&mut quiet);
        assert!((quiet[4799] - db_to_gain(-40.0)).abs() < 1e-6);
    }
}
