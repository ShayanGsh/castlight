// Prevents an additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod saver;
mod settings;
mod tray;

use castlight_core::{Driver, Lighting};
use commands::{AppState, DeviceStatus};
use settings::Settings;
use tauri::{Emitter, Manager};

/// Passed by the autostart entry: start in the tray instead of opening the window.
const MINIMIZED_ARG: &str = "--minimized";

fn main() {
    let app = tauri::Builder::default()
        // Registered first: a second launch hands its arguments to the running
        // instance and exits before it starts a driver or opens the window.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            tray::show_main_window(app);
        }))
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec![MINIMIZED_ARG]),
        ))
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let config_dir = app.path().app_config_dir()?;
            let settings = Settings::load(&config_dir);
            app.manage(AppState::new(config_dir, settings));

            // The driver reports from its own thread, so send updates through
            // the app handle: store them for `get_state` and push an event.
            let handle = app.handle().clone();
            match Driver::start(
                Lighting::new(settings.top, settings.bottom),
                move |status| {
                    let status = DeviceStatus::from(status);
                    if let Some(state) = handle.try_state::<AppState>() {
                        state.set_status(status.clone());
                    }
                    if let Err(e) = handle.emit("device-status", &status) {
                        eprintln!("driver: could not emit device-status: {e}");
                    }
                },
            ) {
                Ok(driver) => app.state::<AppState>().attach_driver(driver),
                Err(e) => {
                    // Keep the window usable; the status line explains why.
                    eprintln!("driver: could not start: {e}");
                    app.state::<AppState>().set_status(DeviceStatus {
                        connected: false,
                        supported: false,
                        detail: e.to_string(),
                        model: None,
                        model_name: None,
                    });
                }
            }

            tray::init(app)?;

            // The window starts hidden so an autostart launch never flashes it.
            if !is_minimized_launch() {
                tray::show_main_window(app.handle());
            }

            Ok(())
        })
        .on_window_event(|window, event| {
            // Closing only hides the window: the app keeps running in the tray
            // and only the tray's Quit entry ends it.
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                if let Err(e) = window.hide() {
                    eprintln!("window: could not hide: {e}");
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_state,
            commands::set_lighting
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    app.run(|handle, event| {
        if let tauri::RunEvent::Exit = event {
            if let Some(state) = handle.try_state::<AppState>() {
                state.stop_driver();
                state.flush_settings();
            }
        }
    });
}

fn is_minimized_launch() -> bool {
    std::env::args().any(|arg| arg == MINIMIZED_ARG)
}
