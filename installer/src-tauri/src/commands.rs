//! Tauri commands and progress reporting for the setup window.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use castlight_install::{
    desktop_shortcut_exists_with, install_with, installed_app_path_with, installed_setup_path_with,
    installed_version_with, start_with_windows_enabled_with, Env, InstallOptions, Step,
    APP_EXE_NAME,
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
    /// Whether the installed app currently starts with Windows.
    pub start_with_windows: bool,
    /// Whether the installed app currently has a desktop shortcut.
    pub desktop_shortcut: bool,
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
    uninstalled: AtomicBool,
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
        let mut guard = self.env();
        let env: &mut dyn Env = &mut **guard;
        let dir = self.cleanup_dir.clone().or_else(|| {
            // A windowed in-place uninstall still has its own setup exe
            // locked. Only schedule the install folder when the uninstall
            // itself finished, so a failure stays retryable from Settings.
            if !self.uninstalled.load(Ordering::SeqCst) {
                return None;
            }
            let installed = installed_setup_path_with(env);
            let current = env.current_exe().ok()?;
            same_existing_file(&current, &installed)
                .then(|| installed.parent().map(Path::to_path_buf))
                .flatten()
        });
        let Some(dir) = dir else {
            return;
        };
        if let Err(error) = env.processes().schedule_dir_delete(&dir) {
            eprintln!(
                "castlight-setup: could not schedule deletion of {}: {error}",
                dir.display()
            );
        }
    }
}

fn same_existing_file(left: &Path, right: &Path) -> bool {
    match (left.canonicalize(), right.canonicalize()) {
        (Ok(left), Ok(right)) => left == right,
        _ => false,
    }
}

/// Returns the mode, versions and payload information.
#[tauri::command]
pub fn get_info(state: State<'_, SetupState>) -> Info {
    let mut guard = state.env();
    info_for(&mut **guard, state.mode)
}

fn info_for(env: &mut dyn Env, mode: LaunchMode) -> Info {
    let installed_version = installed_version_with(env);
    Info {
        mode: mode.as_str(),
        version: VERSION,
        install_kind: version::install_kind(installed_version.as_deref(), VERSION),
        installed_version,
        payload_size: PAYLOAD.len(),
        dev_build: PAYLOAD.is_empty(),
        app_running: env.processes().is_running(APP_EXE_NAME).unwrap_or(false),
        start_with_windows: start_with_windows_enabled_with(env),
        desktop_shortcut: desktop_shortcut_exists_with(env),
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
///
/// Goes through [`crate::run_uninstall`], the same call the headless
/// `--uninstall --quiet` mode uses, so both paths run the same engine steps on
/// the same [`Env`] (including the registry cleanup and its read-back).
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
    let result = crate::run_uninstall(env, remove_settings, None, progress_to(&app, true));
    if result.is_ok() {
        state.uninstalled.store(true, Ordering::SeqCst);
    }
    result.map_err(|e| e.to_string())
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
            (Step::RemovingFiles, 50),
            (Step::RemovingSettings, 65),
            (Step::UpdatingRegistry, 85),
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
            uninstalled: AtomicBool::new(false),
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
            Step::RemovingFiles,
            Step::RemovingSettings,
            Step::UpdatingRegistry,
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

    // -----------------------------------------------------------------------
    // The window's uninstall path
    // -----------------------------------------------------------------------

    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::{env as std_env, fs};

    use castlight_install::{
        install_with, installed_version_with, start_with_windows_enabled_with,
        uninstall_leftovers_with, Env, InstallOptions, RUN_KEY, RUN_VALUE, STARTUP_APPROVED_KEY,
        UNINSTALL_KEY,
    };

    use crate::test_env::TestEnv;

    /// Sandbox root for one test, removed when the test finishes.
    #[derive(Debug)]
    struct TestRoot(PathBuf);

    impl Drop for TestRoot {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    static NEXT_TEST: AtomicU64 = AtomicU64::new(0);

    fn test_root() -> TestRoot {
        let root = PathBuf::from(std_env!("CARGO_MANIFEST_DIR"))
            .join("../../target/castlight-setup-tests")
            .join(format!(
                "{}-{}",
                std::process::id(),
                NEXT_TEST.fetch_add(1, Ordering::Relaxed)
            ));
        let _ = fs::remove_dir_all(&root);
        TestRoot(root)
    }

    /// Drives the same function the window's `uninstall` command calls (not
    /// the `--quiet` path) and checks all three registry entries are gone.
    #[test]
    fn windowed_uninstall_removes_every_registry_entry() {
        let root = test_root();
        let mut env = TestEnv::new(root.0.clone()).unwrap();

        // An installed Castlight with autostart on, plus the Task Manager
        // override that Windows keeps next to the Run value.
        env.registry()
            .set_bytes(
                STARTUP_APPROVED_KEY,
                RUN_VALUE,
                &[0x02, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
            )
            .unwrap();
        install_with(
            &mut env,
            b"app-payload",
            None,
            "1.2.3",
            &InstallOptions {
                start_with_windows: true,
                desktop_shortcut: true,
            },
            |_| {},
        )
        .unwrap();

        assert!(env.registry().key_exists(UNINSTALL_KEY).unwrap());
        assert!(env
            .registry()
            .get_string(RUN_KEY, RUN_VALUE)
            .unwrap()
            .is_some());
        assert!(env
            .registry()
            .get_bytes(STARTUP_APPROVED_KEY, RUN_VALUE)
            .unwrap()
            .is_some());

        let mut steps = Vec::new();
        crate::run_uninstall(&mut env, false, None, |step| steps.push(step)).unwrap();

        assert!(steps.contains(&Step::UpdatingRegistry));
        assert_eq!(steps.last(), Some(&Step::Done));

        assert!(!env.registry().key_exists(UNINSTALL_KEY).unwrap());
        assert_eq!(env.registry().get_string(RUN_KEY, RUN_VALUE).unwrap(), None);
        assert_eq!(
            env.registry()
                .get_bytes(STARTUP_APPROVED_KEY, RUN_VALUE)
                .unwrap(),
            None
        );
        assert!(uninstall_leftovers_with(&mut env).unwrap().is_empty());
        assert_eq!(installed_version_with(&mut env), None);
        assert!(!start_with_windows_enabled_with(&mut env));

        // The same run leaves the deletions and the read-back in the log.
        let log = fs::read_to_string(env.temp_dir().join("castlight-setup.log")).unwrap();
        assert!(log.contains(&format!("deleted registry key {UNINSTALL_KEY}")));
        assert!(log.contains("registry cleanup verified"));
        assert!(log.contains("uninstall finished"));
    }

    #[test]
    fn info_reports_the_options_that_are_currently_installed() {
        let root = test_root();
        let mut env = TestEnv::new(root.0.clone()).unwrap();
        install_with(
            &mut env,
            b"app-payload",
            None,
            "1.2.3",
            &InstallOptions {
                start_with_windows: true,
                desktop_shortcut: true,
            },
            |_| {},
        )
        .unwrap();

        let info = info_for(&mut env, LaunchMode::Update);
        assert!(info.start_with_windows);
        assert!(info.desktop_shortcut);

        install_with(
            &mut env,
            b"app-payload",
            None,
            "1.2.4",
            &InstallOptions {
                start_with_windows: false,
                desktop_shortcut: false,
            },
            |_| {},
        )
        .unwrap();
        let info = info_for(&mut env, LaunchMode::Update);
        assert!(!info.start_with_windows);
        assert!(!info.desktop_shortcut);
    }
}
