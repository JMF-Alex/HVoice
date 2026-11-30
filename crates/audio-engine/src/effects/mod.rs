//! Chainable voice effects.
//!
//! Effects are built (and their buffers allocated) on the control thread, then sent to the
//! audio thread inside an [`EffectChain`]. Parameter changes go through `Effect::set`, which
//! must never allocate: every delay line is sized for its parameter's maximum up front.

mod color;
mod dynamics;
mod filters;
mod pitch;
mod time;

use serde::{Deserialize, Serialize};

/// Parameters for one effect. Values are clamped to safe ranges by each effect.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum EffectConfig {
    NoiseGate {
        threshold_db: f32,
        attack_ms: f32,
        release_ms: f32,
    },
    Compressor {
        threshold_db: f32,
        ratio: f32,
        attack_ms: f32,
        release_ms: f32,
        makeup_db: f32,
    },
    Equalizer {
        low_db: f32,
        mid_db: f32,
        high_db: f32,
    },
    PitchShift {
        semitones: f32,
    },
    Robot {
        frequency_hz: f32,
        mix: f32,
    },
    Distortion {
        drive_db: f32,
        mix: f32,
    },
    Chorus {
        rate_hz: f32,
        depth_ms: f32,
        mix: f32,
    },
    Echo {
        delay_ms: f32,
        feedback: f32,
        mix: f32,
    },
    Reverb {
        room_size: f32,
        damping: f32,
        mix: f32,
    },
}

impl EffectConfig {
    pub fn same_kind(&self, other: &Self) -> bool {
        std::mem::discriminant(self) == std::mem::discriminant(other)
    }
}

/// One position in the chain. Disabled slots are bypassed but keep their place, so toggling
/// never rebuilds the chain.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct EffectSlot {
    pub enabled: bool,
    pub config: EffectConfig,
}

pub(crate) trait Effect: Send {
    /// Process mono samples in place. Must not allocate, lock or block.
    fn process(&mut self, buf: &mut [f32]);
    /// Apply new parameters. Called with a config of the same kind the effect was built from.
    fn set(&mut self, config: &EffectConfig);
    /// Clear internal state (delay lines, envelopes).
    fn reset(&mut self);
}

fn build(config: &EffectConfig, sr: f32) -> Box<dyn Effect> {
    let mut fx: Box<dyn Effect> = match config {
        EffectConfig::NoiseGate { .. } => Box::new(dynamics::NoiseGate::new(sr)),
        EffectConfig::Compressor { .. } => Box::new(dynamics::Compressor::new(sr)),
        EffectConfig::Equalizer { .. } => Box::new(color::Equalizer::new(sr)),
        EffectConfig::PitchShift { .. } => Box::new(pitch::PitchShifter::new(sr)),
        EffectConfig::Robot { .. } => Box::new(color::Robot::new(sr)),
        EffectConfig::Distortion { .. } => Box::new(color::Distortion::new(sr)),
        EffectConfig::Chorus { .. } => Box::new(time::Chorus::new(sr)),
        EffectConfig::Echo { .. } => Box::new(time::Echo::new(sr)),
        EffectConfig::Reverb { .. } => Box::new(time::Reverb::new(sr)),
    };
    fx.set(config);
    fx
}

struct Slot {
    fx: Box<dyn Effect>,
    state: EffectSlot,
}

pub(crate) struct EffectChain {
    slots: Vec<Slot>,
}

impl EffectChain {
    pub fn new(slots: Vec<EffectSlot>, sample_rate: f32) -> Self {
        Self {
            slots: slots
                .into_iter()
                .map(|state| Slot {
                    fx: build(&state.config, sample_rate),
                    state,
                })
                .collect(),
        }
    }

    pub fn process(&mut self, buf: &mut [f32]) {
        for slot in self.slots.iter_mut().filter(|s| s.state.enabled) {
            slot.fx.process(buf);
        }
    }

    /// In-place parameter update. Ignored when the index or kind does not match; the engine
    /// rebuilds the chain in that case instead of sending an update.
    pub fn update(&mut self, index: usize, new: &EffectSlot) {
        let Some(slot) = self.slots.get_mut(index) else {
            return;
        };
        if !slot.state.config.same_kind(&new.config) {
            return;
        }
        if new.enabled && !slot.state.enabled {
            // Don't replay a stale tail from when the effect was last on.
            slot.fx.reset();
        }
        slot.fx.set(&new.config);
        slot.state = *new;
    }
}

#[cfg(test)]
pub(crate) mod test_util {
    pub const SR: f32 = 48_000.0;

    pub fn sine(freq: f32, amp: f32, len: usize) -> Vec<f32> {
        (0..len)
            .map(|i| amp * (std::f32::consts::TAU * freq * i as f32 / SR).sin())
            .collect()
    }

    pub fn rms(x: &[f32]) -> f32 {
        (x.iter().map(|s| s * s).sum::<f32>() / x.len() as f32).sqrt()
    }

    /// Estimated fundamental (50..1000 Hz) by autocorrelation: robust to the amplitude dips
    /// a crossfading pitch shifter produces, unlike zero-crossing counting.
    pub fn freq(x: &[f32]) -> f32 {
        let x = &x[..x.len().min(8192)];
        let corr = |lag: usize| -> f32 { x.iter().zip(&x[lag..]).map(|(a, b)| a * b).sum() };
        let lags = (SR / 1000.0) as usize..(SR / 50.0) as usize;
        let best = lags.clone().map(corr).fold(f32::MIN, f32::max);
        // First lag near the maximum, so we don't lock onto a multiple of the period.
        let lag = lags.into_iter().find(|&l| corr(l) >= best * 0.9).unwrap();
        SR / lag as f32
    }
}

#[cfg(test)]
mod tests {
    use super::test_util::*;
    use super::*;

    fn all_configs() -> Vec<EffectConfig> {
        vec![
            EffectConfig::NoiseGate {
                threshold_db: -50.0,
                attack_ms: 1.0,
                release_ms: 100.0,
            },
            EffectConfig::Compressor {
                threshold_db: -20.0,
                ratio: 4.0,
                attack_ms: 5.0,
                release_ms: 100.0,
                makeup_db: 6.0,
            },
            EffectConfig::Equalizer {
                low_db: 6.0,
                mid_db: -3.0,
                high_db: 3.0,
            },
            EffectConfig::PitchShift { semitones: -5.0 },
            EffectConfig::Robot {
                frequency_hz: 50.0,
                mix: 1.0,
            },
            EffectConfig::Distortion {
                drive_db: 20.0,
                mix: 1.0,
            },
            EffectConfig::Chorus {
                rate_hz: 1.5,
                depth_ms: 3.0,
                mix: 0.5,
            },
            EffectConfig::Echo {
                delay_ms: 300.0,
                feedback: 0.5,
                mix: 0.5,
            },
            EffectConfig::Reverb {
                room_size: 0.8,
                damping: 0.5,
                mix: 0.4,
            },
        ]
    }

    #[test]
    fn every_effect_stays_finite_and_bounded() {
        for config in all_configs() {
            let mut fx = build(&config, SR);
            let mut buf = sine(220.0, 0.8, 48_000);
            for block in buf.chunks_mut(480) {
                fx.process(block);
            }
            assert!(
                buf.iter().all(|s| s.is_finite() && s.abs() < 8.0),
                "{config:?} blew up"
            );
            fx.reset();
            let mut silence = vec![0.0; 4800];
            fx.process(&mut silence);
            assert!(
                silence.iter().all(|s| s.abs() < 1e-3),
                "{config:?} not silent after reset"
            );
        }
    }

    #[test]
    fn serde_round_trip_uses_camel_case_tag() {
        let slot = EffectSlot {
            enabled: true,
            config: EffectConfig::PitchShift { semitones: 3.0 },
        };
        let json = serde_json::to_string(&slot).unwrap();
        assert_eq!(
            json,
            r#"{"enabled":true,"config":{"type":"pitchShift","semitones":3.0}}"#
        );
        assert_eq!(serde_json::from_str::<EffectSlot>(&json).unwrap(), slot);
    }

    #[test]
    fn disabled_slot_is_bypassed_and_kind_mismatch_ignored() {
        let gate = EffectConfig::Distortion {
            drive_db: 30.0,
            mix: 1.0,
        };
        let mut chain = EffectChain::new(
            vec![EffectSlot {
                enabled: false,
                config: gate,
            }],
            SR,
        );
        let input = sine(440.0, 0.1, 480);
        let mut buf = input.clone();
        chain.process(&mut buf);
        assert_eq!(buf, input);

        chain.update(
            0,
            &EffectSlot {
                enabled: true,
                config: EffectConfig::PitchShift { semitones: 1.0 },
            },
        );
        assert!(
            !chain.slots[0].state.enabled,
            "mismatched kind must be ignored"
        );
    }
}
