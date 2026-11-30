//! Voice Studio application backend: owns the audio engine's lifecycle, persists settings,
//! and bridges the React UI to the engine. The engine itself knows nothing about Tauri.

mod commands;
mod config;
mod hotkeys;
mod soundboard;
mod state;
mod tray;

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use audio_engine::{Engine, list_output_devices};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, RunEvent, WindowEvent};

use crate::config::AppConfig;
use crate::state::{AppState, StatusDto, engine_config};

const TICK: Duration = Duration::from_millis(33);
const SAVE_DEBOUNCE: Duration = Duration::from_millis(500);

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct TickDto {
    input_peak: f32,
    output_peak: f32,
    playing: Vec<u32>,
    status: StatusDto,
}

pub fn run() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            tray::show_main(app)
        }))
        .plugin(
            tauri_plugin_log::Builder::new()
                .level(log::LevelFilter::Info)
                .targets([
                    tauri_plugin_log::Target::new(tauri_plugin_log::TargetKind::Stdout),
                    tauri_plugin_log::Target::new(tauri_plugin_log::TargetKind::LogDir {
                        file_name: None,
                    }),
                ])
                .build(),
        )
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--minimized"]),
        ))
        .setup(|app| {
            setup(app.handle())?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event
                && window
                    .app_handle()
                    .state::<AppState>()
                    .config()
                    .minimize_to_tray
            {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_snapshot,
            commands::refresh_devices,
            commands::set_devices,
            commands::set_gain,
            commands::set_muted,
            commands::set_effect,
            commands::apply_preset,
            commands::save_preset,
            commands::delete_preset,
            commands::import_sounds,
            commands::update_sound,
            commands::delete_sound,
            commands::play_sound,
            commands::stop_sound,
            commands::stop_all,
            commands::set_stop_all_hotkey,
            commands::set_app_settings,
            commands::restart_engine,
        ])
        .build(tauri::generate_context!())
        .expect("failed to build Voice Studio");

    app.run(|app, event| {
        if let RunEvent::Exit = event {
            // Persist anything not yet flushed by the debounced saver.
            app.state::<AppState>().save_now();
        }
    });
}

fn setup(app: &AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    let config_path = app.path().app_config_dir()?.join("config.json");
    let sounds_dir = app.path().app_data_dir()?.join("sounds");
    let mut cfg = AppConfig::load(&config_path);
    if !cfg.initialized || cfg.output_device.is_none() {
        first_run_defaults(&mut cfg);
    }

    let mut engine = Engine::new(engine_config(&cfg));
    engine.set_mic_gain(cfg.mic_gain);
    engine.set_mic_muted(cfg.mic_muted);
    engine.set_sounds_gain(cfg.sounds_gain);
    engine.set_sounds_muted(cfg.sounds_muted);
    engine.set_master_gain(cfg.master_gain);
    engine.set_effects(cfg.effects.clone());
    log::info!("engine status at startup: {:?}", engine.status());

    app.manage(AppState {
        engine: Mutex::new(engine),
        config: Mutex::new(cfg),
        cache: Mutex::default(),
        dirty: AtomicBool::new(true),
        config_path,
        sounds_dir,
    });

    hotkeys::register_all(app);
    tray::create(app)?;

    let warm = app.clone();
    std::thread::spawn(move || soundboard::warm_cache(&warm.state::<AppState>()));
    let ticker = app.clone();
    std::thread::Builder::new()
        .name("engine-tick".into())
        .spawn(move || tick_loop(ticker))?;

    if !std::env::args().any(|a| a == "--minimized")
        && let Some(w) = app.get_webview_window("main")
    {
        w.show()?;
    }
    Ok(())
}

/// First launch: route to VB-CABLE automatically if it's installed.
/// Picks VB-CABLE as the output when none is set, e.g. after the cable is installed later.
fn first_run_defaults(cfg: &mut AppConfig) {
    match list_output_devices() {
        Ok(outputs) => {
            cfg.output_device = outputs
                .into_iter()
                .find(|d| d.name.contains(commands::VIRTUAL_CABLE_HINT))
                .map(|d| d.id);
        }
        Err(e) => log::error!("device enumeration failed: {e}"),
    }
    cfg.initialized = true;
}

/// Control loop: engine housekeeping (device recovery, freeing buffers), UI meters, and
/// debounced config saves. Runs independently of the UI thread.
fn tick_loop(app: AppHandle) {
    let state = app.state::<AppState>();
    let mut last_save = Instant::now();
    loop {
        std::thread::sleep(TICK);
        let dto = {
            let mut engine = state.engine();
            engine.tick();
            let meters = engine.meters();
            TickDto {
                input_peak: meters.input_peak,
                output_peak: meters.output_peak,
                playing: engine.playing(),
                status: (&engine.status()).into(),
            }
        };
        // A hidden window still receives events; cheap at 30 Hz.
        if let Err(e) = app.emit("engine-tick", dto) {
            log::warn!("emit engine-tick: {e}");
        }
        if last_save.elapsed() >= SAVE_DEBOUNCE && state.dirty.swap(false, Ordering::Relaxed) {
            state.save_now();
            last_save = Instant::now();
        }
    }
}
