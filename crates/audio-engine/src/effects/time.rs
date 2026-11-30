//! Time-based effects: chorus, echo, reverb.

use super::filters::{ANTI_DENORMAL, DelayLine, Lfo, OnePole};
use super::{Effect, EffectConfig};

const CHORUS_BASE_MS: f32 = 15.0;
const CHORUS_MAX_DEPTH_MS: f32 = 10.0;

pub struct Chorus {
    sr: f32,
    delay: DelayLine,
    lfo: Lfo,
    depth: f32,
    mix: f32,
}

impl Chorus {
    pub fn new(sr: f32) -> Self {
        let max = ((CHORUS_BASE_MS + CHORUS_MAX_DEPTH_MS) * 0.001 * sr) as usize + 2;
        Self {
            sr,
            delay: DelayLine::new(max),
            lfo: Lfo::default(),
            depth: 0.0,
            mix: 0.0,
        }
    }
}

impl Effect for Chorus {
    fn process(&mut self, buf: &mut [f32]) {
        let base = CHORUS_BASE_MS * 0.001 * self.sr;
        for s in buf.iter_mut() {
            self.delay.push(*s);
            let wet = self.delay.read(base + self.depth * self.lfo.tick());
            *s = *s * (1.0 - self.mix * 0.5) + wet * self.mix * 0.5;
        }
    }

    fn set(&mut self, config: &EffectConfig) {
        if let EffectConfig::Chorus {
            rate_hz,
            depth_ms,
            mix,
        } = *config
        {
            self.lfo.set_rate(self.sr, rate_hz.clamp(0.05, 8.0));
            self.depth = depth_ms.clamp(0.0, CHORUS_MAX_DEPTH_MS) * 0.001 * self.sr;
            self.mix = mix.clamp(0.0, 1.0);
        }
    }

    fn reset(&mut self) {
        self.delay.reset();
        self.lfo.reset();
    }
}

const ECHO_MAX_MS: f32 = 2000.0;

/// Feedback delay with a darkening filter in the loop, so repeats sound natural.
pub struct Echo {
    sr: f32,
    line: DelayLine,
    damp: OnePole,
    delay: f32,
    feedback: f32,
    mix: f32,
}

impl Echo {
    pub fn new(sr: f32) -> Self {
        let mut damp = OnePole::default();
        damp.set_cutoff(sr, 4500.0);
        Self {
            sr,
            line: DelayLine::new((ECHO_MAX_MS * 0.001 * sr) as usize + 2),
            damp,
            delay: 1.0,
            feedback: 0.0,
            mix: 0.0,
        }
    }
}

impl Effect for Echo {
    fn process(&mut self, buf: &mut [f32]) {
        for s in buf.iter_mut() {
            let wet = self.line.read(self.delay - 1.0);
            self.line.push(*s + self.damp.tick(wet) * self.feedback);
            *s += wet * self.mix;
        }
    }

    fn set(&mut self, config: &EffectConfig) {
        if let EffectConfig::Echo {
            delay_ms,
            feedback,
            mix,
        } = *config
        {
            self.delay = (delay_ms.clamp(10.0, ECHO_MAX_MS) * 0.001 * self.sr).max(1.0);
            self.feedback = feedback.clamp(0.0, 0.95);
            self.mix = mix.clamp(0.0, 1.0);
        }
    }

    fn reset(&mut self) {
        self.line.reset();
        self.damp.reset();
    }
}

/// Lowpass-feedback comb filter (Freeverb).
struct Comb {
    buf: Vec<f32>,
    pos: usize,
    store: f32,
}

impl Comb {
    fn new(len: usize) -> Self {
        Self {
            buf: vec![0.0; len.max(1)],
            pos: 0,
            store: 0.0,
        }
    }
    #[inline]
    fn tick(&mut self, x: f32, feedback: f32, damp: f32) -> f32 {
        let out = self.buf[self.pos];
        self.store = out * (1.0 - damp) + self.store * damp + ANTI_DENORMAL;
        self.buf[self.pos] = x + self.store * feedback;
        self.pos = (self.pos + 1) % self.buf.len();
        out
    }
}

struct Allpass {
    buf: Vec<f32>,
    pos: usize,
}

impl Allpass {
    fn new(len: usize) -> Self {
        Self {
            buf: vec![0.0; len.max(1)],
            pos: 0,
        }
    }
    #[inline]
    fn tick(&mut self, x: f32) -> f32 {
        let b = self.buf[self.pos];
        self.buf[self.pos] = x + b * 0.5 + ANTI_DENORMAL;
        self.pos = (self.pos + 1) % self.buf.len();
        b - x
    }
}

/// Mono Freeverb (Schroeder/Moorer): 8 parallel damped combs into 4 series allpasses.
/// Delay lengths are the original tunings at 44.1 kHz, scaled to the engine rate.
pub struct Reverb {
    combs: Vec<Comb>,
    allpasses: Vec<Allpass>,
    feedback: f32,
    damp: f32,
    mix: f32,
}

const COMB_TUNING: [usize; 8] = [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617];
const ALLPASS_TUNING: [usize; 4] = [556, 441, 341, 225];

impl Reverb {
    pub fn new(sr: f32) -> Self {
        let scale = |n: usize| (n as f32 * sr / 44_100.0) as usize;
        Self {
            combs: COMB_TUNING.iter().map(|&n| Comb::new(scale(n))).collect(),
            allpasses: ALLPASS_TUNING
                .iter()
                .map(|&n| Allpass::new(scale(n)))
                .collect(),
            feedback: 0.0,
            damp: 0.0,
            mix: 0.0,
        }
    }
}

impl Effect for Reverb {
    fn process(&mut self, buf: &mut [f32]) {
        for s in buf.iter_mut() {
            let input = *s * 0.015;
            let mut wet = 0.0;
            for c in self.combs.iter_mut() {
                wet += c.tick(input, self.feedback, self.damp);
            }
            for a in self.allpasses.iter_mut() {
                wet = a.tick(wet);
            }
            *s = *s * (1.0 - self.mix * 0.5) + wet * 3.0 * self.mix;
        }
    }

    fn set(&mut self, config: &EffectConfig) {
        if let EffectConfig::Reverb {
            room_size,
            damping,
            mix,
        } = *config
        {
            self.feedback = room_size.clamp(0.0, 1.0) * 0.28 + 0.7;
            self.damp = damping.clamp(0.0, 1.0) * 0.4;
            self.mix = mix.clamp(0.0, 1.0);
        }
    }

    fn reset(&mut self) {
        for c in self.combs.iter_mut() {
            c.buf.fill(0.0);
            c.store = 0.0;
        }
        for a in self.allpasses.iter_mut() {
            a.buf.fill(0.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effects::test_util::SR;

    #[test]
    fn echo_repeats_after_delay() {
        let mut e = Echo::new(SR);
        e.set(&EffectConfig::Echo {
            delay_ms: 100.0,
            feedback: 0.0,
            mix: 1.0,
        });
        let mut buf = vec![0.0; 9600];
        buf[0] = 1.0;
        e.process(&mut buf);
        let peak = buf[1..]
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
            .unwrap()
            .0
            + 1;
        assert_eq!(peak, 4800);
    }

    #[test]
    fn reverb_tail_decays() {
        let mut r = Reverb::new(SR);
        r.set(&EffectConfig::Reverb {
            room_size: 0.5,
            damping: 0.5,
            mix: 1.0,
        });
        let mut buf = vec![0.0; SR as usize * 4];
        buf[0] = 1.0;
        r.process(&mut buf);
        let early: f32 = buf[2000..12000].iter().map(|s| s.abs()).sum();
        let late: f32 = buf[180_000..190_000].iter().map(|s| s.abs()).sum();
        assert!(
            early > 0.0 && late < early * 0.01,
            "early {early} late {late}"
        );
    }
}
