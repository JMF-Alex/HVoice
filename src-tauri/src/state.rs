use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};

use audio_engine::{
    DecodeError, Engine, EngineConfig, EngineError, EngineStatus, SoundBuffer, StreamState,
};
use serde::Serialize;

use crate::config::AppConfig;

/// Backend state. These mutexes are control-side only: the audio callbacks never touch
/// them (they talk to the engine through lock-free queues and atomics).
///
/// Lock order, when more than one is needed: config -> cache -> engine.
pub struct AppState {
    pub engine: Mutex<Engine>,
    pub config: Mutex<AppConfig>,
    pub cache: Mutex<SoundCache>,
    /// Config changed since the last save; the tick thread saves it (debounced).
    pub dirty: AtomicBool,
    pub config_path: PathBuf,
    pub sounds_dir: PathBuf,
}

/// A poisoned lock means a panic elsewhere; the data is still usable, so keep going.
pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl AppState {
    pub fn config(&self) -> MutexGuard<'_, AppConfig> {
        lock(&self.config)
    }
    pub fn engine(&self) -> MutexGuard<'_, Engine> {
        lock(&self.engine)
    }
    /// Mutates the config and schedules a save.
    pub fn update_config<R>(&self, f: impl FnOnce(&mut AppConfig) -> R) -> R {
        let r = f(&mut self.config());
        self.dirty.store(true, Ordering::Relaxed);
        r
    }
    pub fn save_now(&self) {
        let cfg = self.config().clone();
        if let Err(e) = cfg.save(&self.config_path) {
            log::error!("failed to save config: {e}");
        }
    }
}

pub fn engine_config(cfg: &AppConfig) -> EngineConfig {
    EngineConfig {
        input_device: cfg.input_device.clone(),
        output_device: cfg.output_device.clone(),
        latency_ms: cfg.latency_ms,
    }
}

/// Decoded sounds, valid for one engine sample rate.
#[derive(Default)]
pub struct SoundCache {
    pub rate: u32,
    pub buffers: HashMap<u32, SoundBuffer>,
}

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error(transparent)]
    Engine(#[from] EngineError),
    #[error(transparent)]
    Decode(#[from] DecodeError),
    #[error("file error: {0}")]
    Io(#[from] std::io::Error),
    #[error("sound {0} not found")]
    SoundNotFound(u32),
    #[error("preset '{0}' not found")]
    PresetNotFound(String),
    #[error("hotkey '{0}' {1}")]
    Hotkey(String, String),
    #[error("invalid effect index {0}")]
    EffectIndex(usize),
    #[error("{0}")]
    System(String),
}

// Tauri sends command errors to the frontend as their message.
impl Serialize for AppError {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}

pub type AppResult<T> = Result<T, AppError>;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamDto {
    pub state: &'static str,
    pub device: Option<String>,
    pub error: Option<String>,
}

impl From<&StreamState> for StreamDto {
    fn from(s: &StreamState) -> Self {
        match s {
            StreamState::Idle => Self {
                state: "idle",
                device: None,
                error: None,
            },
            StreamState::Running { device } => Self {
                state: "running",
                device: Some(device.clone()),
                error: None,
            },
            StreamState::Failed(e) => Self {
                state: "failed",
                device: None,
                error: Some(e.clone()),
            },
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusDto {
    pub input: StreamDto,
    pub output: StreamDto,
    pub sample_rate: u32,
    pub underruns: u64,
    pub overruns: u64,
}

impl From<&EngineStatus> for StatusDto {
    fn from(s: &EngineStatus) -> Self {
        Self {
            input: (&s.input).into(),
            output: (&s.output).into(),
            sample_rate: s.sample_rate,
            underruns: s.underruns,
            overruns: s.overruns,
        }
    }
}
