//! Sound library: importing files, decode cache, playback.

use std::path::Path;

use audio_engine::{SoundBuffer, decode_file};

use crate::config::Sound;
use crate::state::{AppError, AppResult, AppState, lock};

pub const EXTENSIONS: &[&str] = &["mp3", "wav", "flac", "ogg", "m4a", "aac"];

/// Copies a file into the library and validates it decodes. The library owns its copy, so
/// sounds survive the original being moved or deleted.
pub fn import(state: &AppState, source: &Path) -> AppResult<Sound> {
    let rate = state.engine().sample_rate();
    // Decode first: a file we can't play never enters the library.
    let buffer = decode_file(source, rate)?;

    let name = source
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Sound".into());
    let ext = source
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();

    std::fs::create_dir_all(&state.sounds_dir)?;
    let sound = state.update_config(|cfg| {
        let id = cfg.next_sound_id();
        let sound = Sound {
            id,
            name,
            file: format!("{id}.{ext}"),
            ..Default::default()
        };
        cfg.sounds.push(sound.clone());
        sound
    });
    if let Err(e) = std::fs::copy(source, state.sounds_dir.join(&sound.file)) {
        state.update_config(|cfg| cfg.sounds.retain(|s| s.id != sound.id));
        return Err(e.into());
    }
    let mut cache = lock(&state.cache);
    if cache.rate == rate {
        cache.buffers.insert(sound.id, buffer);
    }
    Ok(sound)
}

pub fn delete(state: &AppState, id: u32) -> AppResult<()> {
    let sound = state
        .update_config(|cfg| {
            let pos = cfg.sounds.iter().position(|s| s.id == id)?;
            Some(cfg.sounds.remove(pos))
        })
        .ok_or(AppError::SoundNotFound(id))?;
    state.engine().stop(id);
    lock(&state.cache).buffers.remove(&id);
    if let Err(e) = std::fs::remove_file(state.sounds_dir.join(&sound.file)) {
        log::warn!("could not delete {}: {e}", sound.file);
    }
    Ok(())
}

/// Returns the decoded buffer at the engine's current rate, decoding if needed.
/// Blocking: call from a worker thread, not the UI event loop.
fn buffer_for(state: &AppState, sound: &Sound, rate: u32) -> AppResult<SoundBuffer> {
    {
        let mut cache = lock(&state.cache);
        if cache.rate != rate {
            cache.buffers.clear();
            cache.rate = rate;
        }
        if let Some(b) = cache.buffers.get(&sound.id) {
            return Ok(b.clone());
        }
    }
    let buffer = decode_file(&state.sounds_dir.join(&sound.file), rate)?;
    let mut cache = lock(&state.cache);
    if cache.rate == rate {
        cache.buffers.insert(sound.id, buffer.clone());
    }
    Ok(buffer)
}

pub fn play(state: &AppState, id: u32) -> AppResult<()> {
    let sound = state
        .config()
        .sounds
        .iter()
        .find(|s| s.id == id)
        .cloned()
        .ok_or(AppError::SoundNotFound(id))?;
    let rate = state.engine().sample_rate();
    let buffer = buffer_for(state, &sound, rate)?;
    let mut engine = state.engine();
    if engine.sample_rate() != rate {
        // Device restarted at a new rate while we decoded; skip rather than play off-pitch.
        return Err(AppError::System("audio device changed, try again".into()));
    }
    engine.play(id, buffer, sound.gain, sound.looped, sound.mode);
    Ok(())
}

/// Decodes every sound in the background so first presses are instant.
pub fn warm_cache(state: &AppState) {
    let sounds = state.config().sounds.clone();
    let rate = state.engine().sample_rate();
    for sound in &sounds {
        if let Err(e) = buffer_for(state, sound, rate) {
            log::warn!("cannot load sound '{}': {e}", sound.name);
        }
    }
}
