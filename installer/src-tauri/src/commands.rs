//! Tauri commands and progress reporting for the setup window.

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};

use castlight_install::{
    install_with, installed_app_path_with, installed_version_with, uninstall_with, Env,
    InstallOptions, Step, APP_EXE_NAME,
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::{
    log, version, version::InstallKind, webview2_loader_payload, LaunchMode, SetupEnv, PAYLOAD,
    VERSION,
};

/// Everything the window needs to know at startup.
#[derive(Debug, Clone, Serialize)]
pub struct Info {
    /// `install`, `update` or `uninstall`.
    pub mode: &'static str,
    /// Version of this setup executable.
    pub version: &'static str,
    /// Version of the currently installed app, if any.
    pub installed_version: Option<String>,
    /// `fresh`, `update`, `reinstall` or `downgrade`: how the installed
    /// version compares with this setup's.
    pub install_kind: InstallKind,
    /// Size of the embedded application payload in bytes.
    pub payload_size: usize,
    /// True when the payload is empty (a development build).
    pub dev_build: bool,
    /// True when `castlight-app.exe` is running.
    pub app_running: bool,
}

/// Progress event payload.
#[derive(Debug, Clone, Serialize)]
pub struct Progress {
    pub step: &'static str,
    pub percent: u8,
}

/// Choices sent by the install screen.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct InstallOptionsDto {
    pub start_with_windows: bool,
    pub desktop_shortcut: bool,
}

/// State shared by the setup commands.
pub struct SetupState {
    mode: LaunchMode,
    env: Mutex<Box<dyn Env + Send>>,
    cleanup_dir: Option<PathBuf>,
}

impl SetupState {
    fn env(&self) -> MutexGuard<'_, Box<dyn Env + Send>> {
        self.env.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Deletes the temporary uninstaller directory once this process is gone.
    ///
    /// The window may stay open after uninstalling, so the engine cannot
    /// schedule this at the end of the uninstall steps; it has to happen on
    /// exit. Quiet uninstalls exit immediately and let the engine do it.
    fn schedule_cleanup(&self) {
        let Some(dir) = self.cleanup_dir.as_ref() else {
            return;
        };
        let mut guard = self.env();
        if let Err(error) = guard.processes().schedule_dir_delete(dir) {
            eprintln!(
                "castlight-setup: could not schedule deletion of {}: {error}",
                dir.display()
            );
        }
    }
}

/// Returns the mode, versions and payload information.
#[tauri::command]
pub fn get_info(state: State<'_, SetupState>) -> Info {
    let mut guard = state.env();
    let env: &mut dyn Env = &mut **guard;
    let installed_version = installed_version_with(env);
    Info {
        mode: state.mode.as_str(),
        version: VERSION,
        install_kind: version::install_kind(installed_version.as_deref(), VERSION),
        installed_version,
        payload_size: PAYLOAD.len(),
        dev_build: PAYLOAD.is_empty(),
        app_running: env.processes().is_running(APP_EXE_NAME).unwrap_or(false),
    }
}

/// Installs the embedded payload, emitting a `progress` event per step.
///
/// Async so the work runs off the webview thread and the progress events are
/// painted while the engine copies files.
#[tauri::command]
pub async fn install(
    app: AppHandle,
    state: State<'_, SetupState>,
    opts: InstallOptionsDto,
) -> Result<(), String> {
    if PAYLOAD.is_empty() {
        return Err("This is a development build without an application payload.".to_owned());
    }

    let mut guard = state.env();
    let env: &mut dyn Env = &mut **guard;
    let options = InstallOptions {
        start_with_windows: opts.start_with_windows,
        desktop_shortcut: opts.desktop_shortcut,
    };
    install_with(
        env,
        PAYLOAD,
        webview2_loader_payload(),
        VERSION,
        &options,
        progress_to(&app, false),
    )
    .map_err(|e| e.to_string())?;
    log("install finished");
    Ok(())
}

/// Uninstalls Castlight, emitting the same `progress` events as `install`.
#[tauri::command]
pub async fn uninstall(
    app: AppHandle,
    state: State<'_, SetupState>,
    remove_settings: bool,
) -> Result<(), String> {
    let mut guard = state.env();
    let env: &mut dyn Env = &mut **guard;
    // The window stays open on the "finished" screen, so leave the temp
    // uninstaller cleanup to the exit handler (see `schedule_cleanup`).
    uninstall_with(env, remove_settings, None, progress_to(&app, true))
        .map_err(|e| e.to_string())?;
    log("uninstall finished");
    Ok(())
}

/// Starts the installed app and closes the setup window.
#[tauri::command]
pub fn launch_app(app: AppHandle, state: State<'_, SetupState>) -> Result<(), String> {
    let mut guard = state.env();
    let env: &mut dyn Env = &mut **guard;
    let exe = installed_app_path_with(env);
    if !exe.is_file() {
        return Err(format!("Castlight is not installed at {}", exe.display()));
    }
    env.processes()
        .spawn_detached(&exe, &[])
        .map_err(|e| e.to_string())?;
    app.exit(0);
    Ok(())
}

/// Closes the setup window.
#[tauri::command]
pub fn quit(app: AppHandle) {
    app.exit(0);
}

fn progress_to(app: &AppHandle, uninstall: bool) -> impl FnMut(Step) + '_ {
    move |step| {
        let _ = app.emit(
            "progress",
            Progress {
                step: step_label(step),
                percent: step_percent(step, uninstall),
            },
        );
    }
}

fn step_label(step: Step) -> &'static str {
    match step {
        Step::ClosingApp => "Closing Castlight",
        Step::RemovingOldInstall => "Removing the old version",
        Step::WritingApp => "Writing Castlight",
        Step::WritingUninstaller => "Writing the uninstaller",
        Step::UpdatingShortcuts => "Updating shortcuts",
        Step::UpdatingRegistry => "Updating the registry",
        Step::UpdatingAutostart => "Updating startup",
        Step::RemovingFiles => "Removing files",
        Step::RemovingSettings => "Removing settings",
        Step::SchedulingCleanup => "Cleaning up",
        Step::Done => "Done",
    }
}

fn step_percent(step: Step, uninstall: bool) -> u8 {
    let table: &[(Step, u8)] = if uninstall {
        &[
            (Step::ClosingApp, 10),
            (Step::UpdatingShortcuts, 25),
            (Step::UpdatingRegistry, 45),
            (Step::RemovingFiles, 70),
            (Step::RemovingSettings, 85),
            (Step::SchedulingCleanup, 95),
            (Step::Done, 100),
        ]
    } else {
        &[
            (Step::ClosingApp, 5),
            (Step::RemovingOldInstall, 10),
            (Step::WritingApp, 30),
            (Step::WritingUninstaller, 55),
            (Step::UpdatingShortcuts, 70),
            (Step::UpdatingRegistry, 85),
            (Step::UpdatingAutostart, 95),
            (Step::Done, 100),
        ]
    };
    table
        .iter()
        .find(|(candidate, _)| *candidate == step)
        .map(|(_, percent)| *percent)
        .unwrap_or(100)
}

/// Paints Windows' 1 px frameless-window border in the app's border colour.
///
/// This is only the thin DWM frame line around the rounded window. The thick
/// white band around it came from the non-client inset that an undecorated
/// window with a shadow reserves, which is why the window sets `shadow: false`.
#[cfg(windows)]
fn match_system_border(app: &tauri::AppHandle) {
    use std::ffi::c_void;

    use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_BORDER_COLOR};

    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    let Ok(hwnd) = window.hwnd() else {
        return;
    };
    // COLORREF is 0x00BBGGRR; this is #2a2e38, the app's line colour.
    let color: u32 = 0x0038_2e2a;
    // SAFETY: `hwnd` is the live window handle and `color` outlives the call.
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd.0,
            DWMWA_BORDER_COLOR as u32,
            &color as *const u32 as *const c_void,
            std::mem::size_of::<u32>() as u32,
        );
    }
}

/// Builds and runs the setup window.
pub fn run_ui(env: SetupEnv, mode: LaunchMode, cleanup_dir: Option<PathBuf>) -> tauri::Result<()> {
    let env: Box<dyn Env + Send> = Box::new(env);
    let app = tauri::Builder::default()
        .manage(SetupState {
            mode,
            env: Mutex::new(env),
            cleanup_dir,
        })
        .invoke_handler(tauri::generate_handler![
            get_info, install, uninstall, launch_app, quit
        ])
        .build(tauri::generate_context!())?;

    #[cfg(windows)]
    match_system_border(app.handle());

    app.run(|handle, event| {
        if let tauri::RunEvent::Exit = event {
            handle.state::<SetupState>().schedule_cleanup();
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_rises_and_finishes_at_100() {
        let install_steps = [
            Step::ClosingApp,
            Step::RemovingOldInstall,
            Step::WritingApp,
            Step::WritingUninstaller,
            Step::UpdatingShortcuts,
            Step::UpdatingRegistry,
            Step::UpdatingAutostart,
            Step::Done,
        ];
        let mut last = 0;
        for step in install_steps {
            let percent = step_percent(step, false);
            assert!(percent >= last);
            last = percent;
        }
        assert_eq!(last, 100);

        let uninstall_steps = [
            Step::ClosingApp,
            Step::UpdatingShortcuts,
            Step::UpdatingRegistry,
            Step::RemovingFiles,
            Step::RemovingSettings,
            Step::SchedulingCleanup,
            Step::Done,
        ];
        let mut last = 0;
        for step in uninstall_steps {
            let percent = step_percent(step, true);
            assert!(percent >= last);
            last = percent;
        }
        assert_eq!(last, 100);
    }
}
