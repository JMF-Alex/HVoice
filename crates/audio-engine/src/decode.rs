//! Offline file decoding for the soundboard: any Symphonia format -> mono f32 at engine rate.
//! Runs on a worker thread, never on the audio thread.

use std::fs::File;
use std::path::Path;

use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Fft, FixedSync, Resampler};
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;

use crate::{DecodeError, SoundBuffer};

/// Sounds longer than this are rejected rather than eating hundreds of MB of RAM.
const MAX_SECONDS: usize = 20 * 60;

pub fn decode_file(path: &Path, target_rate: u32) -> Result<SoundBuffer, DecodeError> {
    let mss = MediaSourceStream::new(Box::new(File::open(path)?), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let mut format = symphonia::default::get_probe().probe(
        &hint,
        mss,
        FormatOptions::default(),
        MetadataOptions::default(),
    )?;
    let track = format
        .default_track(TrackType::Audio)
        .ok_or(DecodeError::NoTrack)?;
    let track_id = track.id;
    let params = track
        .codec_params
        .as_ref()
        .and_then(|p| p.audio())
        .ok_or(DecodeError::NoTrack)?;
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(params, &AudioDecoderOptions::default())?;

    let mut mono = Vec::new();
    let mut interleaved: Vec<f32> = Vec::new();
    let mut source_rate = 0;
    loop {
        let packet = match format.next_packet() {
            Ok(Some(p)) => p,
            Ok(None) => break,
            Err(SymError::ResetRequired) => break,
            Err(e) => return Err(e.into()),
        };
        if packet.track_id != track_id {
            continue;
        }
        let buf = match decoder.decode(&packet) {
            Ok(b) => b,
            // A corrupt frame is skipped, as players do; anything else is fatal.
            Err(SymError::DecodeError(e)) => {
                log::warn!("skipping corrupt frame in {}: {e}", path.display());
                continue;
            }
            Err(e) => return Err(e.into()),
        };
        source_rate = buf.spec().rate();
        let channels = buf.spec().channels().count().max(1);
        buf.copy_to_vec_interleaved(&mut interleaved);
        mono.extend(
            interleaved
                .chunks_exact(channels)
                .map(|f| f.iter().sum::<f32>() / channels as f32),
        );
        if mono.len() > MAX_SECONDS * source_rate as usize {
            return Err(DecodeError::TooLong(MAX_SECONDS / 60));
        }
    }
    if mono.is_empty() || source_rate == 0 {
        return Err(DecodeError::Empty);
    }
    let out = if source_rate == target_rate {
        mono
    } else {
        resample(&mono, source_rate, target_rate)?
    };
    Ok(out.into())
}

fn resample(input: &[f32], from: u32, to: u32) -> Result<Vec<f32>, DecodeError> {
    let err = |e: &dyn std::fmt::Display| DecodeError::Resample(e.to_string());
    let mut r = Fft::<f32>::new(from as usize, to as usize, 1024, 1, FixedSync::Input)
        .map_err(|e| err(&e))?;
    let adapter = InterleavedSlice::new(input, 1, input.len()).map_err(|e| err(&e))?;
    let out = r
        .process_all(&adapter, input.len(), None)
        .map_err(|e| err(&e))?;
    Ok(out.take_data())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Writes a minimal 16-bit PCM WAV.
    fn write_wav(path: &Path, rate: u32, channels: u16, samples: &[i16]) {
        let data_len = (samples.len() * 2) as u32;
        let mut b = Vec::new();
        b.extend(b"RIFF");
        b.extend((36 + data_len).to_le_bytes());
        b.extend(b"WAVEfmt ");
        b.extend(16u32.to_le_bytes());
        b.extend(1u16.to_le_bytes());
        b.extend(channels.to_le_bytes());
        b.extend(rate.to_le_bytes());
        b.extend((rate * channels as u32 * 2).to_le_bytes());
        b.extend((channels * 2).to_le_bytes());
        b.extend(16u16.to_le_bytes());
        b.extend(b"data");
        b.extend(data_len.to_le_bytes());
        for s in samples {
            b.extend(s.to_le_bytes());
        }
        std::fs::write(path, b).unwrap();
    }

    #[test]
    fn decodes_stereo_wav_to_mono_and_resamples() {
        let dir = std::env::temp_dir();
        let path = dir.join("voice_studio_decode_test.wav");
        // 1 s of stereo at 44.1 kHz, both channels at 0.25 full scale.
        let frames = 44_100;
        let samples: Vec<i16> = (0..frames).flat_map(|_| [8192i16, 8192]).collect();
        write_wav(&path, 44_100, 2, &samples);

        let same = decode_file(&path, 44_100).unwrap();
        assert_eq!(same.len(), frames);
        assert!((same[100] - 0.25).abs() < 1e-3);

        let up = decode_file(&path, 48_000).unwrap();
        assert!((up.len() as i64 - 48_000).abs() <= 2, "len {}", up.len());
        assert!((up[24_000] - 0.25).abs() < 1e-2);
        std::fs::remove_file(path).ok();
    }

    #[test]
    fn rejects_garbage_file() {
        let path = std::env::temp_dir().join("voice_studio_garbage.mp3");
        std::fs::write(&path, b"definitely not audio").unwrap();
        assert!(decode_file(&path, 48_000).is_err());
        std::fs::remove_file(path).ok();
    }
}
