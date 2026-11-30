//! Global keyboard shortcuts (work while the window is hidden or unfocused).

use std::str::FromStr;

use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

use crate::state::{AppError, AppResult, AppState};

#[derive(Clone, Copy)]
enum Action {
    Play(u32),
    StopAll,
}

pub fn validate(hotkey: &str) -> AppResult<()> {
    Shortcut::from_str(hotkey)
        .map(|_| ())
        .map_err(|e| AppError::Hotkey(hotkey.into(), format!("is not valid: {e}")))
}

/// Re-registers every shortcut from the config. Returns the hotkeys that could not be
/// registered (typically already taken by another application).
pub fn register_all(app: &AppHandle) -> Vec<(String, String)> {
    let gs = app.global_shortcut();
    if let Err(e) = gs.unregister_all() {
        log::error!("unregister shortcuts: {e}");
    }
    let state = app.state::<AppState>();
    let bindings: Vec<(String, Action)> = {
        let cfg = state.config();
        cfg.sounds
            .iter()
            .filter_map(|s| Some((s.hotkey.clone()?, Action::Play(s.id))))
            .chain(cfg.stop_all_hotkey.clone().map(|h| (h, Action::StopAll)))
            .collect()
    };
    let mut failed = Vec::new();
    for (hotkey, action) in bindings {
        let result = Shortcut::from_str(&hotkey)
            .map_err(|e| e.to_string())
            .and_then(|sc| {
                gs.on_shortcut(sc, move |app, _, event| {
                    if event.state == ShortcutState::Pressed {
                        trigger(app, action);
                    }
                })
                .map_err(|e| e.to_string())
            });
        if let Err(e) = result {
            log::warn!("hotkey {hotkey} unavailable: {e}");
            failed.push((hotkey, e));
        }
    }
    failed
}

fn trigger(app: &AppHandle, action: Action) {
    let app = app.clone();
    // Off the event loop: playing may need to decode a file.
    std::thread::spawn(move || {
        let state = app.state::<AppState>();
        match action {
            Action::Play(id) => {
                if let Err(e) = crate::soundboard::play(&state, id) {
                    log::error!("hotkey play {id}: {e}");
                }
            }
            Action::StopAll => state.engine().stop_all(),
        }
    });
}
