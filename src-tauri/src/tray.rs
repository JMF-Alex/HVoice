//! System tray: the app keeps running (and routing audio) with the window hidden.

use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Wry};

use crate::commands::{Channel, apply_muted, notify_config};
use crate::state::AppState;

struct TrayState {
    mute: CheckMenuItem<Wry>,
}

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let muted = app.state::<AppState>().config().mic_muted;
    let show = MenuItem::with_id(app, "show", "Show Voice Studio", true, None::<&str>)?;
    let mute = CheckMenuItem::with_id(app, "mute", "Mute microphone", true, muted, None::<&str>)?;
    let stop = MenuItem::with_id(app, "stop", "Stop all sounds", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(
        app,
        &[
            &show,
            &PredefinedMenuItem::separator(app)?,
            &mute,
            &stop,
            &PredefinedMenuItem::separator(app)?,
            &quit,
        ],
    )?;
    app.manage(TrayState { mute });

    let mut builder = TrayIconBuilder::with_id("main")
        .tooltip("Voice Studio")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => show_main(app),
            "mute" => {
                let state = app.state::<AppState>();
                let muted = !state.config().mic_muted;
                apply_muted(&state, Channel::Mic, muted);
                sync(app);
                notify_config(app);
            }
            "stop" => app.state::<AppState>().engine().stop_all(),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}

/// Keeps the tray checkbox in step with the config.
pub fn sync(app: &AppHandle) {
    if let Some(tray) = app.try_state::<TrayState>() {
        let muted = app.state::<AppState>().config().mic_muted;
        if let Err(e) = tray.mute.set_checked(muted) {
            log::warn!("tray sync: {e}");
        }
    }
}

pub fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}
