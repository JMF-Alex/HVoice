//! Voice Studio audio engine.
//!
//! Independent of any UI framework. The real-time path is:
//!
//! ```text
//! mic (cpal input cb) --rtrb--> output cb: drain commands -> Mixer::render -> device
//!                                            ^ voices (Arc<[f32]> sound buffers)
//! control thread --rtrb Command--------------+   finished buffers --rtrb--> control (freed there)
//! ```
//!
//! The engine runs at the input device's native rate. The output stream is opened at that
//! same rate and WASAPI (AUTOCONVERTPCM) resamples to the endpoint, so no resampler runs on
//! the real-time path. Sound files are resampled once, at decode time.
//!
//! The cpal output stream is only one possible sink: `mixer::Mixer` is a plain struct, so a future
//! native virtual-microphone driver can drive `Mixer::render` without touching the DSP.

mod decode;
mod devices;
mod dsp;
pub mod effects;
mod engine;
mod error;
mod mixer;
mod shared;

pub use decode::decode_file;
pub use devices::{DeviceInfo, list_input_devices, list_output_devices};
pub use effects::{EffectConfig, EffectSlot};
pub use engine::{Engine, EngineConfig, EngineStatus, StreamState};
pub use error::{DecodeError, EngineError};
pub use mixer::{MAX_VOICES, PlayMode, SoundBuffer};
pub use shared::Meters;
