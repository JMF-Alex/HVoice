use thiserror::Error;

#[derive(Debug, Error)]
pub enum EngineError {
    #[error("audio device not found: {0}")]
    DeviceNotFound(String),
    #[error("no default {0} device")]
    NoDefaultDevice(&'static str),
    #[error("audio backend error: {0}")]
    Backend(#[from] cpal::Error),
    #[error("unsupported sample format: {0}")]
    UnsupportedFormat(cpal::SampleFormat),
}

#[derive(Debug, Error)]
pub enum DecodeError {
    #[error("cannot open file: {0}")]
    Io(#[from] std::io::Error),
    #[error("unsupported or corrupt audio file: {0}")]
    Format(#[from] symphonia::core::errors::Error),
    #[error("file has no decodable audio track")]
    NoTrack,
    #[error("resampling failed: {0}")]
    Resample(String),
    #[error("file is longer than {0} minutes")]
    TooLong(usize),
    #[error("file contains no audio")]
    Empty,
}
