//! Tray icon, its menu and the window helpers it drives.
//!
//! The app lives in the tray: the window is created when it is wanted and
//! destroyed when it is closed, so no webview is kept around in the background.

use crate::commands::AppState;
use crate::window;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{App, AppHandle, Manager, Runtime};
use tauri_plugin_autostart::ManagerExt;

const TRAY_ID: &str = "castlight";
const OPEN_ID: &str = "open";
const LIGHTS_OFF_ID: &str = "lights-off";
const AUTOSTART_ID: &str = "autostart";
const QUIT_ID: &str = "quit";

/// Create the tray icon and menu. Call once from `setup`.
pub fn init(app: &App) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, OPEN_ID, "Open Castlight", true, None::<&str>)?;
    let lights_off =
        CheckMenuItem::with_id(app, LIGHTS_OFF_ID, "Lights off", true, false, None::<&str>)?;
    let autostart = CheckMenuItem::with_id(
        app,
        AUTOSTART_ID,
        "Start with Windows",
        true,
        autostart_enabled(app.handle()),
        None::<&str>,
    )?;
    let quit = MenuItem::with_id(app, QUIT_ID, "Quit", true, None::<&str>)?;

    let menu = Menu::with_items(
        app,
        &[
            &open,
            &lights_off,
            &PredefinedMenuItem::separator(app)?,
            &autostart,
            &PredefinedMenuItem::separator(app)?,
            &quit,
        ],
    )?;

    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip("Castlight")
        .menu(&menu)
        // Left click toggles the window, so the menu opens on right click only.
        .show_menu_on_left_click(false)
        .on_menu_event(move |app, event| match event.id().as_ref() {
            OPEN_ID => window::show(app),
            LIGHTS_OFF_ID => toggle_lights(app, &lights_off),
            AUTOSTART_ID => toggle_autostart(app, &autostart),
            QUIT_ID => {
                crate::request_quit();
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                window::toggle(tray.app_handle());
            }
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }

    builder.build(app)?;
    Ok(())
}

fn toggle_lights<R: Runtime>(app: &AppHandle<R>, item: &CheckMenuItem<R>) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let off = !state.lights_off();
    state.set_lights_off(off);
    if let Err(e) = item.set_checked(off) {
        eprintln!("tray: could not update menu: {e}");
    }
}

fn toggle_autostart<R: Runtime>(app: &AppHandle<R>, item: &CheckMenuItem<R>) {
    let manager = app.autolaunch();
    let enabled = manager.is_enabled().unwrap_or_else(|e| {
        eprintln!("autostart: could not read state: {e}");
        false
    });

    let result = if enabled {
        manager.disable()
    } else {
        manager.enable()
    };
    if let Err(e) = result {
        eprintln!("autostart: could not change state: {e}");
    }

    // Mirror what the system reports, not what we asked for.
    let enabled = manager.is_enabled().unwrap_or(enabled);
    if let Err(e) = item.set_checked(enabled) {
        eprintln!("tray: could not update menu: {e}");
    }
}

fn autostart_enabled<R: Runtime>(app: &AppHandle<R>) -> bool {
    app.autolaunch().is_enabled().unwrap_or_else(|e| {
        eprintln!("autostart: could not read state: {e}");
        false
    })
}
