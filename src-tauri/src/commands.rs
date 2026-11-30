//! Tauri commands: the frontend's only way into the backend. None of these run on the audio
//! threads; they update config and forward to the engine's lock-free control API.

use audio_engine::{DeviceInfo, EffectSlot, list_input_devices, list_output_devices};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_dialog::DialogExt;

use crate::config::{AppConfig, Preset, Sound, builtin_presets};
use crate::state::{AppError, AppResult, AppState, StatusDto, engine_config};
use crate::{hotkeys, soundboard};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceDto {
    id: String,
    name: String,
    is_default: bool,
}

impl From<DeviceInfo> for DeviceDto {
    fn from(d: DeviceInfo) -> Self {
        Self {
            id: d.id,
            name: d.name,
            is_default: d.is_default,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Devices {
    inputs: Vec<DeviceDto>,
    outputs: Vec<DeviceDto>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    config: AppConfig,
    builtin_presets: Vec<Preset>,
    devices: Devices,
    status: StatusDto,
    autostart: bool,
}

/// VB-CABLE's playback endpoint. Apps then record from "CABLE Output".
pub const VIRTUAL_CABLE_HINT: &str = "CABLE Input";

#[tauri::command]
pub fn get_snapshot(app: AppHandle, state: State<AppState>) -> AppResult<Snapshot> {
    Ok(Snapshot {
        config: state.config().clone(),
        builtin_presets: builtin_presets(),
        devices: refresh_devices()?,
        status: (&state.engine().status()).into(),
        autostart: app.autolaunch().is_enabled().unwrap_or(false),
    })
}

#[tauri::command]
pub fn refresh_devices() -> AppResult<Devices> {
    Ok(Devices {
        inputs: list_input_devices()?.into_iter().map(Into::into).collect(),
        outputs: list_output_devices()?.into_iter().map(Into::into).collect(),
    })
}

#[tauri::command]
pub fn set_devices(
    state: State<AppState>,
    input: Option<String>,
    output: Option<String>,
    latency_ms: u32,
) -> StatusDto {
    let engine_cfg = state.update_config(|cfg| {
        cfg.input_device = input;
        cfg.output_device = output;
        cfg.latency_ms = latency_ms.clamp(5, 200);
        engine_config(cfg)
    });
    let mut engine = state.engine();
    engine.set_config(engine_cfg);
    (&engine.status()).into()
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "camelCase")]
pub enum Channel {
    Mic,
    Sounds,
    Master,
}

#[tauri::command]
pub fn set_gain(state: State<AppState>, channel: Channel, gain: f32) -> AppResult<()> {
    if !gain.is_finite() {
        return Err(AppError::System("gain must be a number".into()));
    }
    let gain = gain.clamp(0.0, 4.0);
    state.update_config(|cfg| match channel {
        Channel::Mic => cfg.mic_gain = gain,
        Channel::Sounds => cfg.sounds_gain = gain,
        Channel::Master => cfg.master_gain = gain,
    });
    let engine = state.engine();
    match channel {
        Channel::Mic => engine.set_mic_gain(gain),
        Channel::Sounds => engine.set_sounds_gain(gain),
        Channel::Master => engine.set_master_gain(gain),
    }
    Ok(())
}

#[tauri::command]
pub fn set_muted(app: AppHandle, state: State<AppState>, channel: Channel, muted: bool) {
    apply_muted(&state, channel, muted);
    crate::tray::sync(&app);
}

pub fn apply_muted(state: &AppState, channel: Channel, muted: bool) {
    state.update_config(|cfg| match channel {
        Channel::Mic => cfg.mic_muted = muted,
        Channel::Sounds => cfg.sounds_muted = muted,
        Channel::Master => {}
    });
    let engine = state.engine();
    match channel {
        Channel::Mic => engine.set_mic_muted(muted),
        Channel::Sounds => engine.set_sounds_muted(muted),
        Channel::Master => {}
    }
}

#[tauri::command]
pub fn set_effect(state: State<AppState>, index: usize, slot: EffectSlot) -> AppResult<()> {
    state.update_config(|cfg| {
        let existing = cfg
            .effects
            .get_mut(index)
            .ok_or(AppError::EffectIndex(index))?;
        // The chain layout is fixed; only parameters and the enabled flag change.
        if !existing.config.same_kind(&slot.config) {
            return Err(AppError::EffectIndex(index));
        }
        *existing = slot;
        cfg.active_preset = None;
        Ok(())
    })?;
    state.engine().update_effect(index, slot);
    Ok(())
}

#[tauri::command]
pub fn apply_preset(state: State<AppState>, name: String) -> AppResult<Vec<EffectSlot>> {
    let effects = state.update_config(|cfg| {
        let preset = builtin_presets()
            .into_iter()
            .chain(cfg.presets.iter().cloned())
            .find(|p| p.name == name)
            .ok_or_else(|| AppError::PresetNotFound(name.clone()))?;
        cfg.effects = preset.effects;
        cfg.active_preset = Some(name);
        Ok::<_, AppError>(cfg.effects.clone())
    })?;
    state.engine().set_effects(effects.clone());
    Ok(effects)
}

#[tauri::command]
pub fn save_preset(state: State<AppState>, name: String) -> AppResult<Vec<Preset>> {
    let name = name.trim().to_string();
    if name.is_empty() || builtin_presets().iter().any(|p| p.name == name) {
        return Err(AppError::System(
            "choose a name that isn't empty or a built-in preset".into(),
        ));
    }
    Ok(state.update_config(|cfg| {
        cfg.presets.retain(|p| p.name != name);
        cfg.presets.push(Preset {
            name: name.clone(),
            effects: cfg.effects.clone(),
        });
        cfg.active_preset = Some(name);
        cfg.presets.clone()
    }))
}

#[tauri::command]
pub fn delete_preset(state: State<AppState>, name: String) -> Vec<Preset> {
    state.update_config(|cfg| {
        cfg.presets.retain(|p| p.name != name);
        if cfg.active_preset.as_deref() == Some(&name) {
            cfg.active_preset = None;
        }
        cfg.presets.clone()
    })
}

/// Opens a file picker and imports the chosen files. Per-file failures are reported in
/// `errors` without aborting the rest.
#[derive(Serialize)]
pub struct ImportResult {
    sounds: Vec<Sound>,
    errors: Vec<String>,
}

#[tauri::command]
pub async fn import_sounds(app: AppHandle) -> AppResult<ImportResult> {
    tauri::async_runtime::spawn_blocking(move || {
        let files = app
            .dialog()
            .file()
            .set_title("Import sounds")
            .add_filter("Audio", soundboard::EXTENSIONS)
            .blocking_pick_files()
            .unwrap_or_default();
        let state = app.state::<AppState>();
        let mut result = ImportResult {
            sounds: Vec::new(),
            errors: Vec::new(),
        };
        for file in files {
            let path = match file.into_path() {
                Ok(p) => p,
                Err(e) => {
                    result.errors.push(e.to_string());
                    continue;
                }
            };
            match soundboard::import(&state, &path) {
                Ok(s) => result.sounds.push(s),
                Err(e) => {
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    result.errors.push(format!("{name}: {e}"));
                }
            }
        }
        result
    })
    .await
    .map_err(|e| AppError::System(e.to_string()))
}

#[tauri::command]
pub fn update_sound(app: AppHandle, state: State<AppState>, sound: Sound) -> AppResult<()> {
    if let Some(h) = &sound.hotkey {
        hotkeys::validate(h)?;
        let cfg = state.config();
        let taken = cfg
            .sounds
            .iter()
            .any(|s| s.id != sound.id && s.hotkey.as_ref() == Some(h))
            || cfg.stop_all_hotkey.as_ref() == Some(h);
        if taken {
            return Err(AppError::Hotkey(h.clone(), "is already used".into()));
        }
    }
    let previous = state.update_config(|cfg| {
        let existing = cfg.sounds.iter_mut().find(|s| s.id == sound.id)?;
        let previous = existing.clone();
        // The backing file is owned by the backend, never renamed by the UI.
        *existing = Sound {
            file: previous.file.clone(),
            gain: sound.gain.clamp(0.0, 4.0),
            ..sound.clone()
        };
        Some(previous)
    });
    let previous = previous.ok_or(AppError::SoundNotFound(sound.id))?;
    state
        .engine()
        .set_sound_gain(sound.id, sound.gain.clamp(0.0, 4.0));
    if previous.hotkey != sound.hotkey {
        let failed = hotkeys::register_all(&app);
        if let Some(h) = &sound.hotkey
            && let Some((_, e)) = failed.iter().find(|(f, _)| f == h)
        {
            let err = AppError::Hotkey(h.clone(), format!("could not be registered: {e}"));
            state.update_config(|cfg| {
                if let Some(s) = cfg.sounds.iter_mut().find(|s| s.id == sound.id) {
                    s.hotkey = previous.hotkey.clone();
                }
            });
            hotkeys::register_all(&app);
            return Err(err);
        }
    }
    Ok(())
}

#[tauri::command]
pub fn delete_sound(app: AppHandle, state: State<AppState>, id: u32) -> AppResult<()> {
    let had_hotkey = state
        .config()
        .sounds
        .iter()
        .any(|s| s.id == id && s.hotkey.is_some());
    soundboard::delete(&state, id)?;
    if had_hotkey {
        hotkeys::register_all(&app);
    }
    Ok(())
}

#[tauri::command]
pub async fn play_sound(app: AppHandle, id: u32) -> AppResult<()> {
    tauri::async_runtime::spawn_blocking(move || soundboard::play(&app.state::<AppState>(), id))
        .await
        .map_err(|e| AppError::System(e.to_string()))?
}

#[tauri::command]
pub fn stop_sound(state: State<AppState>, id: u32) {
    state.engine().stop(id);
}

#[tauri::command]
pub fn stop_all(state: State<AppState>) {
    state.engine().stop_all();
}

#[tauri::command]
pub fn set_stop_all_hotkey(
    app: AppHandle,
    state: State<AppState>,
    hotkey: Option<String>,
) -> AppResult<()> {
    if let Some(h) = &hotkey {
        hotkeys::validate(h)?;
        if state
            .config()
            .sounds
            .iter()
            .any(|s| s.hotkey.as_ref() == Some(h))
        {
            return Err(AppError::Hotkey(h.clone(), "is already used".into()));
        }
    }
    let previous =
        state.update_config(|cfg| std::mem::replace(&mut cfg.stop_all_hotkey, hotkey.clone()));
    let failed = hotkeys::register_all(&app);
    if let Some(h) = &hotkey
        && let Some((_, e)) = failed.iter().find(|(f, _)| f == h)
    {
        let err = AppError::Hotkey(h.clone(), format!("could not be registered: {e}"));
        state.update_config(|cfg| cfg.stop_all_hotkey = previous);
        hotkeys::register_all(&app);
        return Err(err);
    }
    Ok(())
}

#[tauri::command]
pub fn set_app_settings(
    app: AppHandle,
    state: State<AppState>,
    minimize_to_tray: bool,
    autostart: bool,
) -> AppResult<()> {
    state.update_config(|cfg| cfg.minimize_to_tray = minimize_to_tray);
    let launcher = app.autolaunch();
    let result = if autostart {
        launcher.enable()
    } else {
        launcher.disable()
    };
    result.map_err(|e| AppError::System(format!("could not change startup setting: {e}")))
}

#[tauri::command]
pub fn restart_engine(state: State<AppState>) -> StatusDto {
    let mut engine = state.engine();
    engine.restart();
    (&engine.status()).into()
}

/// Tells the UI the config changed outside of it (tray menu).
pub fn notify_config(app: &AppHandle) {
    let cfg = app.state::<AppState>().config().clone();
    if let Err(e) = app.emit("config-changed", cfg) {
        log::warn!("emit config-changed: {e}");
    }
}
