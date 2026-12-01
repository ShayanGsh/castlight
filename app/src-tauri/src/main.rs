// Prevents an additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod settings;

use castlight_core::{Driver, Lighting};
use commands::{AppState, DeviceStatus};
use settings::Settings;
use tauri::{Emitter, Manager};

fn main() {
    let app = tauri::Builder::default()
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
                        detail: e.to_string(),
                    });
                }
            }

            Ok(())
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
            }
        }
    });
}
