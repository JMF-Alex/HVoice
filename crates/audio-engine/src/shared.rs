//! State shared between the control thread and audio callbacks. Everything here is atomic:
//! the audio threads never take a lock.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};

use crate::mixer::MAX_VOICES;

#[derive(Debug, Default)]
pub struct AtomicF32(AtomicU32);

impl AtomicF32 {
    pub fn new(v: f32) -> Self {
        Self(AtomicU32::new(v.to_bits()))
    }
    pub fn get(&self) -> f32 {
        f32::from_bits(self.0.load(Relaxed))
    }
    pub fn set(&self, v: f32) {
        self.0.store(v.to_bits(), Relaxed)
    }
    /// Peak-hold for non-negative values: their IEEE bit patterns sort like the values.
    pub fn max(&self, v: f32) {
        self.0.fetch_max(v.max(0.0).to_bits(), Relaxed);
    }
    pub fn take(&self) -> f32 {
        f32::from_bits(self.0.swap(0, Relaxed))
    }
}

#[derive(Debug)]
pub(crate) struct Shared {
    pub mic_gain: AtomicF32,
    pub mic_muted: AtomicBool,
    pub sounds_gain: AtomicF32,
    pub sounds_muted: AtomicBool,
    pub master_gain: AtomicF32,

    pub input_peak: AtomicF32,
    pub output_peak: AtomicF32,
    pub underruns: AtomicU64,
    pub overruns: AtomicU64,

    /// Sound ids currently playing, 0 = empty slot. Written by the output callback.
    pub playing: [AtomicU32; MAX_VOICES],

    /// Set by stream error callbacks; the control thread rebuilds the streams.
    pub input_fault: AtomicBool,
    pub output_fault: AtomicBool,
}

impl Default for Shared {
    fn default() -> Self {
        Self {
            mic_gain: AtomicF32::new(1.0),
            mic_muted: AtomicBool::new(false),
            sounds_gain: AtomicF32::new(1.0),
            sounds_muted: AtomicBool::new(false),
            master_gain: AtomicF32::new(1.0),
            input_peak: AtomicF32::new(0.0),
            output_peak: AtomicF32::new(0.0),
            underruns: AtomicU64::new(0),
            overruns: AtomicU64::new(0),
            playing: std::array::from_fn(|_| AtomicU32::new(0)),
            input_fault: AtomicBool::new(false),
            output_fault: AtomicBool::new(false),
        }
    }
}

/// Peak levels (linear, 0..~1) since the previous read.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Meters {
    pub input_peak: f32,
    pub output_peak: f32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peak_hold_keeps_max_and_take_resets() {
        let a = AtomicF32::new(0.0);
        a.max(0.3);
        a.max(0.7);
        a.max(0.5);
        assert_eq!(a.take(), 0.7);
        assert_eq!(a.get(), 0.0);
    }
}
