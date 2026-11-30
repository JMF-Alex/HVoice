//! The real-time mix graph. Pure processing, no I/O: a cpal output callback drives it today,
//! a native virtual-mic driver sink could drive it tomorrow.
//!
//! Signal flow (mono, engine rate):
//!   mic -> mic gain -> effect chain -+
//!                                    +-> master gain -> soft clip -> out
//!   voices -> per-voice gain -> sounds gain -+

use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;

use crate::dsp::{Smoothed, soft_clip};
use crate::effects::{EffectChain, EffectSlot};
use crate::shared::Shared;

/// Max simultaneous sound voices. Fixed so the callback never grows a Vec.
pub const MAX_VOICES: usize = 32;

/// Decoded mono audio at the engine sample rate.
pub type SoundBuffer = Arc<[f32]>;

/// What happens when a sound is triggered while it is already playing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PlayMode {
    /// Start another instance on top.
    Overlap,
    /// Stop running instances and start from the beginning.
    #[default]
    Restart,
    /// Stop if playing, otherwise start.
    Toggle,
}

pub(crate) enum Command {
    Play {
        id: u32,
        buffer: SoundBuffer,
        gain: f32,
        looped: bool,
        mode: PlayMode,
    },
    Stop(u32),
    StopAll,
    SetSoundGain {
        id: u32,
        gain: f32,
    },
    SetChain(Box<EffectChain>),
    UpdateEffect {
        index: usize,
        slot: EffectSlot,
    },
}

/// Heap objects leaving the audio thread. Freed on the control thread, never in the callback.
pub(crate) enum Garbage {
    // Fields are held only to defer their Drop to the control thread.
    #[allow(dead_code)]
    Sound(SoundBuffer),
    #[allow(dead_code)]
    Chain(Box<EffectChain>),
}

struct Voice {
    id: u32,
    buffer: SoundBuffer,
    pos: usize,
    gain: f32,
    looped: bool,
}

pub struct Mixer {
    voices: Vec<Voice>,
    chain: Box<EffectChain>,
    mic_gain: Smoothed,
    sounds_gain: Smoothed,
    master_gain: Smoothed,
    sounds_buf: Vec<f32>,
}

/// Largest block `render` accepts; callers split bigger device buffers.
pub const MAX_BLOCK: usize = 4096;

impl Mixer {
    pub(crate) fn new(sample_rate: f32, chain: Box<EffectChain>) -> Self {
        let smooth = |v| Smoothed::new(v, 10.0, sample_rate);
        Self {
            voices: Vec::with_capacity(MAX_VOICES),
            chain,
            mic_gain: smooth(1.0),
            sounds_gain: smooth(1.0),
            master_gain: smooth(1.0),
            sounds_buf: vec![0.0; MAX_BLOCK],
        }
    }

    /// Applies a control command. Anything that must be freed goes to `dispose`.
    pub(crate) fn handle(&mut self, cmd: Command, dispose: &mut impl FnMut(Garbage)) {
        match cmd {
            Command::Play {
                id,
                buffer,
                gain,
                looped,
                mode,
            } => {
                let was_playing = self.voices.iter().any(|v| v.id == id);
                if mode != PlayMode::Overlap {
                    self.remove_where(|v| v.id == id, dispose);
                }
                let start = !(mode == PlayMode::Toggle && was_playing);
                if start && self.voices.len() < MAX_VOICES && !buffer.is_empty() {
                    self.voices.push(Voice {
                        id,
                        buffer,
                        pos: 0,
                        gain,
                        looped,
                    });
                } else {
                    // Voice limit reached (or toggled off): the request is dropped.
                    dispose(Garbage::Sound(buffer));
                }
            }
            Command::Stop(id) => self.remove_where(|v| v.id == id, dispose),
            Command::StopAll => self.remove_where(|_| true, dispose),
            Command::SetSoundGain { id, gain } => {
                for v in self.voices.iter_mut().filter(|v| v.id == id) {
                    v.gain = gain;
                }
            }
            Command::SetChain(chain) => {
                let old = std::mem::replace(&mut self.chain, chain);
                dispose(Garbage::Chain(old));
            }
            Command::UpdateEffect { index, slot } => self.chain.update(index, &slot),
        }
    }

    fn remove_where(&mut self, pred: impl Fn(&Voice) -> bool, dispose: &mut impl FnMut(Garbage)) {
        let mut i = 0;
        while i < self.voices.len() {
            if pred(&self.voices[i]) {
                dispose(Garbage::Sound(self.voices.swap_remove(i).buffer));
            } else {
                i += 1;
            }
        }
    }

    /// Renders one block. `mic` holds the captured mono input and is processed in place;
    /// `out` receives the final mono mix. Both must be the same length, at most `MAX_BLOCK`.
    pub(crate) fn render(
        &mut self,
        mic: &mut [f32],
        out: &mut [f32],
        shared: &Shared,
        dispose: &mut impl FnMut(Garbage),
    ) {
        debug_assert_eq!(mic.len(), out.len());
        debug_assert!(mic.len() <= MAX_BLOCK);
        let n = mic.len();
        let target = |gain: &crate::shared::AtomicF32, muted: bool| {
            if muted { 0.0 } else { gain.get() }
        };
        let mic_t = target(&shared.mic_gain, shared.mic_muted.load(Relaxed));
        let sounds_t = target(&shared.sounds_gain, shared.sounds_muted.load(Relaxed));
        let master_t = shared.master_gain.get();

        for s in mic.iter_mut() {
            *s *= self.mic_gain.next(mic_t);
        }
        self.chain.process(mic);

        let sounds = &mut self.sounds_buf[..n];
        sounds.fill(0.0);
        let mut i = 0;
        while i < self.voices.len() {
            if mix_voice(&mut self.voices[i], sounds) {
                i += 1;
            } else {
                dispose(Garbage::Sound(self.voices.swap_remove(i).buffer));
            }
        }

        let mut peak = 0f32;
        for ((o, m), s) in out.iter_mut().zip(mic.iter()).zip(sounds.iter()) {
            let mixed = (m + s * self.sounds_gain.next(sounds_t)) * self.master_gain.next(master_t);
            *o = soft_clip(mixed);
            peak = peak.max(o.abs());
        }
        shared.output_peak.max(peak);

        for (slot, id) in shared
            .playing
            .iter()
            .zip(self.voices.iter().map(|v| v.id).chain(std::iter::repeat(0)))
        {
            slot.store(id, Relaxed);
        }
    }
}

/// Adds the voice into `dst`. Returns false when a one-shot voice has finished.
fn mix_voice(v: &mut Voice, dst: &mut [f32]) -> bool {
    let len = v.buffer.len();
    let mut written = 0;
    while written < dst.len() {
        if v.pos >= len {
            if !v.looped {
                return false;
            }
            v.pos = 0;
        }
        let take = (len - v.pos).min(dst.len() - written);
        for (d, s) in dst[written..written + take]
            .iter_mut()
            .zip(&v.buffer[v.pos..v.pos + take])
        {
            *d += s * v.gain;
        }
        v.pos += take;
        written += take;
    }
    v.looped || v.pos < len
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mixer() -> Mixer {
        Mixer::new(48_000.0, Box::new(EffectChain::new(Vec::new(), 48_000.0)))
    }

    fn sound(len: usize, v: f32) -> SoundBuffer {
        vec![v; len].into()
    }

    fn play(m: &mut Mixer, id: u32, buf: SoundBuffer, looped: bool, mode: PlayMode) -> usize {
        let mut freed = 0;
        m.handle(
            Command::Play {
                id,
                buffer: buf,
                gain: 1.0,
                looped,
                mode,
            },
            &mut |_| freed += 1,
        );
        freed
    }

    /// Renders enough blocks for gain smoothers to settle, returns the last block.
    fn settle(m: &mut Mixer, shared: &Shared, mic_level: f32) -> Vec<f32> {
        let mut out = vec![0.0; 256];
        for _ in 0..40 {
            let mut mic = vec![mic_level; 256];
            m.render(&mut mic, &mut out, shared, &mut |_| {});
        }
        out
    }

    #[test]
    fn mic_passes_through_and_mute_silences() {
        let shared = Shared::default();
        let mut m = mixer();
        let out = settle(&mut m, &shared, 0.5);
        assert!((out[255] - 0.5).abs() < 1e-3);

        shared.mic_muted.store(true, Relaxed);
        let out = settle(&mut m, &shared, 0.5);
        assert!(out[255].abs() < 1e-3);
    }

    #[test]
    fn output_never_exceeds_full_scale() {
        let shared = Shared::default();
        shared.master_gain.set(4.0);
        let mut m = mixer();
        play(&mut m, 1, sound(48_000, 0.9), true, PlayMode::Overlap);
        play(&mut m, 2, sound(48_000, 0.9), true, PlayMode::Overlap);
        let out = settle(&mut m, &shared, 0.9);
        assert!(out.iter().all(|s| s.abs() <= 1.0));
        assert!(shared.output_peak.take() <= 1.0);
    }

    #[test]
    fn one_shot_finishes_and_is_disposed() {
        let shared = Shared::default();
        let mut m = mixer();
        play(&mut m, 7, sound(300, 0.25), false, PlayMode::Restart);
        let mut freed = 0;
        let mut out = vec![0.0; 256];
        let mut mic = vec![0.0; 256];
        m.render(&mut mic, &mut out, &shared, &mut |_| freed += 1);
        assert_eq!(shared.playing[0].load(Relaxed), 7);
        m.render(&mut mic, &mut out, &shared, &mut |_| freed += 1);
        // 300 samples: 256 in block one, 44 in block two, then silence.
        assert!(out[43] != 0.0 && out[44] == 0.0);
        assert_eq!(freed, 1);
        assert_eq!(shared.playing[0].load(Relaxed), 0);
    }

    #[test]
    fn looping_wraps_without_gap() {
        let shared = Shared::default();
        let mut m = mixer();
        play(&mut m, 1, sound(100, 0.5), true, PlayMode::Restart);
        let out = settle(&mut m, &shared, 0.0);
        assert!(out.iter().all(|s| (s - 0.5).abs() < 1e-3));
    }

    #[test]
    fn play_modes() {
        let mut m = mixer();
        play(&mut m, 1, sound(1000, 0.1), false, PlayMode::Overlap);
        play(&mut m, 1, sound(1000, 0.1), false, PlayMode::Overlap);
        assert_eq!(m.voices.len(), 2);
        // Restart replaces both running instances with one.
        assert_eq!(
            play(&mut m, 1, sound(1000, 0.1), false, PlayMode::Restart),
            2
        );
        assert_eq!(m.voices.len(), 1);
        // Toggle stops it; the new buffer and the old voice are both disposed.
        assert_eq!(
            play(&mut m, 1, sound(1000, 0.1), false, PlayMode::Toggle),
            2
        );
        assert!(m.voices.is_empty());
        play(&mut m, 1, sound(1000, 0.1), false, PlayMode::Toggle);
        assert_eq!(m.voices.len(), 1);
    }

    #[test]
    fn voice_limit_is_enforced() {
        let mut m = mixer();
        for _ in 0..MAX_VOICES {
            play(&mut m, 1, sound(10, 0.1), false, PlayMode::Overlap);
        }
        assert_eq!(play(&mut m, 2, sound(10, 0.1), false, PlayMode::Overlap), 1);
        assert_eq!(m.voices.len(), MAX_VOICES);
    }
}
