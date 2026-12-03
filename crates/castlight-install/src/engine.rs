//! Install/uninstall steps and their filesystem/registry layout.

use std::ffi::{OsStr, OsString};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::env::{Env, SpawnOutcome};
use crate::{Error, RealEnv, Result};

/// File name of the installed application executable.
pub const APP_EXE_NAME: &str = "castlight-app.exe";
/// File name of the WebView2 loader DLL that GNU-toolchain builds need next to
/// the application executable.
pub const WEBVIEW2_LOADER_NAME: &str = "WebView2Loader.dll";
const SETUP_EXE: &str = "castlight-setup.exe";
const MINIMIZED_ARG: &str = "--minimized";
/// Name prefix of the setup's own temporary uninstall folder.
const UNINSTALL_TEMP_PREFIX: &str = "Castlight-Uninstall-";
/// How long the old NSIS uninstaller may take before the install continues.
const OLD_UNINSTALL_TIMEOUT: Duration = Duration::from_secs(60);

/// Argument that puts the setup app in uninstall mode.
pub const UNINSTALL_ARG: &str = "--uninstall";
/// Argument that suppresses the uninstaller's prompts.
pub const QUIET_ARG: &str = "--quiet";
/// Argument naming the temporary directory the uninstaller must delete last.
pub const CLEANUP_DIR_ARG: &str = "--cleanup-dir";
/// How long the relaunched uninstaller must stay alive to count as started.
const RELAUNCH_STARTUP_GRACE: Duration = Duration::from_secs(2);
/// Diagnostic log written to the environment's temp folder.
const LOG_FILE: &str = "castlight-setup.log";

/// The `Run` key written by `tauri-plugin-autostart` / `auto-launch`.
pub const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// Name of the autostart value the app and this setup both use.
pub const RUN_VALUE: &str = "Castlight";
/// The Task Manager override that belongs to the autostart value.
pub const STARTUP_APPROVED_KEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
/// `auto-launch` writes these bytes when the startup entry is enabled.
pub(crate) const STARTUP_APPROVED_ENABLED: [u8; 12] = [0x02, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
/// The per-user "Apps & features" entry for Castlight.
pub const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Castlight";

const DISPLAY_NAME: &str = "Castlight";
const PUBLISHER: &str = "Castlight contributors";
const SETTINGS_DIR: &str = "io.github.castlight";

/// Progress steps reported by [`crate::install`] and [`crate::uninstall`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Step {
    /// Closing a running `castlight-app.exe`.
    ClosingApp,
    /// Running the uninstaller of the old NSIS install.
    RemovingOldInstall,
    /// Writing the application executable.
    WritingApp,
    /// Copying the setup executable that doubles as the uninstaller.
    WritingUninstaller,
    /// Creating or removing Start menu and desktop shortcuts.
    UpdatingShortcuts,
    /// Writing or removing uninstall registry entries.
    UpdatingRegistry,
    /// Writing or removing the autostart entry.
    UpdatingAutostart,
    /// Removing installed files.
    RemovingFiles,
    /// Removing the user's settings directory.
    RemovingSettings,
    /// Scheduling removal of the temporary uninstall directory.
    SchedulingCleanup,
    /// Finished.
    Done,
}

/// Choices made in the setup UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct InstallOptions {
    /// Register Castlight to start with Windows.
    ///
    /// This writes the same `Run` value that the app's tray toggle uses.
    pub start_with_windows: bool,
    /// Create a desktop shortcut. When `false`, an existing desktop shortcut is
    /// removed.
    pub desktop_shortcut: bool,
}

/// Locations written by a successful install.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallInfo {
    /// Version that was installed.
    pub version: String,
    /// `%LOCALAPPDATA%\Programs\Castlight`.
    pub install_dir: PathBuf,
    /// Installed application executable.
    pub app_exe: PathBuf,
    /// Installed copy of the setup executable (the uninstaller).
    pub setup_exe: PathBuf,
}

/// Installs `payload_exe` for the current user.
///
/// `webview2_loader` is the optional `WebView2Loader.dll` that GNU-toolchain
/// builds place next to the application executable. See [`install_with`] for
/// the injectable-environment variant.
pub fn install(
    payload_exe: &[u8],
    webview2_loader: Option<&[u8]>,
    version: &str,
    opts: &InstallOptions,
    progress: impl FnMut(Step),
) -> Result<InstallInfo> {
    let mut env = RealEnv::new()?;
    install_with(
        &mut env,
        payload_exe,
        webview2_loader,
        version,
        opts,
        progress,
    )
}

/// Installs `payload_exe` using the supplied environment.
///
/// `webview2_loader` is written next to the application executable when
/// present; when it is absent, a stale copy from an earlier install is removed.
///
/// The sequence is:
/// 1. close any running `castlight-app.exe`;
/// 2. run the old NSIS uninstaller in place, if present, and remove its
///    leftovers;
/// 3. write the application payload (and optional loader) atomically;
/// 4. copy the running setup executable into the install directory;
/// 5. create/update shortcuts;
/// 6. write the uninstall registry entry;
/// 7. write or remove the autostart value;
/// 8. read the registry entries back.
pub fn install_with(
    env: &mut dyn Env,
    payload_exe: &[u8],
    webview2_loader: Option<&[u8]>,
    version: &str,
    opts: &InstallOptions,
    mut progress: impl FnMut(Step),
) -> Result<InstallInfo> {
    progress(Step::ClosingApp);
    match env
        .processes()
        .terminate_by_name(APP_EXE_NAME, Duration::from_secs(5))
    {
        Ok(true) => {}
        Ok(false) => eprintln!("castlight-install: {APP_EXE_NAME} is still running"),
        Err(e) => eprintln!("castlight-install: could not close {APP_EXE_NAME}: {e}"),
    }

    progress(Step::RemovingOldInstall);
    remove_old_nsis_install(env);

    progress(Step::WritingApp);
    let dir = install_dir(env);
    fs::create_dir_all(&dir)?;
    let app = app_exe(env);
    write_atomic(&app, payload_exe)?;
    let loader = webview2_loader_path(env);
    match webview2_loader {
        Some(bytes) => write_atomic(&loader, bytes)?,
        None => remove_file_if_exists(&loader)?,
    }

    progress(Step::WritingUninstaller);
    let setup = setup_exe(env);
    let source = env.current_exe()?;
    // An update can be started from the installed copy of the setup itself;
    // copying a file over itself would fail halfway through the install.
    if !same_existing_file(&source, &setup) {
        copy_atomic(&source, &setup)?;
    }

    progress(Step::UpdatingShortcuts);
    let menu_link = start_menu_link(env);
    create_parent_dir(&menu_link)?;
    env.shortcuts().create(&menu_link, &app, "", &dir)?;

    let desktop_link = desktop_link(env);
    if opts.desktop_shortcut {
        create_parent_dir(&desktop_link)?;
        env.shortcuts().create(&desktop_link, &app, "", &dir)?;
    } else {
        remove_file_if_exists(&desktop_link)?;
    }

    progress(Step::UpdatingRegistry);
    let estimated_size_kb = payload_exe.len().div_ceil(1024).min(u32::MAX as usize) as u32;
    {
        let registry = env.registry();
        registry.set_string(UNINSTALL_KEY, "DisplayName", DISPLAY_NAME)?;
        registry.set_string(UNINSTALL_KEY, "DisplayVersion", version)?;
        registry.set_string(UNINSTALL_KEY, "Publisher", PUBLISHER)?;
        registry.set_string(UNINSTALL_KEY, "DisplayIcon", &app.display().to_string())?;
        registry.set_string(UNINSTALL_KEY, "InstallLocation", &dir.display().to_string())?;
        registry.set_string(
            UNINSTALL_KEY,
            "UninstallString",
            &format!("\"{}\" {UNINSTALL_ARG}", setup.display()),
        )?;
        registry.set_string(
            UNINSTALL_KEY,
            "QuietUninstallString",
            &format!("\"{}\" {UNINSTALL_ARG} {QUIET_ARG}", setup.display()),
        )?;
        registry.set_u32(UNINSTALL_KEY, "NoModify", 1)?;
        registry.set_u32(UNINSTALL_KEY, "NoRepair", 1)?;
        registry.set_u32(UNINSTALL_KEY, "EstimatedSize", estimated_size_kb)?;
    }

    progress(Step::UpdatingAutostart);
    if opts.start_with_windows {
        let command = autostart_command(&app);
        let registry = env.registry();
        registry.set_string(RUN_KEY, RUN_VALUE, &command)?;
        // The plugin only touches the Task Manager override when the key
        // already exists; do the same. A value the user disabled in Task
        // Manager must stay disabled across an update.
        if registry.key_exists(STARTUP_APPROVED_KEY)? {
            let disabled = registry
                .get_bytes(STARTUP_APPROVED_KEY, RUN_VALUE)?
                .is_some_and(|value| startup_approved_disabled(&value));
            if !disabled {
                registry.set_bytes(STARTUP_APPROVED_KEY, RUN_VALUE, &STARTUP_APPROVED_ENABLED)?;
            }
        }
    } else {
        env.registry().delete_value(RUN_KEY, RUN_VALUE)?;
    }

    // A hidden copy of the old NSIS uninstaller could still be running and
    // delete what was just written. Read the entries back so a silent removal
    // fails the install instead of leaving an unregistered app.
    verify_registry(env, version, opts.start_with_windows)?;

    progress(Step::Done);
    Ok(InstallInfo {
        version: version.to_owned(),
        install_dir: dir,
        app_exe: app,
        setup_exe: setup,
    })
}

/// Runs the uninstaller of the old NSIS install in place so the call blocks
/// until it is finished, then removes what `_?=` leaves behind.
///
/// Run normally, an NSIS uninstaller copies itself to `%TEMP%`, starts the copy
/// and exits at once. That hidden copy would keep running and delete the
/// registry entries written by this install, so `_?=` is passed to keep the
/// uninstaller in its own directory and make the launcher wait for it.
fn remove_old_nsis_install(env: &mut dyn Env) {
    let uninstaller = old_nsis_uninstaller(env);
    if !uninstaller.is_file() {
        return;
    }
    let Some(dir) = uninstaller.parent().map(Path::to_path_buf) else {
        return;
    };

    let arguments = old_uninstaller_arguments(&dir);
    let args: Vec<&str> = arguments.iter().map(String::as_str).collect();
    match env
        .processes()
        .run_with_timeout(&uninstaller, &args, OLD_UNINSTALL_TIMEOUT)
    {
        Ok(true) => {}
        Ok(false) => eprintln!(
            "castlight-install: old uninstaller {} did not exit within {}s, continuing",
            uninstaller.display(),
            OLD_UNINSTALL_TIMEOUT.as_secs()
        ),
        Err(e) => eprintln!(
            "castlight-install: old uninstaller {} failed, continuing: {e}",
            uninstaller.display()
        ),
    }

    // `_?=` leaves the uninstaller and its folder behind. Remove them so
    // nothing from the old install can run later and undo this install.
    match fs::remove_file(&uninstaller) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => eprintln!(
            "castlight-install: could not remove {}: {e}",
            uninstaller.display()
        ),
    }
    match fs::remove_dir(&dir) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => eprintln!("castlight-install: could not remove {}: {e}", dir.display()),
    }
}

/// Arguments for running the old NSIS uninstaller in place.
///
/// NSIS requires `_?=<dir>` to be the last argument; the directory is passed
/// without quotes even when it contains spaces, because it is one argument.
pub(crate) fn old_uninstaller_arguments(dir: &Path) -> Vec<String> {
    vec!["/S".to_owned(), format!("_?={}", dir.display())]
}

/// Reads back the registry entries written by a successful install.
///
/// Returns an error when the uninstall entry or the autostart value is
/// missing, which happens when something else removed it after it was written.
fn verify_registry(env: &mut dyn Env, version: &str, start_with_windows: bool) -> Result<()> {
    let registry = env.registry();
    if registry.get_string(UNINSTALL_KEY, "DisplayName")?.is_none() {
        return Err(Error::Verification(format!(
            "uninstall entry {UNINSTALL_KEY} was removed after it was written"
        )));
    }
    if registry
        .get_string(UNINSTALL_KEY, "DisplayVersion")?
        .as_deref()
        != Some(version)
    {
        return Err(Error::Verification(format!(
            "uninstall entry {UNINSTALL_KEY} does not have version {version} after install"
        )));
    }
    if start_with_windows && registry.get_string(RUN_KEY, RUN_VALUE)?.is_none() {
        return Err(Error::Verification(format!(
            "autostart value {RUN_KEY}\\{RUN_VALUE} was removed after it was written"
        )));
    }
    Ok(())
}

/// Uninstalls Castlight for the current user.
///
/// `remove_settings` also deletes `%APPDATA%\io.github.castlight`.
/// If the process was started with `--cleanup-dir <dir>`, that directory is
/// deleted after the process exits.
pub fn uninstall(remove_settings: bool, progress: impl FnMut(Step)) -> Result<()> {
    let mut env = RealEnv::new()?;
    let cleanup = parse_cleanup_dir(std::env::args_os().skip(1));
    uninstall_with(&mut env, remove_settings, cleanup.as_deref(), progress)
}

/// Uninstalls Castlight using the supplied environment.
///
/// Removes the app and uninstaller files, shortcuts, the autostart value and
/// the uninstall registry entry. The settings directory is only removed when
/// `remove_settings` is true.
///
/// Every registry deletion is written to the setup log, and the entries are
/// read back before the uninstall reports success: a delete that returned
/// `Ok` without removing anything fails the uninstall instead of leaving an
/// entry behind that nothing will ever clean up again.
pub fn uninstall_with(
    env: &mut dyn Env,
    remove_settings: bool,
    cleanup_dir: Option<&Path>,
    mut progress: impl FnMut(Step),
) -> Result<()> {
    log_step(env, "uninstalling Castlight");
    progress(Step::ClosingApp);
    let closed = match env
        .processes()
        .terminate_by_name(APP_EXE_NAME, Duration::from_secs(5))
    {
        Ok(closed) => closed,
        Err(e) => {
            eprintln!("castlight-install: could not close {APP_EXE_NAME}: {e}");
            false
        }
    };
    if !closed {
        // Leave the files and the uninstall entry alone so Settings can retry
        // once the user has closed the app.
        if let Some(dir) = cleanup_dir {
            let _ = schedule_cleanup(env, dir);
        }
        let message = format!("{APP_EXE_NAME} is still running; close it and try again");
        log_step(env, &format!("uninstall stopped: {message}"));
        return Err(Error::Process(message));
    }

    progress(Step::UpdatingShortcuts);
    remove_file_if_exists(&start_menu_link(env))?;
    remove_file_if_exists(&desktop_link(env))?;

    // Files first: the uninstall entry is what lets the user retry from
    // Settings, so it must only disappear once the app files are gone.
    progress(Step::RemovingFiles);
    remove_file_if_exists(&app_exe(env))?;
    if let Err(e) = remove_file_if_exists(&webview2_loader_path(env)) {
        // An in-place uninstall is running from the install folder, so its
        // own loader is loaded and cannot be deleted yet. The scheduled
        // folder removal below handles it after the process exits.
        eprintln!(
            "castlight-install: could not remove {}: {e}",
            webview2_loader_path(env).display()
        );
    }
    let setup = setup_exe(env);
    if let Err(e) = remove_file_if_exists(&setup) {
        // The uninstaller usually lives in this directory. When it was
        // relaunched from a temp copy this succeeds; otherwise ignore the
        // sharing violation.
        eprintln!(
            "castlight-install: could not remove {}: {e}",
            setup.display()
        );
    }
    let dir = install_dir(env);
    match fs::remove_dir(&dir) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => eprintln!("castlight-install: could not remove {}: {e}", dir.display()),
    }

    if remove_settings {
        progress(Step::RemovingSettings);
        remove_dir_all_if_exists(&settings_dir(env))?;
    }

    progress(Step::UpdatingRegistry);
    // Keep going when a deletion fails: the remaining steps still make the
    // machine cleaner, and the failure is reported once they are done.
    let registry_error = delete_registry_entries(env).err();

    if let Some(dir) = cleanup_dir {
        progress(Step::SchedulingCleanup);
        schedule_cleanup(env, dir)?;
    }

    // Report the registry failure only now, so the rest of the uninstall has
    // already been done, and confirm the entries are really gone instead of
    // trusting the delete calls.
    if let Some(error) = registry_error {
        log_step(env, &format!("registry cleanup failed: {error}"));
        return Err(error);
    }
    verify_registry_removed(env)?;

    // An in-place uninstall cannot delete the setup it is running from. Now
    // that the registry is clean, schedule the install folder after this
    // process exits.
    if let Ok(current) = env.current_exe() {
        if same_existing_file(&current, &setup) && dir.exists() {
            match env.processes().schedule_dir_delete(&dir) {
                Ok(()) => log_step(
                    env,
                    &format!("scheduled deletion of the install folder {}", dir.display()),
                ),
                Err(error) => log_step(
                    env,
                    &format!(
                        "could not schedule deletion of the install folder {}: {error}",
                        dir.display()
                    ),
                ),
            }
        }
    }

    log_step(env, "uninstall finished");
    progress(Step::Done);
    Ok(())
}

/// Deletes the uninstall entry and both autostart values, logging each one.
///
/// Returns the first deletion error; the caller decides whether to keep going.
fn delete_registry_entries(env: &mut dyn Env) -> Result<()> {
    let mut failure: Option<Error> = None;

    for (key, name) in [(RUN_KEY, RUN_VALUE), (STARTUP_APPROVED_KEY, RUN_VALUE)] {
        let result = env.registry().delete_value(key, name);
        match result {
            Ok(()) => log_step(env, &format!("deleted registry value {key}\\{name}")),
            Err(error) => {
                log_step(
                    env,
                    &format!("could not delete registry value {key}\\{name}: {error}"),
                );
                failure.get_or_insert(error);
            }
        }
    }

    // `auto-launch` itself only removes the Run value; the Task Manager
    // override above is removed for tidiness. The uninstall entry is the one
    // that must go, so it is deleted last and logged on its own line.
    let result = env.registry().delete_key(UNINSTALL_KEY);
    match result {
        Ok(()) => log_step(env, &format!("deleted registry key {UNINSTALL_KEY}")),
        Err(error) => {
            log_step(
                env,
                &format!("could not delete registry key {UNINSTALL_KEY}: {error}"),
            );
            failure.get_or_insert(error);
        }
    }

    match failure {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

/// Reads the uninstall entry and both autostart values back.
fn verify_registry_removed(env: &mut dyn Env) -> Result<()> {
    let leftovers = uninstall_leftovers_with(env)?;
    if leftovers.is_empty() {
        log_step(env, "registry cleanup verified");
        return Ok(());
    }
    let message = format!(
        "these registry entries are still present after uninstall: {}",
        leftovers.join(", ")
    );
    log_step(env, &message);
    Err(Error::Verification(message))
}

/// Returns the registry entries an uninstall must remove that are still there.
///
/// Each entry is described for a message, for example
/// `value Software\...\Run\Castlight`. The list is empty when the uninstall
/// entry and both autostart values are gone.
pub fn uninstall_leftovers_with(env: &mut dyn Env) -> Result<Vec<String>> {
    let registry = env.registry();
    let mut leftovers = Vec::new();
    if registry.key_exists(UNINSTALL_KEY)? {
        leftovers.push(format!("key {UNINSTALL_KEY}"));
    }
    if registry.get_string(RUN_KEY, RUN_VALUE)?.is_some() {
        leftovers.push(format!("value {RUN_KEY}\\{RUN_VALUE}"));
    }
    if registry
        .get_bytes(STARTUP_APPROVED_KEY, RUN_VALUE)?
        .is_some()
    {
        leftovers.push(format!("value {STARTUP_APPROVED_KEY}\\{RUN_VALUE}"));
    }
    Ok(leftovers)
}

/// Returns the installed version from the uninstall registry entry.
pub fn installed_version() -> Option<String> {
    match RealEnv::new() {
        Ok(mut env) => installed_version_with(&mut env),
        Err(_) => None,
    }
}

/// Returns the installed version using the supplied environment.
pub fn installed_version_with(env: &mut dyn Env) -> Option<String> {
    env.registry()
        .get_string(UNINSTALL_KEY, "DisplayVersion")
        .ok()
        .flatten()
}

/// Path of the installed application executable under the supplied environment.
pub fn installed_app_path_with(env: &dyn Env) -> PathBuf {
    app_exe(env)
}

/// Path of the installed setup copy that doubles as the uninstaller.
pub fn installed_setup_path_with(env: &dyn Env) -> PathBuf {
    setup_exe(env)
}

/// Returns whether the autostart `Run` value is present.
///
/// This mirrors the state the app's tray toggle shows, so an update can keep
/// the user's choice.
pub fn start_with_windows_enabled_with(env: &mut dyn Env) -> bool {
    env.registry()
        .get_string(RUN_KEY, RUN_VALUE)
        .ok()
        .flatten()
        .is_some()
}

/// Returns whether the desktop shortcut exists.
pub fn desktop_shortcut_exists_with(env: &dyn Env) -> bool {
    desktop_link(env).is_file()
}

/// Copies the running setup executable to a temporary directory and launches
/// the copy with `--uninstall` (plus the original arguments and a
/// `--cleanup-dir` flag), then exits this process.
///
/// The temporary copy finishes the uninstall and schedules its own deletion.
/// This function does not return on success; it returns an error only when the
/// copy or the launch fails.
pub fn relaunch_from_temp_for_uninstall() -> Result<()> {
    let mut env = RealEnv::new()?;
    let original_args: Vec<OsString> = std::env::args_os().skip(1).collect();
    relaunch_from_temp_for_uninstall_with(&mut env, &original_args)?;
    std::process::exit(0);
}

/// [`relaunch_from_temp_for_uninstall`] using the supplied environment.
///
/// Returns `Ok(())` when the temporary copy is running and the caller should
/// exit. Returns an error when the copy could not be prepared, could not be
/// started, or exited during its startup grace period with a non-zero code;
/// the temporary folder is then scheduled for deletion and the caller should
/// uninstall in place instead.
pub fn relaunch_from_temp_for_uninstall_with(
    env: &mut dyn Env,
    original_args: &[OsString],
) -> Result<()> {
    log_step(env, "preparing the temporary uninstaller");
    let relaunch = match stage_uninstall_relaunch(env, original_args) {
        Ok(relaunch) => relaunch,
        Err(error) => {
            log_step(
                env,
                &format!("could not prepare the temporary uninstaller: {error}"),
            );
            let dir = uninstall_temp_dir(env);
            schedule_temp_cleanup(env, &dir);
            return Err(error);
        }
    };

    match relaunch.outcome {
        SpawnOutcome::Running => {
            log_step(
                env,
                &format!(
                    "temporary uninstaller is running from {}",
                    relaunch.dir.display()
                ),
            );
            // This process is still running from the install folder and keeps
            // its exe and loader locked. Schedule the folder for deletion
            // after this process exits; the temp copy handles the rest.
            schedule_install_dir_cleanup(env);
            Ok(())
        }
        SpawnOutcome::Exited { code: 0 } => {
            log_step(
                env,
                &format!(
                    "temporary uninstaller from {} finished successfully",
                    relaunch.dir.display()
                ),
            );
            schedule_install_dir_cleanup(env);
            Ok(())
        }
        outcome => {
            let code = relaunch_failure_code(outcome).unwrap_or(-1);
            log_step(
                env,
                &format!(
                    "temporary uninstaller exited during startup with code {code}; \
                     falling back to uninstalling in place"
                ),
            );
            schedule_temp_cleanup(env, &relaunch.dir);
            Err(Error::Process(format!(
                "temporary uninstaller exited during startup with code {code}"
            )))
        }
    }
}

/// Returns the exit code when a relaunch outcome means the temp copy did not
/// start, and `None` when the copy is running or finished successfully.
pub(crate) fn relaunch_failure_code(outcome: SpawnOutcome) -> Option<i32> {
    match outcome {
        SpawnOutcome::Exited { code } if code != 0 => Some(code),
        _ => None,
    }
}

/// Schedules deletion of the temporary uninstall folder and everything in it,
/// including the copied `WebView2Loader.dll`.
fn schedule_temp_cleanup(env: &mut dyn Env, dir: &Path) {
    if !dir.exists() {
        return;
    }
    match env.processes().schedule_dir_delete(dir) {
        Ok(()) => log_step(env, &format!("scheduled deletion of {}", dir.display())),
        Err(error) => log_step(
            env,
            &format!("could not schedule deletion of {}: {error}", dir.display()),
        ),
    }
}

/// Schedules deletion of the install folder after this process exits.
///
/// Needed when the uninstaller runs in place (or started a temp copy from the
/// install folder): this process's own exe and loader stay locked until it is
/// gone, so only a detached `rmdir /s /q` can remove the folder.
fn schedule_install_dir_cleanup(env: &mut dyn Env) {
    let dir = install_dir(env);
    if !dir.exists() {
        return;
    }
    match env.processes().schedule_dir_delete(&dir) {
        Ok(()) => log_step(
            env,
            &format!("scheduled deletion of the install folder {}", dir.display()),
        ),
        Err(error) => log_step(
            env,
            &format!(
                "could not schedule deletion of the install folder {}: {error}",
                dir.display()
            ),
        ),
    }
}

/// The directory that holds the temporary uninstaller.
fn uninstall_temp_dir(env: &dyn Env) -> PathBuf {
    env.temp_dir()
        .join(format!("{UNINSTALL_TEMP_PREFIX}{}", std::process::id()))
}

/// What [`stage_uninstall_relaunch`] prepared and how the copy behaved.
pub(crate) struct UninstallRelaunch {
    /// Temporary folder holding the copied setup and loader.
    pub(crate) dir: PathBuf,
    /// Result of watching the copy during its startup grace period.
    pub(crate) outcome: SpawnOutcome,
}

pub(crate) fn stage_uninstall_relaunch(
    env: &mut dyn Env,
    original_args: &[OsString],
) -> Result<UninstallRelaunch> {
    let source = env.current_exe()?;
    let source_dir = source
        .parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| Error::Process(format!("{} has no parent directory", source.display())))?;
    let dir = uninstall_temp_dir(env);
    fs::create_dir_all(&dir)?;
    let executable = dir.join(SETUP_EXE);
    log_step(
        env,
        &format!("copying {} to {}", source.display(), executable.display()),
    );
    copy_verified(&source, &executable)?;
    log_step(env, "copied the setup executable");

    // A GNU-toolchain setup links WebView2Loader.dll dynamically, so the
    // temporary copy cannot start without it.
    let loader_source = source_dir.join(WEBVIEW2_LOADER_NAME);
    if loader_source.is_file() {
        let loader = dir.join(WEBVIEW2_LOADER_NAME);
        log_step(
            env,
            &format!(
                "copying {} to {}",
                loader_source.display(),
                loader.display()
            ),
        );
        copy_verified(&loader_source, &loader)?;
        log_step(env, "copied WebView2Loader.dll next to the temporary setup");
    } else {
        log_step(
            env,
            &format!("no {WEBVIEW2_LOADER_NAME} next to the setup; not copying one"),
        );
    }

    let mut args = vec![UNINSTALL_ARG.to_owned()];
    let mut skip_value = false;
    for arg in original_args {
        let arg = arg.to_string_lossy();
        if skip_value {
            skip_value = false;
            continue;
        }
        // Do not pass a second --uninstall or a stale cleanup directory.
        if arg == CLEANUP_DIR_ARG {
            skip_value = true;
            continue;
        }
        if arg == UNINSTALL_ARG {
            continue;
        }
        args.push(arg.into_owned());
    }
    args.push(CLEANUP_DIR_ARG.to_owned());
    args.push(dir.display().to_string());

    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    log_step(env, &format!("starting {}", executable.display()));
    let outcome =
        env.processes()
            .spawn_detached_checked(&executable, &refs, RELAUNCH_STARTUP_GRACE)?;
    match outcome {
        SpawnOutcome::Running => log_step(
            env,
            "temporary uninstaller survived its startup grace period",
        ),
        SpawnOutcome::Exited { code } => log_step(
            env,
            &format!(
                "temporary uninstaller exited during its startup grace period with code {code}"
            ),
        ),
    }
    Ok(UninstallRelaunch { dir, outcome })
}

/// Appends a diagnostic line to `%TEMP%\castlight-setup.log`.
///
/// The file lives next to the temporary uninstall folder, not inside it, so it
/// survives the folder's self-cleanup and leaves a trace of failed relaunches.
fn log_step(env: &dyn Env, message: &str) {
    eprintln!("castlight-install: {message}");
    let _ = fs::create_dir_all(env.temp_dir());
    let Ok(mut file) = OpenOptions::new()
        .create(true)
        .append(true)
        .open(env.temp_dir().join(LOG_FILE))
    else {
        return;
    };
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0);
    let _ = writeln!(file, "[{stamp} pid {}] {message}", std::process::id());
}

/// The command line stored in the `Run` value.
///
/// The executable is quoted so paths with spaces work. The app's
/// `tauri-plugin-autostart` toggle only checks that this value exists (and
/// that Task Manager has not disabled it), so it still reports the entry as
/// enabled; when the toggle rewrites it, the unquoted form is recognised here
/// just the same.
pub fn autostart_command(app_exe: &Path) -> String {
    format!("\"{}\" {}", app_exe.display(), MINIMIZED_ARG)
}

/// Returns `true` when a `StartupApproved` value is one of Windows' disabled
/// forms (first byte odd, such as `0x03` or `0x07`).
fn startup_approved_disabled(value: &[u8]) -> bool {
    value.first().is_some_and(|first| first % 2 == 1)
}

pub(crate) fn parse_cleanup_dir(args: impl Iterator<Item = OsString>) -> Option<PathBuf> {
    let mut args = args;
    while let Some(arg) = args.next() {
        if arg == OsStr::new(CLEANUP_DIR_ARG) {
            return args.next().map(PathBuf::from);
        }
    }
    None
}

/// Schedules deletion only for the setup's own temporary uninstall folder.
fn schedule_cleanup(env: &mut dyn Env, dir: &Path) -> Result<()> {
    if !valid_cleanup_dir(env.temp_dir(), dir) {
        log_step(
            env,
            &format!(
                "ignoring unexpected cleanup directory {} (not a direct child of {})",
                dir.display(),
                env.temp_dir().display()
            ),
        );
        return Ok(());
    }
    env.processes().schedule_dir_delete(dir)
}

/// Returns `true` when `dir` is a direct child of `temp_dir` with the name of
/// the setup's temporary relaunch folder (`Castlight-Uninstall-<pid>`).
///
/// Both paths are canonicalized, so a symlink or junction inside `%TEMP%`
/// cannot redirect the recursive delete somewhere else.
pub(crate) fn valid_cleanup_dir(temp_dir: &Path, dir: &Path) -> bool {
    if !dir.is_dir() {
        return false;
    }
    let (Ok(temp_dir), Ok(dir)) = (temp_dir.canonicalize(), dir.canonicalize()) else {
        return false;
    };
    if dir.parent() != Some(temp_dir.as_path()) {
        return false;
    }
    let Some(name) = dir.file_name().and_then(OsStr::to_str) else {
        return false;
    };
    let Some(pid) = name.strip_prefix(UNINSTALL_TEMP_PREFIX) else {
        return false;
    };
    !pid.is_empty() && pid.chars().all(|c| c.is_ascii_digit())
}

/// Compares two paths after resolving them, when both exist.
fn same_existing_file(left: &Path, right: &Path) -> bool {
    match (left.canonicalize(), right.canonicalize()) {
        (Ok(left), Ok(right)) => left == right,
        _ => false,
    }
}

fn install_dir(env: &dyn Env) -> PathBuf {
    env.local_app_data().join("Programs").join("Castlight")
}

fn app_exe(env: &dyn Env) -> PathBuf {
    install_dir(env).join(APP_EXE_NAME)
}

fn setup_exe(env: &dyn Env) -> PathBuf {
    install_dir(env).join(SETUP_EXE)
}

fn webview2_loader_path(env: &dyn Env) -> PathBuf {
    install_dir(env).join(WEBVIEW2_LOADER_NAME)
}

/// Location used by the 0.1.0 NSIS installer.
fn old_nsis_uninstaller(env: &dyn Env) -> PathBuf {
    env.local_app_data().join("Castlight").join("uninstall.exe")
}

fn start_menu_link(env: &dyn Env) -> PathBuf {
    env.app_data()
        .join("Microsoft")
        .join("Windows")
        .join("Start Menu")
        .join("Programs")
        .join("Castlight.lnk")
}

fn desktop_link(env: &dyn Env) -> PathBuf {
    env.desktop().join("Castlight.lnk")
}

fn settings_dir(env: &dyn Env) -> PathBuf {
    env.app_data().join(SETTINGS_DIR)
}

fn create_parent_dir(path: &Path) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    Ok(())
}

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

fn temp_sibling(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let counter = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    path.with_file_name(format!(".{name}.{}.{counter}.tmp", std::process::id()))
}

fn write_atomic(path: &Path, data: &[u8]) -> Result<()> {
    let temp = temp_sibling(path);
    let result = (|| -> Result<()> {
        let mut file = File::create(&temp)?;
        file.write_all(data)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

fn copy_atomic(source: &Path, destination: &Path) -> Result<()> {
    let temp = temp_sibling(destination);
    let result = (|| -> Result<()> {
        fs::copy(source, &temp)?;
        fs::rename(&temp, destination)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

/// Copies `source` to `destination` and confirms the copy has the same length.
///
/// The uninstaller copy is only useful when it is complete, so a truncated or
/// failed copy is turned into an error before it is launched.
fn copy_verified(source: &Path, destination: &Path) -> Result<()> {
    copy_atomic(source, destination)?;
    let source_len = fs::metadata(source)?.len();
    let destination_len = fs::metadata(destination)?.len();
    if source_len != destination_len {
        let _ = fs::remove_file(destination);
        return Err(Error::Verification(format!(
            "copy of {} is incomplete: {destination_len} of {source_len} bytes",
            source.display()
        )));
    }
    Ok(())
}

fn remove_file_if_exists(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}

fn remove_dir_all_if_exists(path: &Path) -> Result<()> {
    match fs::remove_dir_all(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}
