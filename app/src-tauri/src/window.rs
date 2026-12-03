//! Lifecycle of the settings window.
//!
//! A hidden window still keeps its WebView2 processes (`msedgewebview2.exe`)
//! loaded, which costs far more than the rest of this app. So the window is
//! never hidden: it is destroyed when the user is done with it, and anything
//! that needs it again builds a fresh one.

use crate::commands::AppState;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::time::Duration;
use tauri::{
    AppHandle, Manager, Runtime, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent,
};

/// Label of the settings window, shared with `tauri.conf.json`.
pub const LABEL: &str = "main";

const TITLE: &str = "Castlight";
const WIDTH: f64 = 420.0;
const HEIGHT: f64 = 560.0;

/// The page calls `window_ready` once it has painted; this is the longest the
/// window stays hidden if the frontend never manages to.
const SHOW_FALLBACK: Duration = Duration::from_millis(1500);

/// Bring the window up: build it when it was destroyed, otherwise show it.
pub fn show<R: Runtime>(app: &AppHandle<R>) {
    if let Some(window) = app.get_webview_window(LABEL) {
        if let Err(e) = window.unminimize() {
            eprintln!("window: could not unminimize: {e}");
        }
        reveal(&window);
        return;
    }

    match build(app) {
        Ok(window) => {
            if let Err(e) = window.set_focus() {
                eprintln!("window: could not focus: {e}");
            }
        }
        Err(e) => eprintln!("window: could not create: {e}"),
    }
}

/// Destroy the window and with it the webview, so WebView2's processes exit.
pub fn destroy<R: Runtime>(app: &AppHandle<R>) {
    if let Some(window) = app.get_webview_window(LABEL) {
        if let Err(e) = window.destroy() {
            eprintln!("window: could not destroy: {e}");
        }
    }
}

/// Tray left click: show the window, or destroy it while it is on screen.
pub fn toggle<R: Runtime>(app: &AppHandle<R>) {
    let Some(window) = app.get_webview_window(LABEL) else {
        show(app);
        return;
    };
    let on_screen = window.is_visible().unwrap_or(false) && !window.is_minimized().unwrap_or(false);

    if on_screen {
        destroy(app);
    } else {
        show(app);
    }
}

/// Build the window as the `main` entry in `tauri.conf.json` describes it.
fn build<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<WebviewWindow<R>> {
    let builder = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("index.html".into()))
        .title(TITLE)
        .inner_size(WIDTH, HEIGHT)
        .resizable(false)
        .maximizable(false)
        .minimizable(true)
        .fullscreen(false)
        // A dark UI must not flash white while the webview loads its first
        // paint. `window_ready` (or the fallback) shows it.
        .visible(false);

    // A window built at runtime does not pick up the application icon from the
    // bundle, so without this its taskbar button shows the generic icon.
    let builder = match app.default_window_icon() {
        Some(icon) => builder.icon(icon.clone())?,
        None => builder,
    };

    let window = builder.build()?;

    // Preview frames are only useful while this window exists. The listener is
    // installed after the build and dropped with the window, so a tray-only app
    // does no per-frame work.
    //
    // Windows still honors some shortcuts for a fixed-size window (Win+Up,
    // fullscreen), so a resize that lands in either state is undone. The flag
    // suppresses the resize event the restore itself produces.
    let restoring = Arc::new(AtomicBool::new(false));
    let handle = app.clone();
    window.on_window_event(move |event| match event {
        WindowEvent::Destroyed => stop_preview(&handle),
        WindowEvent::Resized(_) => {
            if restoring.swap(true, Ordering::SeqCst) {
                return;
            }
            if let Some(window) = handle.get_webview_window(LABEL) {
                leave_oversized(&window);
            }
            restoring.store(false, Ordering::SeqCst);
        }
        _ => {}
    });
    start_preview(app);
    schedule_fallback(app.clone());

    Ok(window)
}

/// Show and focus a window, whichever path brought it up.
fn reveal<R: Runtime>(window: &WebviewWindow<R>) {
    if let Err(e) = window.show() {
        eprintln!("window: could not show: {e}");
    }
    if let Err(e) = window.set_focus() {
        eprintln!("window: could not focus: {e}");
    }
}

/// A frontend that fails to load must not leave the window invisible.
fn schedule_fallback<R: Runtime>(app: AppHandle<R>) {
    let spawned = std::thread::Builder::new()
        .name("castlight-window-show".into())
        .spawn(move || {
            std::thread::sleep(SHOW_FALLBACK);
            if let Some(window) = app.get_webview_window(LABEL) {
                if !window.is_visible().unwrap_or(false) {
                    reveal(&window);
                }
            }
        });
    if let Err(e) = spawned {
        eprintln!("window: could not schedule the show fallback: {e}");
    }
}

/// Called by the page after its first render, so the window appears with the
/// right scene and levels instead of empty controls.
#[tauri::command]
pub fn window_ready(window: WebviewWindow) {
    reveal(&window);
}

/// Undo a maximize or fullscreen state a fixed-size window must never keep.
fn leave_oversized<R: Runtime>(window: &WebviewWindow<R>) {
    if window.is_maximized().unwrap_or(false) {
        if let Err(e) = window.unmaximize() {
            eprintln!("window: could not unmaximize: {e}");
        }
    }
    if window.is_fullscreen().unwrap_or(false) {
        if let Err(e) = window.set_fullscreen(false) {
            eprintln!("window: could not leave fullscreen: {e}");
        }
    }
}

/// Let the driver's frames reach the freshly built window.
fn start_preview<R: Runtime>(app: &AppHandle<R>) {
    if let Some(state) = app.try_state::<AppState>() {
        state.set_preview(Some(app.clone()));
    }
}

/// Drop the frame listener; called when the window is gone.
fn stop_preview<R: Runtime>(app: &AppHandle<R>) {
    if let Some(state) = app.try_state::<AppState>() {
        state.set_preview::<R>(None);
    }
}
