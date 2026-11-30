//! Stream lifecycle: opens cpal streams, wires them to the mixer, recovers from failures.
//! Everything here runs on the control thread except the two stream callbacks.

use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, StreamTrait};
use cpal::{FromSample, Sample, SizedSample};

use crate::devices::find_device;
use crate::effects::{EffectChain, EffectSlot};
use crate::mixer::{Command, Garbage, MAX_BLOCK, Mixer};
use crate::shared::{Meters, Shared};
use crate::{EngineError, PlayMode, SoundBuffer};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EngineConfig {
    /// `None` = system default microphone.
    pub input_device: Option<String>,
    /// `None` = no output; the engine stays idle. Usually the VB-CABLE input endpoint.
    pub output_device: Option<String>,
    /// Mic jitter buffer. Lower = less latency, higher = fewer dropouts.
    pub latency_ms: u32,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            input_device: None,
            output_device: None,
            latency_ms: 10,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum StreamState {
    /// Not configured (no output selected).
    Idle,
    Running {
        device: String,
    },
    Failed(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct EngineStatus {
    pub input: StreamState,
    pub output: StreamState,
    pub sample_rate: u32,
    pub underruns: u64,
    pub overruns: u64,
}

struct Running {
    _input: Option<cpal::Stream>,
    _output: cpal::Stream,
    commands: rtrb::Producer<Command>,
    garbage: rtrb::Consumer<Garbage>,
}

const COMMAND_CAPACITY: usize = 256;
// Larger than MAX_VOICES + commands in flight, and drained every tick.
const GARBAGE_CAPACITY: usize = 1024;
const MIN_RETRY: Duration = Duration::from_secs(2);
const MAX_RETRY: Duration = Duration::from_secs(30);
const DEFAULT_RATE: u32 = 48_000;

pub struct Engine {
    shared: Arc<Shared>,
    config: EngineConfig,
    effects: Vec<EffectSlot>,
    running: Option<Running>,
    input_state: StreamState,
    output_state: StreamState,
    sample_rate: u32,
    last_start: Instant,
    retry_delay: Duration,
}

impl Engine {
    /// Creates the engine and opens streams for `config`. Failures are reported via
    /// [`Engine::status`] and retried by [`Engine::tick`], not returned.
    pub fn new(config: EngineConfig) -> Self {
        let mut engine = Self {
            shared: Arc::default(),
            config,
            effects: Vec::new(),
            running: None,
            input_state: StreamState::Idle,
            output_state: StreamState::Idle,
            sample_rate: DEFAULT_RATE,
            last_start: Instant::now(),
            retry_delay: MIN_RETRY,
        };
        engine.start();
        engine
    }

    pub fn config(&self) -> &EngineConfig {
        &self.config
    }

    pub fn set_config(&mut self, config: EngineConfig) {
        if config != self.config {
            self.config = config;
            self.retry_delay = MIN_RETRY;
            self.start();
        }
    }

    /// Rebuilds both streams from the current config.
    ///
    /// shortcut: any restart (including an input-only fault) drops playing sounds and effect
    /// tails; upgrade to independent input/output restarts if that becomes noticeable.
    pub fn restart(&mut self) {
        self.start();
    }

    fn start(&mut self) {
        // Stop the old streams before opening new ones on the same devices.
        self.running = None;
        self.shared.input_fault.store(false, Relaxed);
        self.shared.output_fault.store(false, Relaxed);
        self.last_start = Instant::now();

        let Some(output_id) = self.config.output_device.clone() else {
            self.input_state = StreamState::Idle;
            self.output_state = StreamState::Idle;
            return;
        };
        let host = cpal::default_host();

        // The mic decides the engine rate: WASAPI capture has no format conversion,
        // while render streams auto-convert (see crate docs).
        let input = find_device(&host, self.config.input_device.as_deref(), true).and_then(|d| {
            let cfg = d.default_input_config()?;
            Ok((d, cfg))
        });
        let output = find_device(&host, Some(&output_id), false).and_then(|d| {
            let cfg = d.default_output_config()?;
            Ok((d, cfg))
        });
        let (out_dev, out_cfg) = match output {
            Ok(o) => o,
            Err(e) => {
                self.fail_output(e);
                return;
            }
        };
        self.sample_rate = match &input {
            Ok((_, cfg)) => cfg.sample_rate(),
            Err(_) => out_cfg.sample_rate(),
        };

        let latency_frames = (self.config.latency_ms as usize * self.sample_rate as usize) / 1000;
        // Room for the jitter target plus a generous burst margin.
        let (mic_tx, mic_rx) =
            rtrb::RingBuffer::new(latency_frames + self.sample_rate as usize / 2);

        let input_stream = match input.and_then(|(d, cfg)| {
            let name = device_name(&d);
            build_input(&d, cfg, mic_tx, self.shared.clone()).map(|s| (s, name))
        }) {
            Ok((stream, name)) => {
                self.input_state = StreamState::Running { device: name };
                Some(stream)
            }
            Err(e) => {
                log::error!("microphone unavailable: {e}");
                self.input_state = StreamState::Failed(e.to_string());
                None
            }
        };

        let (cmd_tx, cmd_rx) = rtrb::RingBuffer::new(COMMAND_CAPACITY);
        let (garbage_tx, garbage_rx) = rtrb::RingBuffer::new(GARBAGE_CAPACITY);
        let mixer = Mixer::new(
            self.sample_rate as f32,
            Box::new(EffectChain::new(
                self.effects.clone(),
                self.sample_rate as f32,
            )),
        );
        let mic = MicReader {
            consumer: input_stream.is_some().then_some(mic_rx),
            target: latency_frames,
            primed: false,
        };
        let config = cpal::StreamConfig {
            channels: out_cfg.channels(),
            sample_rate: self.sample_rate,
            buffer_size: cpal::BufferSize::Default,
        };
        let name = device_name(&out_dev);
        let output_stream = build_output(
            &out_dev,
            config,
            mixer,
            mic,
            cmd_rx,
            garbage_tx,
            self.shared.clone(),
        );
        let output_stream = match output_stream {
            Ok(s) => s,
            Err(e) => {
                self.fail_output(e);
                return;
            }
        };
        log::info!(
            "engine running at {} Hz -> {name} ({} ch)",
            self.sample_rate,
            config.channels
        );
        self.output_state = StreamState::Running { device: name };
        self.retry_delay = MIN_RETRY;
        self.running = Some(Running {
            _input: input_stream,
            _output: output_stream,
            commands: cmd_tx,
            garbage: garbage_rx,
        });
    }

    fn fail_output(&mut self, e: EngineError) {
        log::error!("output unavailable: {e}");
        self.running = None;
        self.output_state = StreamState::Failed(e.to_string());
        if matches!(self.input_state, StreamState::Running { .. }) {
            self.input_state = StreamState::Idle;
        }
    }

    /// Call periodically (every ~50 ms) from a control thread: frees retired buffers and
    /// reconnects lost devices.
    pub fn tick(&mut self) {
        if let Some(r) = &mut self.running {
            while r.garbage.pop().is_ok() {}
        }
        for (fault, state, what) in [
            (
                &self.shared.input_fault,
                &mut self.input_state,
                "microphone",
            ),
            (
                &self.shared.output_fault,
                &mut self.output_state,
                "output device",
            ),
        ] {
            if fault.load(Relaxed) && matches!(state, StreamState::Running { .. }) {
                *state = StreamState::Failed(format!("{what} disconnected or stopped"));
            }
        }
        let any_failed = matches!(self.input_state, StreamState::Failed(_))
            || matches!(self.output_state, StreamState::Failed(_));
        if !any_failed || self.last_start.elapsed() < self.retry_delay {
            return;
        }
        // Only rebuild once every failed device is present again, so a missing mic doesn't
        // interrupt the soundboard every few seconds.
        let host = cpal::default_host();
        let input_back = !matches!(self.input_state, StreamState::Failed(_))
            || find_device(&host, self.config.input_device.as_deref(), true).is_ok();
        let output_back = !matches!(self.output_state, StreamState::Failed(_))
            || find_device(&host, self.config.output_device.as_deref(), false).is_ok();
        if input_back && output_back {
            log::info!("retrying audio devices");
            self.start();
            if self.running.is_none() || matches!(self.input_state, StreamState::Failed(_)) {
                self.retry_delay = (self.retry_delay * 2).min(MAX_RETRY);
            }
        } else {
            self.last_start = Instant::now();
        }
    }

    pub fn status(&self) -> EngineStatus {
        EngineStatus {
            input: self.input_state.clone(),
            output: self.output_state.clone(),
            sample_rate: self.sample_rate,
            underruns: self.shared.underruns.load(Relaxed),
            overruns: self.shared.overruns.load(Relaxed),
        }
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// Peak levels since the last call.
    pub fn meters(&self) -> Meters {
        Meters {
            input_peak: self.shared.input_peak.take(),
            output_peak: self.shared.output_peak.take(),
        }
    }

    /// Ids of sounds currently playing (deduplicated).
    pub fn playing(&self) -> Vec<u32> {
        let mut ids: Vec<u32> = self
            .shared
            .playing
            .iter()
            .map(|a| a.load(Relaxed))
            .filter(|&id| id != 0)
            .collect();
        ids.sort_unstable();
        ids.dedup();
        ids
    }

    pub fn set_mic_gain(&self, gain: f32) {
        self.shared.mic_gain.set(gain.clamp(0.0, 4.0));
    }
    pub fn set_mic_muted(&self, muted: bool) {
        self.shared.mic_muted.store(muted, Relaxed);
    }
    pub fn set_sounds_gain(&self, gain: f32) {
        self.shared.sounds_gain.set(gain.clamp(0.0, 4.0));
    }
    pub fn set_sounds_muted(&self, muted: bool) {
        self.shared.sounds_muted.store(muted, Relaxed);
    }
    pub fn set_master_gain(&self, gain: f32) {
        self.shared.master_gain.set(gain.clamp(0.0, 4.0));
    }

    /// `id` must be non-zero. `buffer` must be decoded at [`Engine::sample_rate`].
    pub fn play(&mut self, id: u32, buffer: SoundBuffer, gain: f32, looped: bool, mode: PlayMode) {
        debug_assert!(id != 0);
        self.send(Command::Play {
            id,
            buffer,
            gain: gain.clamp(0.0, 4.0),
            looped,
            mode,
        });
    }
    pub fn stop(&mut self, id: u32) {
        self.send(Command::Stop(id));
    }
    pub fn stop_all(&mut self) {
        self.send(Command::StopAll);
    }
    pub fn set_sound_gain(&mut self, id: u32, gain: f32) {
        self.send(Command::SetSoundGain {
            id,
            gain: gain.clamp(0.0, 4.0),
        });
    }

    /// Replaces the whole effect chain (add/remove/reorder).
    pub fn set_effects(&mut self, effects: Vec<EffectSlot>) {
        self.effects = effects;
        let chain = Box::new(EffectChain::new(
            self.effects.clone(),
            self.sample_rate as f32,
        ));
        self.send(Command::SetChain(chain));
    }

    /// Changes one effect's parameters or enabled flag without rebuilding the chain, so
    /// tails and envelopes continue smoothly. Changing the effect type rebuilds.
    pub fn update_effect(&mut self, index: usize, slot: EffectSlot) {
        match self.effects.get_mut(index) {
            Some(existing) if existing.config.same_kind(&slot.config) => {
                *existing = slot;
                self.send(Command::UpdateEffect { index, slot });
            }
            Some(existing) => {
                *existing = slot;
                self.set_effects(self.effects.clone());
            }
            None => log::warn!("update_effect: no effect at index {index}"),
        }
    }

    fn send(&mut self, cmd: Command) {
        if let Some(r) = &mut self.running
            && r.commands.push(cmd).is_err()
        {
            log::warn!("audio command queue full; command dropped");
        }
    }
}

fn device_name(d: &cpal::Device) -> String {
    d.description()
        .map(|desc| desc.name().to_string())
        .unwrap_or_else(|_| "Unknown device".into())
}

fn error_handler(shared: Arc<Shared>, input: bool) -> impl FnMut(cpal::Error) + Send + 'static {
    move |err| match err.kind() {
        cpal::ErrorKind::Xrun => {
            shared.underruns.fetch_add(1, Relaxed);
        }
        cpal::ErrorKind::RealtimeDenied => log::warn!("audio thread priority denied: {err}"),
        _ => {
            log::error!(
                "{} stream error: {err}",
                if input { "input" } else { "output" }
            );
            let flag = if input {
                &shared.input_fault
            } else {
                &shared.output_fault
            };
            flag.store(true, Relaxed);
        }
    }
}

fn build_input(
    device: &cpal::Device,
    supported: cpal::SupportedStreamConfig,
    producer: rtrb::Producer<f32>,
    shared: Arc<Shared>,
) -> Result<cpal::Stream, EngineError> {
    let format = supported.sample_format();
    let config: cpal::StreamConfig = supported.into();
    let stream = match format {
        cpal::SampleFormat::F32 => input_stream::<f32>(device, config, producer, shared),
        cpal::SampleFormat::I16 => input_stream::<i16>(device, config, producer, shared),
        cpal::SampleFormat::I32 => input_stream::<i32>(device, config, producer, shared),
        cpal::SampleFormat::U16 => input_stream::<u16>(device, config, producer, shared),
        other => return Err(EngineError::UnsupportedFormat(other)),
    }?;
    stream.play()?;
    Ok(stream)
}

fn input_stream<T>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    mut producer: rtrb::Producer<f32>,
    shared: Arc<Shared>,
) -> Result<cpal::Stream, EngineError>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let channels = config.channels.max(1) as usize;
    let errors = error_handler(shared.clone(), true);
    let stream = device.build_input_stream::<T, _, _>(
        config,
        move |data: &[T], _| {
            let mut peak = 0f32;
            let mut dropped = false;
            for frame in data.chunks_exact(channels) {
                let mono =
                    frame.iter().map(|s| f32::from_sample(*s)).sum::<f32>() / channels as f32;
                peak = peak.max(mono.abs());
                if !dropped && producer.push(mono).is_err() {
                    dropped = true;
                }
            }
            if dropped {
                shared.overruns.fetch_add(1, Relaxed);
            }
            // Meter shows what is actually sent: post-gain, zero when muted.
            let gain = if shared.mic_muted.load(Relaxed) {
                0.0
            } else {
                shared.mic_gain.get()
            };
            shared.input_peak.max(peak * gain);
        },
        errors,
        None,
    )?;
    Ok(stream)
}

fn build_output(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    mut mixer: Mixer,
    mut mic: MicReader,
    mut commands: rtrb::Consumer<Command>,
    mut garbage: rtrb::Producer<Garbage>,
    shared: Arc<Shared>,
) -> Result<cpal::Stream, EngineError> {
    let channels = config.channels.max(1) as usize;
    let mut mic_buf = vec![0.0f32; MAX_BLOCK];
    let mut out_buf = vec![0.0f32; MAX_BLOCK];
    let errors = error_handler(shared.clone(), false);
    let stream = device.build_output_stream::<f32, _, _>(
        config,
        move |data: &mut [f32], _| {
            // If the garbage queue is ever full the object is freed here, on the audio
            // thread: a rare glitch is preferable to a leak.
            let mut dispose = |g| {
                let _ = garbage.push(g);
            };
            while let Ok(cmd) = commands.pop() {
                mixer.handle(cmd, &mut dispose);
            }
            for chunk in data.chunks_mut(MAX_BLOCK * channels) {
                let frames = chunk.len() / channels;
                let mic_block = &mut mic_buf[..frames];
                let out_block = &mut out_buf[..frames];
                mic.read(mic_block, &shared);
                mixer.render(mic_block, out_block, &shared, &mut dispose);
                for (frame, s) in chunk.chunks_exact_mut(channels).zip(out_block.iter()) {
                    frame.fill(*s);
                }
            }
        },
        errors,
        None,
    )?;
    stream.play()?;
    Ok(stream)
}

/// Jitter buffer between the mic and output callbacks, which run on independent clocks.
///
/// Holds about `target` frames in reserve. If the mic clock runs slow the buffer drains and
/// re-primes (a short gap); if it runs fast the excess is dropped (a small skip).
///
/// shortcut: drift is corrected by skipping/re-priming, which can click every few minutes
/// with badly mismatched clocks; upgrade to adaptive resampling (rubato `Async`) if reported.
struct MicReader {
    consumer: Option<rtrb::Consumer<f32>>,
    target: usize,
    primed: bool,
}

impl MicReader {
    fn read(&mut self, dst: &mut [f32], shared: &Shared) {
        let Some(c) = &mut self.consumer else {
            dst.fill(0.0);
            return;
        };
        let n = dst.len();
        let avail = c.slots();
        if !self.primed {
            if avail < self.target + n {
                dst.fill(0.0);
                return;
            }
            self.primed = true;
        }
        if avail < n {
            shared.underruns.fetch_add(1, Relaxed);
            self.primed = false;
        } else if avail > self.target + 3 * n {
            // More than ~2 blocks of slack is pure added delay; trim back to the target.
            let excess = avail - (self.target + n);
            if let Ok(chunk) = c.read_chunk(excess) {
                chunk.commit_all();
            }
            shared.overruns.fetch_add(1, Relaxed);
        }
        let take = n.min(c.slots());
        match c.read_chunk(take) {
            Ok(chunk) => {
                let (a, b) = chunk.as_slices();
                dst[..a.len()].copy_from_slice(a);
                dst[a.len()..take].copy_from_slice(b);
                chunk.commit_all();
            }
            Err(_) => return dst.fill(0.0),
        }
        dst[take..].fill(0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reader(target: usize) -> (rtrb::Producer<f32>, MicReader) {
        let (tx, rx) = rtrb::RingBuffer::new(10_000);
        (
            tx,
            MicReader {
                consumer: Some(rx),
                target,
                primed: false,
            },
        )
    }

    fn push(tx: &mut rtrb::Producer<f32>, n: usize, v: f32) {
        for _ in 0..n {
            tx.push(v).unwrap();
        }
    }

    #[test]
    fn primes_before_reading_then_streams() {
        let shared = Shared::default();
        let (mut tx, mut r) = reader(100);
        let mut buf = vec![9.0; 50];
        push(&mut tx, 120, 1.0);
        r.read(&mut buf, &shared);
        assert!(
            buf.iter().all(|&s| s == 0.0),
            "must wait for target + block"
        );
        push(&mut tx, 40, 1.0);
        r.read(&mut buf, &shared);
        assert!(buf.iter().all(|&s| s == 1.0));
        assert_eq!(shared.underruns.load(Relaxed), 0);
    }

    #[test]
    fn underrun_zero_fills_and_reprimes() {
        let shared = Shared::default();
        let (mut tx, mut r) = reader(10);
        push(&mut tx, 60, 1.0);
        let mut buf = vec![0.0; 50];
        r.read(&mut buf, &shared);
        r.read(&mut buf, &shared);
        assert_eq!(&buf[..10], &[1.0; 10]);
        assert!(buf[10..].iter().all(|&s| s == 0.0));
        assert_eq!(shared.underruns.load(Relaxed), 1);
        assert!(!r.primed);
    }

    #[test]
    fn excess_backlog_is_dropped_to_bound_latency() {
        let shared = Shared::default();
        let (mut tx, mut r) = reader(100);
        r.primed = true;
        push(&mut tx, 1000, 0.0);
        push(&mut tx, 150, 1.0);
        let mut buf = vec![0.0; 50];
        r.read(&mut buf, &shared);
        assert_eq!(shared.overruns.load(Relaxed), 1);
        // Kept only target + block; what's read is the newest audio, not 1000-sample-old.
        assert_eq!(r.consumer.as_ref().unwrap().slots(), 100);
        assert!(buf.iter().all(|&s| s == 1.0));
    }
}
