// Prevents an additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod args;
mod commands;
mod test_env;
mod version;

use std::ffi::OsString;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};

use castlight_install::{
    desktop_shortcut_exists_with, install_with, installed_app_path_with, installed_setup_path_with,
    installed_version_with, relaunch_from_temp_for_uninstall_with, start_with_windows_enabled_with,
    uninstall_with, Env, InstallOptions, Processes, RealEnv, Registry, Shortcuts, Step,
    APP_EXE_NAME,
};

use args::{LaunchMode, ParsedArgs};
use version::{install_kind, InstallKind};

/// The application executable embedded by `build.rs`. Empty in development
/// builds, which makes the UI report a development build and disable Install.
pub(crate) const PAYLOAD: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/payload.exe"));
/// Optional WebView2 loader DLL embedded by `build.rs`. GNU-toolchain app
/// builds place it next to their executable; MSVC builds leave it empty.
pub(crate) const WEBVIEW2_LOADER: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/webview2-loader.dll"));
/// Version of the setup executable (and of the app it installs).
pub(crate) const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The embedded loader, or `None` for builds that do not need one.
pub(crate) fn webview2_loader_payload() -> Option<&'static [u8]> {
    (!WEBVIEW2_LOADER.is_empty()).then_some(WEBVIEW2_LOADER)
}

/// Real user environment, or the sandbox selected by
/// `CASTLIGHT_SETUP_TEST_ROOT`.
pub enum SetupEnv {
    Real(RealEnv),
    Test(test_env::TestEnv),
}

impl Env for SetupEnv {
    fn local_app_data(&self) -> &Path {
        match self {
            SetupEnv::Real(env) => env.local_app_data(),
            SetupEnv::Test(env) => env.local_app_data(),
        }
    }

    fn app_data(&self) -> &Path {
        match self {
            SetupEnv::Real(env) => env.app_data(),
            SetupEnv::Test(env) => env.app_data(),
        }
    }

    fn desktop(&self) -> &Path {
        match self {
            SetupEnv::Real(env) => env.desktop(),
            SetupEnv::Test(env) => env.desktop(),
        }
    }

    fn temp_dir(&self) -> &Path {
        match self {
            SetupEnv::Real(env) => env.temp_dir(),
            SetupEnv::Test(env) => env.temp_dir(),
        }
    }

    fn current_exe(&self) -> castlight_install::Result<PathBuf> {
        match self {
            SetupEnv::Real(env) => env.current_exe(),
            SetupEnv::Test(env) => env.current_exe(),
        }
    }

    fn registry(&mut self) -> &mut dyn Registry {
        match self {
            SetupEnv::Real(env) => env.registry(),
            SetupEnv::Test(env) => env.registry(),
        }
    }

    fn shortcuts(&mut self) -> &mut dyn Shortcuts {
        match self {
            SetupEnv::Real(env) => env.shortcuts(),
            SetupEnv::Test(env) => env.shortcuts(),
        }
    }

    fn processes(&mut self) -> &mut dyn Processes {
        match self {
            SetupEnv::Real(env) => env.processes(),
            SetupEnv::Test(env) => env.processes(),
        }
    }
}

fn main() {
    let mut parsed = args::parse(std::env::args_os().skip(1));
    let test_root = std::env::var_os("CASTLIGHT_SETUP_TEST_ROOT").map(PathBuf::from);

    let mut env = match build_env(test_root.as_deref()) {
        Ok(env) => env,
        Err(error) => {
            log(&format!("could not prepare the environment: {error}"));
            if !parsed.quiet {
                show_error(&format!(
                    "Castlight Setup could not prepare the environment.\n\n{error}"
                ));
            }
            std::process::exit(1);
        }
    };

    // The copy installed under Programs is the uninstaller. Running from
    // there cannot delete itself, so hand the job to a temporary copy (the
    // engine's `--cleanup-dir` relaunch). When that copy cannot start, fall
    // back to uninstalling in place and schedule the install folder for
    // deletion after this process exits.
    if parsed.mode == LaunchMode::Uninstall {
        if let Ok(current) = env.current_exe() {
            if same_existing_file(&current, &installed_setup_path_with(&env)) {
                log(
                    "running from the install folder; relaunching the uninstaller from a temp copy",
                );
                let original_args: Vec<OsString> = std::env::args_os().skip(1).collect();
                match relaunch_from_temp_for_uninstall_with(&mut env, &original_args) {
                    Ok(()) => {
                        log("the temporary uninstaller is running; exiting");
                        std::process::exit(0);
                    }
                    Err(error) => {
                        log(&format!(
                            "could not relaunch from a temp copy, uninstalling in place: {error}"
                        ));
                        // The engine notices it is running from the install
                        // folder and schedules that folder after this process
                        // exits, once the registry is clean.
                    }
                }
            }
        }
    }

    if parsed.quiet {
        let code = run_quiet(&mut env, &parsed);
        log(&format!("quiet mode finished with exit code {code}"));
        std::process::exit(code);
    }

    check_webview2();
    if let Err(error) = commands::run_ui(env, parsed.mode, parsed.cleanup_dir.take()) {
        log(&format!("could not start the setup window: {error}"));
        show_error(&format!(
            "Castlight Setup could not start its window.\n\n{error}"
        ));
        std::process::exit(1);
    }
}

fn build_env(test_root: Option<&Path>) -> Result<SetupEnv, String> {
    match test_root {
        Some(root) => {
            let env = test_env::TestEnv::new(root.to_path_buf()).map_err(|e| e.to_string())?;
            log(&format!("using test environment at {}", root.display()));
            Ok(SetupEnv::Test(env))
        }
        None => {
            log("using the real user environment");
            RealEnv::new()
                .map(SetupEnv::Real)
                .map_err(|e| e.to_string())
        }
    }
}

fn run_quiet(env: &mut dyn Env, parsed: &ParsedArgs) -> i32 {
    log(&format!("quiet mode: {:?}", parsed.mode));
    let result = match parsed.mode {
        LaunchMode::Uninstall => run_uninstall(env, false, parsed.cleanup_dir.as_deref(), |_| {})
            .map_err(|e| QuietFailure::Failed(e.to_string())),
        LaunchMode::Update => update_quiet(env, parsed.relaunch),
        LaunchMode::Install => install_quiet(env).map_err(QuietFailure::Failed),
    };
    match result {
        Ok(()) => 0,
        Err(QuietFailure::Failed(error)) => {
            log(&format!("failed: {error}"));
            1
        }
        Err(QuietFailure::Refused(reason)) => {
            log(&format!("refused: {reason}"));
            2
        }
    }
}

/// The one uninstall entry point, used by the headless `--quiet` mode and by
/// the window's `uninstall` command.
///
/// Both paths therefore run the same engine call on the same [`Env`], and both
/// leave the same trace: the engine logs every registry deletion and reads the
/// entries back, and a failure is logged here before it is returned, so the
/// error screen and `%TEMP%\castlight-setup.log` always agree.
///
/// `cleanup_dir` is the temporary uninstaller folder. It is `None` from the
/// window, which stays open after uninstalling and schedules the deletion when
/// it exits instead.
pub(crate) fn run_uninstall(
    env: &mut dyn Env,
    remove_settings: bool,
    cleanup_dir: Option<&Path>,
    progress: impl FnMut(Step),
) -> castlight_install::Result<()> {
    log(&format!(
        "uninstall: remove_settings={remove_settings}, cleanup_dir={}",
        cleanup_dir.map_or("none".to_owned(), |dir| dir.display().to_string())
    ));
    match uninstall_with(env, remove_settings, cleanup_dir, progress) {
        Ok(()) => {
            log("uninstall finished");
            Ok(())
        }
        Err(error) => {
            log(&format!("uninstall failed: {error}"));
            Err(error)
        }
    }
}

/// Why a headless run did not do its job.
enum QuietFailure {
    /// The run was attempted and broke (exit code 1).
    Failed(String),
    /// The run was deliberately not started because it would go backwards
    /// (exit code 2). Nothing on the machine was touched.
    Refused(String),
}

fn install_quiet(env: &mut dyn Env) -> Result<(), String> {
    if PAYLOAD.is_empty() {
        return Err("this build has no application payload".to_owned());
    }
    install_with(
        env,
        PAYLOAD,
        webview2_loader_payload(),
        VERSION,
        &InstallOptions::default(),
        |_| {},
    )
    .map_err(|e| e.to_string())?;
    log("installed with default options");
    Ok(())
}

fn update_quiet(env: &mut dyn Env, relaunch: bool) -> Result<(), QuietFailure> {
    if PAYLOAD.is_empty() {
        return Err(QuietFailure::Failed(
            "this build has no application payload".to_owned(),
        ));
    }

    // The auto-updater runs this in the background, so it must never replace a
    // newer install with this older setup: report and stop before touching
    // anything.
    let installed = installed_version_with(env);
    let kind = install_kind(installed.as_deref(), VERSION);
    if kind == InstallKind::Downgrade {
        return Err(QuietFailure::Refused(format!(
            "Castlight {} is installed, which is newer than this setup ({VERSION}); \
             refusing to downgrade",
            installed.as_deref().unwrap_or("(unknown)")
        )));
    }
    log(&format!(
        "installed version {} -> {VERSION} ({kind:?})",
        installed.as_deref().unwrap_or("none")
    ));

    let options = InstallOptions {
        start_with_windows: start_with_windows_enabled_with(env),
        desktop_shortcut: desktop_shortcut_exists_with(env),
    };
    let was_running = env.processes().is_running(APP_EXE_NAME).unwrap_or(false);
    log(&format!(
        "update options: start_with_windows={}, desktop_shortcut={}, app_running={was_running}",
        options.start_with_windows, options.desktop_shortcut
    ));

    let installed = install_with(
        env,
        PAYLOAD,
        webview2_loader_payload(),
        VERSION,
        &options,
        |_| {},
    );

    if let Err(error) = installed {
        return Err(recover_after_failed_update(
            env,
            was_running,
            relaunch,
            error.to_string(),
        ));
    }

    if was_running || relaunch {
        restart_app(env, relaunch).map_err(QuietFailure::Failed)?;
    }
    Ok(())
}

/// Turns a failed install into the reported error, after trying to bring the
/// app back when the old copy was already stopped.
fn recover_after_failed_update(
    env: &mut dyn Env,
    was_running: bool,
    relaunch: bool,
    error: String,
) -> QuietFailure {
    if was_running || relaunch {
        log("update failed after the app was stopped; starting the installed app");
        if let Err(restart) = restart_app(env, relaunch) {
            log(&format!("could not restart the installed app: {restart}"));
        }
    }
    QuietFailure::Failed(error)
}

/// Starts whatever application executable is installed after an update.
fn restart_app(env: &mut dyn Env, relaunch: bool) -> Result<(), String> {
    let app = installed_app_path_with(env);
    let args = restart_args(relaunch);
    let command = if args.is_empty() {
        app.display().to_string()
    } else {
        format!("{} {}", app.display(), args.join(" "))
    };
    log(&format!("restarting {command}"));
    env.processes()
        .spawn_detached(&app, args)
        .map_err(|e| e.to_string())
}

/// Arguments for the app started after a quiet update.
///
/// The updater always passes `--relaunch`, and updates are user-initiated, so
/// the window must come back. Only the autostart entry uses `--minimized`.
fn restart_args(relaunch: bool) -> &'static [&'static str] {
    if relaunch {
        &[]
    } else {
        &["--minimized"]
    }
}

fn same_existing_file(left: &Path, right: &Path) -> bool {
    match (left.canonicalize(), right.canonicalize()) {
        (Ok(left), Ok(right)) => left == right,
        _ => false,
    }
}

/// Logs to stderr and to a diagnostic file.
///
/// Sandboxed runs use `setup.log` in the test root; real runs use
/// `%TEMP%\castlight-setup.log`, so a failed background uninstall leaves a
/// trace even though no window was shown.
pub(crate) fn log(message: &str) {
    eprintln!("castlight-setup: {message}");
    let path = match std::env::var_os("CASTLIGHT_SETUP_TEST_ROOT") {
        Some(root) => {
            let root = PathBuf::from(root);
            let _ = std::fs::create_dir_all(&root);
            root.join("setup.log")
        }
        None => std::env::temp_dir().join("castlight-setup.log"),
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "{message}");
    }
}

fn check_webview2() {
    if tauri::webview_version().is_ok() {
        return;
    }
    show_error(
        "Castlight needs the Microsoft Edge WebView2 Runtime.\n\
         \n\
         It is built into Windows 11.\n\
         \n\
         Get it from https://go.microsoft.com/fwlink/p/?LinkId=2124703",
    );
    std::process::exit(1);
}

#[cfg(windows)]
fn show_error(message: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    let text = wide(message);
    let caption = wide("Castlight Setup");
    // SAFETY: both strings are null-terminated and live for the call.
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            caption.as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}

#[cfg(not(windows))]
fn show_error(message: &str) {
    eprintln!("castlight-setup: {message}");
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    use crate::test_env::TestEnv;

    struct TestRoot(PathBuf);

    impl Drop for TestRoot {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    static NEXT_TEST: AtomicU64 = AtomicU64::new(0);

    fn test_root() -> TestRoot {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/castlight-setup-main-tests")
            .join(format!(
                "{}-{}",
                std::process::id(),
                NEXT_TEST.fetch_add(1, Ordering::Relaxed)
            ));
        let _ = std::fs::remove_dir_all(&root);
        TestRoot(root)
    }

    #[test]
    fn relaunch_after_an_update_opens_the_window() {
        assert!(restart_args(true).is_empty());
    }

    #[test]
    fn a_plain_restart_stays_in_the_tray() {
        assert_eq!(restart_args(false), &["--minimized"]);
    }

    #[test]
    fn a_failed_quiet_update_restarts_the_installed_app_before_reporting() {
        let root = test_root();
        let mut env = TestEnv::new_recording(root.0.clone()).unwrap();
        let app = installed_app_path_with(&env);
        std::fs::create_dir_all(app.parent().unwrap()).unwrap();
        std::fs::write(&app, b"installed app").unwrap();

        let failure = recover_after_failed_update(
            &mut env,
            true,
            true,
            "simulated install failure".to_owned(),
        );

        match failure {
            QuietFailure::Failed(message) => {
                assert_eq!(message, "simulated install failure");
            }
            QuietFailure::Refused(message) => panic!("unexpected refusal: {message}"),
        }
        assert_eq!(env.spawned(), vec![(app, Vec::<String>::new())]);
    }

    #[test]
    fn a_failed_update_does_not_restart_an_app_nobody_owned() {
        let root = test_root();
        let mut env = TestEnv::new_recording(root.0.clone()).unwrap();

        let _ = recover_after_failed_update(
            &mut env,
            false,
            false,
            "simulated install failure".to_owned(),
        );

        assert!(env.spawned().is_empty());
    }
}
