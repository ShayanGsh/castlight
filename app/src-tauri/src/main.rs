// Prevents an additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod commands;
mod saver;
mod settings;
mod tray;
mod updated;
mod updater;
mod window;

use castlight_core::Driver;
use commands::{AppState, DeviceStatus};
use settings::Settings;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{Emitter, Manager};

/// Passed by the autostart entry: start in the tray instead of opening the window.
const MINIMIZED_ARG: &str = "--minimized";

/// Set by the tray's Quit entry. Destroying the window only sends the app back
/// to the tray, so this flag is the one thing allowed to end the process.
static QUIT_REQUESTED: AtomicBool = AtomicBool::new(false);

/// Ask the run loop to let the app exit. Call right before `app.exit`.
pub(crate) fn request_quit() {
    QUIT_REQUESTED.store(true, Ordering::SeqCst);
}

fn quit_requested() -> bool {
    QUIT_REQUESTED.load(Ordering::SeqCst)
}

fn main() {
    let app = tauri::Builder::default()
        // Registered first: a second launch hands its arguments to the running
        // instance and exits before it starts a driver or opens the window.
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            // An autostart launch while Castlight already runs must stay in the
            // tray. Any other second launch is the user asking for the window.
            if show_on_second_launch(&args) {
                window::show(app);
            }
        }))
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec![MINIMIZED_ARG]),
        ))
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let config_dir = app.path().app_config_dir()?;
            let loaded = Settings::load(&config_dir);
            let scene = loaded.settings.scene;
            app.manage(AppState::new(config_dir, loaded));

            let updater = updater::Updater::new();
            app.manage(updater.clone());

            // The driver reports from its own thread, so send updates through
            // the app handle: store them for `get_state` and push an event.
            // Emitting on the handle reaches every window, including one built
            // again after the old one was destroyed.
            let handle = app.handle().clone();
            match Driver::start(scene, move |status| {
                let status = DeviceStatus::from(status);
                if let Some(state) = handle.try_state::<AppState>() {
                    state.set_status(status.clone());
                }
                if let Err(e) = handle.emit("device-status", &status) {
                    eprintln!("driver: could not emit device-status: {e}");
                }
            }) {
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
            updater::spawn_scheduler(app.handle().clone());

            // Nothing is created from the config, so an autostart launch stays
            // windowless and only a normal launch opens the settings window.
            if !is_minimized_launch() {
                window::show(app.handle());
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_state,
            commands::set_lighting,
            commands::get_scene,
            commands::set_scene,
            updater::get_update_status,
            updater::check_for_updates,
            updater::install_update,
            updater::set_check_updates,
            updater::get_app_version,
            commands::get_updated_note,
            window::window_ready
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    app.run(|handle, event| match event {
        // Destroying the window leaves no windows behind, which normally ends
        // the app; it has to keep streaming in the tray instead. Only the
        // tray's Quit may let the exit through.
        tauri::RunEvent::ExitRequested { api, .. } => {
            if !quit_requested() {
                api.prevent_exit();
            }
        }
        tauri::RunEvent::Exit => {
            if let Some(state) = handle.try_state::<AppState>() {
                state.stop_driver();
                state.flush_settings();
            }
        }
        _ => {}
    });
}

fn is_minimized_launch() -> bool {
    std::env::args().any(|arg| arg == MINIMIZED_ARG)
}

/// A second launch opens the window unless it came from the autostart entry.
fn show_on_second_launch(args: &[String]) -> bool {
    !args.iter().any(|arg| arg == MINIMIZED_ARG)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_launch_from_autostart_stays_in_the_tray() {
        assert!(!show_on_second_launch(&[
            "castlight-app.exe".to_owned(),
            MINIMIZED_ARG.to_owned(),
        ]));
    }

    #[test]
    fn a_normal_second_launch_opens_the_window() {
        assert!(show_on_second_launch(&["castlight-app.exe".to_owned()]));
        assert!(show_on_second_launch(&[]));
    }
}
