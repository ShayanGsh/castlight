//! Unit tests using an in-memory registry and temporary directories.
//!
//! Nothing here touches the real registry or the real profile folders.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use crate::engine::{
    old_uninstaller_arguments, parse_cleanup_dir, relaunch_failure_code, stage_uninstall_relaunch,
    RUN_KEY, RUN_VALUE, STARTUP_APPROVED_ENABLED, STARTUP_APPROVED_KEY, UNINSTALL_KEY,
};
use crate::env::{Env, Processes, Registry, Shortcuts};
use crate::{
    autostart_command, desktop_shortcut_exists_with, install_with, installed_app_path_with,
    installed_setup_path_with, installed_version_with, relaunch_from_temp_for_uninstall_with,
    start_with_windows_enabled_with, uninstall_leftovers_with, uninstall_with, InstallOptions,
    SpawnOutcome, Step, WEBVIEW2_LOADER_NAME,
};

// ---------------------------------------------------------------------------
// Temporary roots and fake environment
// ---------------------------------------------------------------------------

struct TestRoot(PathBuf);

impl Drop for TestRoot {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

static NEXT_TEST: AtomicU64 = AtomicU64::new(0);

/// Creates a unique root inside the workspace target directory. Keeping test
/// files there honours the repository rule about not writing elsewhere.
fn test_env() -> (TestRoot, FakeEnv) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/castlight-install-tests")
        .join(format!(
            "{}-{}",
            std::process::id(),
            NEXT_TEST.fetch_add(1, Ordering::Relaxed)
        ));
    let _ = fs::remove_dir_all(&root);
    for directory in ["local", "roaming", "desktop", "temp"] {
        fs::create_dir_all(root.join(directory)).unwrap();
    }

    let setup_source = root.join("setup-source.exe");
    fs::write(&setup_source, b"setup-binary").unwrap();

    let env = FakeEnv {
        local_app_data: root.join("local"),
        app_data: root.join("roaming"),
        desktop: root.join("desktop"),
        temp: root.join("temp"),
        current_exe: setup_source,
        registry: MemoryRegistry::default(),
        shortcuts: RecordingShortcuts::default(),
        processes: FakeProcesses::default(),
    };
    (TestRoot(root), env)
}

struct FakeEnv {
    local_app_data: PathBuf,
    app_data: PathBuf,
    desktop: PathBuf,
    temp: PathBuf,
    current_exe: PathBuf,
    registry: MemoryRegistry,
    shortcuts: RecordingShortcuts,
    processes: FakeProcesses,
}

impl Env for FakeEnv {
    fn local_app_data(&self) -> &Path {
        &self.local_app_data
    }
    fn app_data(&self) -> &Path {
        &self.app_data
    }
    fn desktop(&self) -> &Path {
        &self.desktop
    }
    fn temp_dir(&self) -> &Path {
        &self.temp
    }
    fn current_exe(&self) -> crate::Result<PathBuf> {
        Ok(self.current_exe.clone())
    }
    fn registry(&mut self) -> &mut dyn Registry {
        &mut self.registry
    }
    fn shortcuts(&mut self) -> &mut dyn Shortcuts {
        &mut self.shortcuts
    }
    fn processes(&mut self) -> &mut dyn Processes {
        &mut self.processes
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum RegValue {
    Sz(String),
    Dword(u32),
    Binary(Vec<u8>),
}

#[derive(Default)]
struct MemoryRegistry {
    keys: BTreeMap<String, BTreeMap<String, RegValue>>,
    /// Keys whose writes are silently dropped, to simulate an entry that is
    /// removed after it was written.
    ignored_keys: BTreeSet<String>,
    /// Keys whose deletes report success without removing anything, to
    /// simulate a delete that does not take effect.
    undeletable_keys: BTreeSet<String>,
}

impl MemoryRegistry {
    fn ignore_writes(&mut self, key: &str) {
        self.ignored_keys.insert(key.to_owned());
    }

    fn refuse_deletes(&mut self, key: &str) {
        self.undeletable_keys.insert(key.to_owned());
    }

    fn create_key(&mut self, key: &str) {
        self.keys.entry(key.to_owned()).or_default();
    }

    fn string(&self, key: &str, name: &str) -> Option<&str> {
        match self.keys.get(key)?.get(name)? {
            RegValue::Sz(value) => Some(value),
            _ => None,
        }
    }

    fn dword(&self, key: &str, name: &str) -> Option<u32> {
        match self.keys.get(key)?.get(name)? {
            RegValue::Dword(value) => Some(*value),
            _ => None,
        }
    }

    fn binary(&self, key: &str, name: &str) -> Option<&[u8]> {
        match self.keys.get(key)?.get(name)? {
            RegValue::Binary(value) => Some(value),
            _ => None,
        }
    }

    fn has_key(&self, key: &str) -> bool {
        self.keys.contains_key(key)
    }

    fn put(&mut self, key: &str, name: &str, value: RegValue) {
        if self.ignored_keys.contains(key) {
            return;
        }
        self.keys
            .entry(key.to_owned())
            .or_default()
            .insert(name.to_owned(), value);
    }
}

impl Registry for MemoryRegistry {
    fn get_string(&mut self, key: &str, name: &str) -> crate::Result<Option<String>> {
        Ok(self.string(key, name).map(str::to_owned))
    }

    fn set_string(&mut self, key: &str, name: &str, value: &str) -> crate::Result<()> {
        self.put(key, name, RegValue::Sz(value.to_owned()));
        Ok(())
    }

    fn get_u32(&mut self, key: &str, name: &str) -> crate::Result<Option<u32>> {
        Ok(self.dword(key, name))
    }

    fn set_u32(&mut self, key: &str, name: &str, value: u32) -> crate::Result<()> {
        self.put(key, name, RegValue::Dword(value));
        Ok(())
    }

    fn get_bytes(&mut self, key: &str, name: &str) -> crate::Result<Option<Vec<u8>>> {
        Ok(self.binary(key, name).map(<[u8]>::to_vec))
    }

    fn set_bytes(&mut self, key: &str, name: &str, value: &[u8]) -> crate::Result<()> {
        self.put(key, name, RegValue::Binary(value.to_vec()));
        Ok(())
    }

    fn delete_value(&mut self, key: &str, name: &str) -> crate::Result<()> {
        if self.undeletable_keys.contains(key) {
            return Ok(());
        }
        if let Some(values) = self.keys.get_mut(key) {
            values.remove(name);
        }
        Ok(())
    }

    fn delete_key(&mut self, key: &str) -> crate::Result<()> {
        if self.undeletable_keys.contains(key) {
            return Ok(());
        }
        self.keys.remove(key);
        let prefix = format!("{key}\\");
        self.keys
            .retain(|existing, _| !existing.starts_with(&prefix));
        Ok(())
    }

    fn key_exists(&mut self, key: &str) -> crate::Result<bool> {
        Ok(self.has_key(key))
    }
}

#[derive(Default)]
struct RecordingShortcuts {
    created: Vec<CreatedLink>,
}

struct CreatedLink {
    link: PathBuf,
    target: PathBuf,
    args: String,
    working_dir: PathBuf,
}

impl Shortcuts for RecordingShortcuts {
    fn create(
        &mut self,
        link: &Path,
        target: &Path,
        args: &str,
        working_dir: &Path,
    ) -> crate::Result<()> {
        fs::create_dir_all(link.parent().unwrap()).unwrap();
        fs::write(link, b"stub .lnk").unwrap();
        self.created.push(CreatedLink {
            link: link.to_path_buf(),
            target: target.to_path_buf(),
            args: args.to_owned(),
            working_dir: working_dir.to_path_buf(),
        });
        Ok(())
    }
}

#[derive(Default)]
struct FakeProcesses {
    terminated: Vec<String>,
    runs: Vec<(PathBuf, Vec<String>)>,
    run_timeouts: Vec<Duration>,
    spawns: Vec<(PathBuf, Vec<String>)>,
    dir_deletes: Vec<PathBuf>,
    fail_runs: bool,
    fail_spawns: bool,
    terminate_locked: bool,
    spawn_outcome: SpawnOutcome,
}

impl Processes for FakeProcesses {
    fn terminate_by_name(&mut self, exe_name: &str, _timeout: Duration) -> crate::Result<bool> {
        self.terminated.push(exe_name.to_owned());
        Ok(!self.terminate_locked)
    }

    fn run(&mut self, exe: &Path, args: &[&str]) -> crate::Result<()> {
        self.runs.push((
            exe.to_path_buf(),
            args.iter().map(|arg| (*arg).to_owned()).collect(),
        ));
        if self.fail_runs {
            Err(crate::Error::Process("simulated failure".to_owned()))
        } else {
            Ok(())
        }
    }

    fn run_with_timeout(
        &mut self,
        exe: &Path,
        args: &[&str],
        timeout: Duration,
    ) -> crate::Result<bool> {
        self.run_timeouts.push(timeout);
        self.run(exe, args)?;
        Ok(true)
    }

    fn spawn_detached(&mut self, exe: &Path, args: &[&str]) -> crate::Result<()> {
        if self.fail_spawns {
            return Err(crate::Error::Process("simulated spawn failure".to_owned()));
        }
        self.spawns.push((
            exe.to_path_buf(),
            args.iter().map(|arg| (*arg).to_owned()).collect(),
        ));
        Ok(())
    }

    fn spawn_detached_checked(
        &mut self,
        exe: &Path,
        args: &[&str],
        _startup_grace: Duration,
    ) -> crate::Result<SpawnOutcome> {
        self.spawn_detached(exe, args)?;
        Ok(self.spawn_outcome)
    }

    fn schedule_dir_delete(&mut self, dir: &Path) -> crate::Result<()> {
        self.dir_deletes.push(dir.to_path_buf());
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn options(start_with_windows: bool, desktop_shortcut: bool) -> InstallOptions {
    InstallOptions {
        start_with_windows,
        desktop_shortcut,
    }
}

fn install_dir(env: &FakeEnv) -> PathBuf {
    env.local_app_data.join("Programs").join("Castlight")
}

fn app_exe(env: &FakeEnv) -> PathBuf {
    install_dir(env).join("castlight-app.exe")
}

fn setup_exe(env: &FakeEnv) -> PathBuf {
    install_dir(env).join("castlight-setup.exe")
}

fn webview2_loader(env: &FakeEnv) -> PathBuf {
    install_dir(env).join(WEBVIEW2_LOADER_NAME)
}

fn start_menu_link(env: &FakeEnv) -> PathBuf {
    env.app_data
        .join("Microsoft")
        .join("Windows")
        .join("Start Menu")
        .join("Programs")
        .join("Castlight.lnk")
}

fn desktop_link(env: &FakeEnv) -> PathBuf {
    env.desktop.join("Castlight.lnk")
}

fn settings_dir(env: &FakeEnv) -> PathBuf {
    env.app_data.join("io.github.castlight")
}

fn create_settings(env: &FakeEnv) {
    let settings = settings_dir(env);
    fs::create_dir_all(&settings).unwrap();
    fs::write(settings.join("settings.json"), b"{\"top\":1}").unwrap();
}

// ---------------------------------------------------------------------------
// Install
// ---------------------------------------------------------------------------

#[test]
fn install_writes_app_setup_and_shortcuts() {
    let (_root, mut env) = test_env();
    let mut steps = Vec::new();

    let info = install_with(
        &mut env,
        b"app-payload",
        None,
        "1.2.3",
        &options(true, true),
        |step| steps.push(step),
    )
    .unwrap();

    assert_eq!(fs::read(app_exe(&env)).unwrap(), b"app-payload");
    assert_eq!(fs::read(setup_exe(&env)).unwrap(), b"setup-binary");
    assert!(start_menu_link(&env).is_file());
    assert!(desktop_link(&env).is_file());

    assert_eq!(info.version, "1.2.3");
    assert_eq!(info.install_dir, install_dir(&env));
    assert_eq!(info.app_exe, app_exe(&env));
    assert_eq!(info.setup_exe, setup_exe(&env));

    assert_eq!(steps.last(), Some(&Step::Done));
    assert!(steps.contains(&Step::WritingApp));
    assert!(steps.contains(&Step::UpdatingRegistry));
    assert_eq!(
        env.processes.terminated,
        vec!["castlight-app.exe".to_owned()]
    );

    assert_eq!(env.shortcuts.created.len(), 2);
    let start_menu = &env.shortcuts.created[0];
    assert_eq!(start_menu.link, start_menu_link(&env));
    assert_eq!(start_menu.target, app_exe(&env));
    assert_eq!(start_menu.args, "");
    assert_eq!(start_menu.working_dir, install_dir(&env));
}

#[test]
fn install_writes_the_webview2_loader_when_present() {
    let (_root, mut env) = test_env();

    install_with(
        &mut env,
        b"app-payload",
        Some(b"loader-binary"),
        "1.2.3",
        &options(false, false),
        |_| {},
    )
    .unwrap();

    assert_eq!(fs::read(webview2_loader(&env)).unwrap(), b"loader-binary");
}

#[test]
fn install_removes_a_stale_webview2_loader_when_absent() {
    let (_root, mut env) = test_env();
    install_with(
        &mut env,
        b"x",
        Some(b"loader-binary"),
        "1",
        &options(false, false),
        |_| {},
    )
    .unwrap();
    assert!(webview2_loader(&env).is_file());

    install_with(&mut env, b"x", None, "2", &options(false, false), |_| {}).unwrap();

    assert!(!webview2_loader(&env).exists());
}

#[test]
fn installing_from_the_installed_setup_copy_skips_the_self_copy() {
    let (_root, mut env) = test_env();
    let setup = setup_exe(&env);
    fs::create_dir_all(setup.parent().unwrap()).unwrap();
    fs::write(&setup, b"already the installed setup").unwrap();
    env.current_exe = setup.clone();

    install_with(
        &mut env,
        b"app-payload",
        None,
        "2",
        &options(false, false),
        |_| {},
    )
    .unwrap();

    // The file is untouched instead of being copied onto itself.
    assert_eq!(fs::read(&setup).unwrap(), b"already the installed setup");
    assert_eq!(fs::read(app_exe(&env)).unwrap(), b"app-payload");
}

#[test]
fn uninstall_removes_the_webview2_loader() {
    let (_root, mut env) = test_env();
    install_with(
        &mut env,
        b"x",
        Some(b"loader-binary"),
        "1",
        &options(false, false),
        |_| {},
    )
    .unwrap();
    assert!(webview2_loader(&env).is_file());

    uninstall_with(&mut env, false, None, |_| {}).unwrap();

    assert!(!webview2_loader(&env).exists());
}

#[test]
fn install_writes_uninstall_registry_entries() {
    let (_root, mut env) = test_env();
    install_with(
        &mut env,
        b"x",
        None,
        "2.0.1",
        &options(false, false),
        |_| {},
    )
    .unwrap();

    let dir = install_dir(&env).display().to_string();
    let app = app_exe(&env).display().to_string();
    let setup = setup_exe(&env).display().to_string();
    let uninstall = format!("\"{setup}\" --uninstall");
    let quiet_uninstall = format!("\"{setup}\" --uninstall --quiet");

    let registry = &env.registry;
    assert_eq!(
        registry.string(UNINSTALL_KEY, "DisplayName"),
        Some("Castlight")
    );
    assert_eq!(
        registry.string(UNINSTALL_KEY, "DisplayVersion"),
        Some("2.0.1")
    );
    assert_eq!(
        registry.string(UNINSTALL_KEY, "Publisher"),
        Some("Castlight contributors")
    );
    assert_eq!(
        registry.string(UNINSTALL_KEY, "DisplayIcon"),
        Some(app.as_str())
    );
    assert_eq!(
        registry.string(UNINSTALL_KEY, "InstallLocation"),
        Some(dir.as_str())
    );
    assert_eq!(
        registry.string(UNINSTALL_KEY, "UninstallString"),
        Some(uninstall.as_str())
    );
    assert_eq!(
        registry.string(UNINSTALL_KEY, "QuietUninstallString"),
        Some(quiet_uninstall.as_str())
    );
    assert_eq!(registry.dword(UNINSTALL_KEY, "NoModify"), Some(1));
    assert_eq!(registry.dword(UNINSTALL_KEY, "NoRepair"), Some(1));
    assert_eq!(registry.dword(UNINSTALL_KEY, "EstimatedSize"), Some(1));
}

#[test]
fn the_quoted_autostart_value_is_recognised_like_the_plugin_writes_it() {
    let (_root, mut env) = test_env();
    install_with(&mut env, b"x", None, "1", &options(true, false), |_| {}).unwrap();

    let expected = format!("\"{}\" --minimized", app_exe(&env).display());
    assert_eq!(
        env.registry.string(RUN_KEY, RUN_VALUE),
        Some(expected.as_str())
    );
    assert_eq!(autostart_command(&app_exe(&env)), expected);

    let spaced =
        Path::new(r"C:\Users\Some Name\AppData\Local\Programs\Castlight\castlight-app.exe");
    let command = autostart_command(spaced);
    assert_eq!(
        command,
        r#""C:\Users\Some Name\AppData\Local\Programs\Castlight\castlight-app.exe" --minimized"#
    );
    // The app's plugin only checks that the value exists, so it still sees
    // this quoted command as enabled; the unquoted value a toggle writes is
    // also still detected by `start_with_windows_enabled_with`.
    assert!(start_with_windows_enabled_with(&mut env));
    env.registry
        .set_string(
            RUN_KEY,
            RUN_VALUE,
            &format!("{} --minimized", app_exe(&env).display()),
        )
        .unwrap();
    assert!(start_with_windows_enabled_with(&mut env));
}

#[test]
fn reinstall_without_autostart_removes_the_run_value() {
    let (_root, mut env) = test_env();

    install_with(&mut env, b"x", None, "1", &options(true, false), |_| {}).unwrap();
    assert!(env.registry.string(RUN_KEY, RUN_VALUE).is_some());

    install_with(&mut env, b"x", None, "2", &options(false, false), |_| {}).unwrap();
    assert_eq!(env.registry.string(RUN_KEY, RUN_VALUE), None);
}

#[test]
fn install_writes_startup_approved_only_when_the_key_exists() {
    let (_root, mut env) = test_env();
    env.registry.create_key(STARTUP_APPROVED_KEY);

    install_with(&mut env, b"x", None, "1", &options(true, false), |_| {}).unwrap();
    assert_eq!(
        env.registry.binary(STARTUP_APPROVED_KEY, RUN_VALUE),
        Some(&STARTUP_APPROVED_ENABLED[..])
    );
}

#[test]
fn install_does_not_create_the_startup_approved_key() {
    let (_root, mut env) = test_env();
    install_with(&mut env, b"x", None, "1", &options(true, false), |_| {}).unwrap();
    assert!(!env.registry.has_key(STARTUP_APPROVED_KEY));
    assert!(env.registry.string(RUN_KEY, RUN_VALUE).is_some());
}

#[test]
fn install_keeps_a_startup_entry_disabled_in_task_manager() {
    let (_root, mut env) = test_env();
    env.registry.create_key(STARTUP_APPROVED_KEY);
    let disabled = [
        0x03, 0, 0, 0, 0x10, 0x20, 0x30, 0x40, 0x50, 0x60, 0x70, 0x80,
    ];
    env.registry
        .set_bytes(STARTUP_APPROVED_KEY, RUN_VALUE, &disabled)
        .unwrap();

    install_with(&mut env, b"x", None, "2", &options(true, false), |_| {}).unwrap();

    assert_eq!(
        env.registry.binary(STARTUP_APPROVED_KEY, RUN_VALUE),
        Some(&disabled[..]),
        "an update must not silently re-enable startup"
    );
}

#[test]
fn install_rewrites_an_already_enabled_startup_entry() {
    let (_root, mut env) = test_env();
    env.registry.create_key(STARTUP_APPROVED_KEY);
    let enabled = [0x02, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    env.registry
        .set_bytes(STARTUP_APPROVED_KEY, RUN_VALUE, &enabled)
        .unwrap();

    install_with(&mut env, b"x", None, "2", &options(true, false), |_| {}).unwrap();

    assert_eq!(
        env.registry.binary(STARTUP_APPROVED_KEY, RUN_VALUE),
        Some(&STARTUP_APPROVED_ENABLED[..])
    );
}

#[test]
fn reinstall_overwrites_files_and_keeps_settings() {
    let (_root, mut env) = test_env();
    create_settings(&env);

    install_with(
        &mut env,
        b"version-one",
        None,
        "1.0.0",
        &options(true, true),
        |_| {},
    )
    .unwrap();
    assert_eq!(fs::read(app_exe(&env)).unwrap(), b"version-one");

    install_with(
        &mut env,
        b"version-two-is-longer",
        None,
        "2.0.0",
        &options(true, true),
        |_| {},
    )
    .unwrap();

    assert_eq!(fs::read(app_exe(&env)).unwrap(), b"version-two-is-longer");
    assert!(settings_dir(&env).join("settings.json").is_file());
    assert_eq!(
        env.registry.string(UNINSTALL_KEY, "DisplayVersion"),
        Some("2.0.0")
    );
    assert!(env.registry.string(RUN_KEY, RUN_VALUE).is_some());
}

#[test]
fn desktop_shortcut_is_removed_when_not_requested() {
    let (_root, mut env) = test_env();

    install_with(&mut env, b"x", None, "1", &options(false, true), |_| {}).unwrap();
    assert!(desktop_link(&env).is_file());

    install_with(&mut env, b"x", None, "1", &options(false, false), |_| {}).unwrap();
    assert!(!desktop_link(&env).exists());
    assert!(start_menu_link(&env).is_file());
    assert_eq!(
        env.shortcuts
            .created
            .iter()
            .filter(|link| link.link == desktop_link(&env))
            .count(),
        1
    );
}

/// UTF-16LE encoding of `text`, as stored in a `.lnk` string.
#[cfg(windows)]
fn utf16(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

#[cfg(windows)]
fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

#[cfg(windows)]
#[test]
fn shortcut_icon_location_is_the_exe_path_with_a_separate_index() {
    let (root, _env) = test_env();
    let target = root.0.join("castlight-app.exe");
    fs::write(&target, b"app-binary").unwrap();
    let link = root.0.join("Castlight.lnk");

    let mut shortcuts = crate::platform::PlatformShortcuts;
    shortcuts.create(&link, &target, "", &root.0).unwrap();

    let bytes = fs::read(&link).unwrap();
    // The icon location is the executable path on its own; the index lives in
    // the header. Writing `"<exe>,0"` here would make Windows look for a file
    // with that literal name and show a blank icon.
    assert!(contains(&bytes, &utf16(&target.display().to_string())));
    assert!(!contains(
        &bytes,
        &utf16(&format!("{},0", target.display()))
    ));
    // ShellLinkHeader.IconIndex, at offset 56.
    assert_eq!(i32::from_le_bytes(bytes[56..60].try_into().unwrap()), 0);
}

#[test]
fn old_nsis_uninstaller_is_run_in_place_and_cleaned_up() {
    let (_root, mut env) = test_env();
    let old_dir = env.local_app_data.join("Castlight");
    let old_uninstaller = old_dir.join("uninstall.exe");
    fs::create_dir_all(&old_dir).unwrap();
    fs::write(&old_uninstaller, b"nsis").unwrap();
    // A leftover file keeps the old directory from being empty.
    fs::write(old_dir.join("castlight-app.exe"), b"old-app").unwrap();
    env.processes.fail_runs = true;

    install_with(
        &mut env,
        b"new-app",
        None,
        "2",
        &options(false, false),
        |_| {},
    )
    .unwrap();

    assert_eq!(env.processes.runs.len(), 1);
    assert_eq!(env.processes.runs[0].0, old_uninstaller);
    let args = &env.processes.runs[0].1;
    assert_eq!(args.len(), 2);
    assert_eq!(args[0], "/S");
    let expected_dir_arg = format!("_?={}", old_dir.display());
    assert_eq!(args.last(), Some(&expected_dir_arg));
    assert!(!expected_dir_arg.contains('"'));
    assert_eq!(
        env.processes.run_timeouts,
        vec![Duration::from_secs(60)],
        "the old uninstaller must be waited for"
    );

    // `_?=` leaves the uninstaller behind; the installer removes it.
    assert!(!old_uninstaller.exists());
    // The directory is kept because it still has files in it.
    assert!(old_dir.join("castlight-app.exe").is_file());
    assert_eq!(fs::read(app_exe(&env)).unwrap(), b"new-app");
}

#[test]
fn old_nsis_uninstaller_directory_is_removed_when_empty() {
    let (_root, mut env) = test_env();
    let old_dir = env.local_app_data.join("Castlight");
    fs::create_dir_all(&old_dir).unwrap();
    fs::write(old_dir.join("uninstall.exe"), b"nsis").unwrap();

    install_with(
        &mut env,
        b"new-app",
        None,
        "2",
        &options(false, false),
        |_| {},
    )
    .unwrap();

    assert_eq!(env.processes.runs.len(), 1);
    assert!(!old_dir.exists());
}

#[test]
fn old_uninstaller_arguments_keep_the_directory_last_and_unquoted() {
    let dir = Path::new(r"C:\Users\Some Name\AppData\Local\Castlight");
    let args = old_uninstaller_arguments(dir);

    assert_eq!(args.len(), 2);
    assert_eq!(args[0], "/S");
    assert_eq!(args[1], r"_?=C:\Users\Some Name\AppData\Local\Castlight");
    assert!(!args[1].contains('"'));
}

#[test]
fn no_old_uninstaller_is_run_when_there_is_none() {
    let (_root, mut env) = test_env();

    install_with(
        &mut env,
        b"new-app",
        None,
        "2",
        &options(false, false),
        |_| {},
    )
    .unwrap();

    assert!(env.processes.runs.is_empty());
}

#[test]
fn install_fails_when_the_uninstall_entry_is_missing_after_writing() {
    let (_root, mut env) = test_env();
    env.registry.ignore_writes(UNINSTALL_KEY);

    let error =
        install_with(&mut env, b"x", None, "1", &options(false, false), |_| {}).unwrap_err();

    match error {
        crate::Error::Verification(message) => assert!(message.contains(UNINSTALL_KEY)),
        other => panic!("unexpected error: {other:?}"),
    }
}

#[test]
fn install_fails_when_the_autostart_value_is_missing_after_writing() {
    let (_root, mut env) = test_env();
    env.registry.ignore_writes(RUN_KEY);

    let error = install_with(&mut env, b"x", None, "1", &options(true, false), |_| {}).unwrap_err();

    match error {
        crate::Error::Verification(message) => assert!(message.contains(RUN_VALUE)),
        other => panic!("unexpected error: {other:?}"),
    }
}

#[test]
fn install_does_not_require_the_autostart_value_when_it_is_disabled() {
    let (_root, mut env) = test_env();
    env.registry.ignore_writes(RUN_KEY);

    install_with(&mut env, b"x", None, "1", &options(false, false), |_| {}).unwrap();

    assert_eq!(env.registry.string(RUN_KEY, RUN_VALUE), None);
}

#[test]
fn installed_version_reads_the_uninstall_key() {
    let (_root, mut env) = test_env();
    assert_eq!(installed_version_with(&mut env), None);

    install_with(
        &mut env,
        b"x",
        None,
        "3.4.5",
        &options(false, false),
        |_| {},
    )
    .unwrap();
    assert_eq!(installed_version_with(&mut env).as_deref(), Some("3.4.5"));

    env.registry.delete_key(UNINSTALL_KEY).unwrap();
    assert_eq!(installed_version_with(&mut env), None);
}

// ---------------------------------------------------------------------------
// Uninstall
// ---------------------------------------------------------------------------

#[test]
fn uninstall_keeps_settings_by_default() {
    let (_root, mut env) = test_env();
    install_with(&mut env, b"x", None, "1", &options(true, true), |_| {}).unwrap();
    create_settings(&env);

    let mut steps = Vec::new();
    uninstall_with(&mut env, false, None, |step| steps.push(step)).unwrap();

    assert!(!app_exe(&env).exists());
    assert!(!setup_exe(&env).exists());
    assert!(!install_dir(&env).exists());
    assert!(!start_menu_link(&env).exists());
    assert!(!desktop_link(&env).exists());
    assert_eq!(env.registry.string(RUN_KEY, RUN_VALUE), None);
    assert_eq!(env.registry.binary(STARTUP_APPROVED_KEY, RUN_VALUE), None);
    assert!(!env.registry.has_key(UNINSTALL_KEY));
    assert!(settings_dir(&env).join("settings.json").is_file());

    assert_eq!(steps.last(), Some(&Step::Done));
    assert!(env
        .processes
        .terminated
        .contains(&"castlight-app.exe".to_owned()));
}

#[test]
fn uninstall_keeps_the_uninstall_entry_when_the_app_cannot_be_closed() {
    let (_root, mut env) = test_env();
    install_with(&mut env, b"x", None, "1", &options(false, false), |_| {}).unwrap();
    env.processes.terminate_locked = true;

    let error = uninstall_with(&mut env, false, None, |_| {}).unwrap_err();

    assert!(error.to_string().contains("still running"), "{error}");
    // Nothing was half-removed, so Settings can run the uninstaller again.
    assert!(app_exe(&env).is_file());
    assert!(env.registry.key_exists(UNINSTALL_KEY).unwrap());
    assert!(start_menu_link(&env).is_file());
}

#[test]
fn uninstall_removes_files_before_the_uninstall_entry() {
    let (_root, mut env) = test_env();
    install_with(&mut env, b"x", None, "1", &options(false, true), |_| {}).unwrap();

    // Make deleting the app executable fail while the registry is still
    // intact: the uninstall entry has to survive for a retry.
    let app = app_exe(&env);
    fs::remove_file(&app).unwrap();
    fs::create_dir(&app).unwrap();

    let error = uninstall_with(&mut env, false, None, |_| {}).unwrap_err();

    assert!(!error.to_string().is_empty());
    assert!(env.registry.key_exists(UNINSTALL_KEY).unwrap());
    assert_eq!(
        env.registry.string(UNINSTALL_KEY, "DisplayVersion"),
        Some("1")
    );
}

#[test]
fn uninstall_removes_settings_when_asked() {
    let (_root, mut env) = test_env();
    install_with(&mut env, b"x", None, "1", &options(false, false), |_| {}).unwrap();
    create_settings(&env);

    uninstall_with(&mut env, true, None, |_| {}).unwrap();

    assert!(!settings_dir(&env).exists());
}

#[test]
fn uninstall_schedules_cleanup_of_the_temp_directory() {
    let (_root, mut env) = test_env();
    install_with(&mut env, b"x", None, "1", &options(false, false), |_| {}).unwrap();

    let cleanup = env.temp.join("Castlight-Uninstall-1234");
    fs::create_dir(&cleanup).unwrap();
    uninstall_with(&mut env, false, Some(&cleanup), |_| {}).unwrap();

    assert_eq!(env.processes.dir_deletes, vec![cleanup]);
}

#[test]
fn uninstall_ignores_a_cleanup_directory_outside_temp() {
    let (root, mut env) = test_env();
    install_with(&mut env, b"x", None, "1", &options(false, false), |_| {}).unwrap();

    let outside = root.0.join("Castlight-Uninstall-1234");
    fs::create_dir(&outside).unwrap();
    uninstall_with(&mut env, false, Some(&outside), |_| {}).unwrap();

    assert!(env.processes.dir_deletes.is_empty());
    let log = fs::read_to_string(env.temp.join("castlight-setup.log")).unwrap();
    assert!(
        log.contains("ignoring unexpected cleanup directory"),
        "{log}"
    );
}

#[test]
fn cleanup_directory_must_be_a_direct_child_of_temp_with_the_expected_name() {
    let (root, env) = test_env();
    let good = env.temp.join("Castlight-Uninstall-77");
    fs::create_dir(&good).unwrap();
    assert!(crate::engine::valid_cleanup_dir(&env.temp, &good));

    assert!(!crate::engine::valid_cleanup_dir(
        &env.temp,
        &env.temp.join("Castlight-Uninstall-77").join("nested")
    ));

    let wrong_name = env.temp.join("castlight-update-1");
    fs::create_dir(&wrong_name).unwrap();
    assert!(!crate::engine::valid_cleanup_dir(&env.temp, &wrong_name));

    let outside = root.0.join("Castlight-Uninstall-99");
    fs::create_dir(&outside).unwrap();
    assert!(!crate::engine::valid_cleanup_dir(&env.temp, &outside));

    assert!(!crate::engine::valid_cleanup_dir(
        &env.temp,
        &env.temp.join("Castlight-Uninstall-not-a-pid")
    ));
}

#[test]
fn uninstall_reports_no_leftover_registry_entries() {
    let (_root, mut env) = test_env();
    install_with(&mut env, b"x", None, "1", &options(true, false), |_| {}).unwrap();
    env.registry.create_key(STARTUP_APPROVED_KEY);
    env.registry
        .set_bytes(STARTUP_APPROVED_KEY, RUN_VALUE, &STARTUP_APPROVED_ENABLED)
        .unwrap();

    assert_eq!(uninstall_leftovers_with(&mut env).unwrap().len(), 3);

    uninstall_with(&mut env, false, None, |_| {}).unwrap();

    assert_eq!(
        uninstall_leftovers_with(&mut env).unwrap(),
        Vec::<String>::new()
    );
}

#[test]
fn uninstall_fails_when_a_registry_entry_survives_the_delete() {
    let (_root, mut env) = test_env();
    install_with(&mut env, b"x", None, "1", &options(true, false), |_| {}).unwrap();
    // The delete reports success but does nothing, like a delete that looks at
    // the wrong key.
    env.registry.refuse_deletes(UNINSTALL_KEY);

    let error = uninstall_with(&mut env, false, None, |_| {}).unwrap_err();

    match error {
        crate::Error::Verification(message) => {
            assert!(message.contains(UNINSTALL_KEY), "{message}");
            assert!(
                message.contains("still present after uninstall"),
                "{message}"
            );
        }
        other => panic!("unexpected error: {other:?}"),
    }
    // The rest of the uninstall still ran before the failure was reported.
    assert!(!app_exe(&env).exists());
    assert!(!start_menu_link(&env).exists());
    let log = fs::read_to_string(env.temp.join("castlight-setup.log")).unwrap();
    assert!(log.contains("still present after uninstall"), "{log}");
}

#[test]
fn uninstall_fails_when_an_autostart_value_survives_the_delete() {
    let (_root, mut env) = test_env();
    install_with(&mut env, b"x", None, "1", &options(true, false), |_| {}).unwrap();
    env.registry.refuse_deletes(RUN_KEY);

    let error = uninstall_with(&mut env, false, None, |_| {}).unwrap_err();

    match error {
        crate::Error::Verification(message) => {
            assert!(message.contains(RUN_KEY), "{message}");
            assert!(message.contains(RUN_VALUE), "{message}");
        }
        other => panic!("unexpected error: {other:?}"),
    }
}

// ---------------------------------------------------------------------------
// Update helpers and process detection
// ---------------------------------------------------------------------------

#[test]
fn update_helpers_reflect_the_installed_options() {
    let (_root, mut env) = test_env();

    assert!(!start_with_windows_enabled_with(&mut env));
    assert!(!desktop_shortcut_exists_with(&env));

    install_with(&mut env, b"x", None, "1", &options(true, true), |_| {}).unwrap();

    assert!(start_with_windows_enabled_with(&mut env));
    assert!(desktop_shortcut_exists_with(&env));
    assert_eq!(installed_app_path_with(&env), app_exe(&env));
    assert_eq!(installed_setup_path_with(&env), setup_exe(&env));
}

#[cfg(windows)]
#[test]
fn platform_processes_detects_the_current_executable() {
    let mut processes = crate::platform::PlatformProcesses;
    let exe = std::env::current_exe().unwrap();
    let name = exe.file_name().unwrap().to_string_lossy();

    assert!(processes.is_running(&name).unwrap());
    assert!(!processes
        .is_running("castlight-definitely-not-running-xyz.exe")
        .unwrap());
}

// ---------------------------------------------------------------------------
// Relaunch helper and argument parsing
// ---------------------------------------------------------------------------

#[test]
fn relaunch_copies_setup_to_temp_and_passes_cleanup_dir() {
    let (_root, mut env) = test_env();
    let source = fs::read(&env.current_exe).unwrap();
    let original = vec![OsString::from("--uninstall"), OsString::from("--quiet")];

    let relaunch = stage_uninstall_relaunch(&mut env, &original).unwrap();
    let dir = relaunch.dir;

    assert_eq!(relaunch.outcome, SpawnOutcome::Running);
    assert!(dir.starts_with(&env.temp));
    let executable = dir.join("castlight-setup.exe");
    assert_eq!(fs::read(&executable).unwrap(), source);
    assert!(
        !dir.join(WEBVIEW2_LOADER_NAME).exists(),
        "no loader is copied when the setup folder has none"
    );

    let (spawned_exe, spawned_args) = &env.processes.spawns[0];
    assert_eq!(spawned_exe, &executable);
    assert_eq!(
        spawned_args
            .iter()
            .filter(|arg| *arg == "--uninstall")
            .count(),
        1
    );
    assert!(spawned_args.contains(&"--quiet".to_owned()));
    let index = spawned_args
        .iter()
        .position(|arg| arg == "--cleanup-dir")
        .unwrap();
    assert_eq!(spawned_args[index + 1], dir.display().to_string());
}

#[test]
fn relaunch_copies_the_webview2_loader_when_present() {
    let (root, mut env) = test_env();
    // The GNU build places the loader next to the setup executable.
    fs::write(root.0.join(WEBVIEW2_LOADER_NAME), b"loader-binary").unwrap();

    let relaunch = stage_uninstall_relaunch(&mut env, &[OsString::from("--uninstall")]).unwrap();

    assert_eq!(
        fs::read(relaunch.dir.join("castlight-setup.exe")).unwrap(),
        b"setup-binary"
    );
    assert_eq!(
        fs::read(relaunch.dir.join(WEBVIEW2_LOADER_NAME)).unwrap(),
        b"loader-binary"
    );
    let log = fs::read_to_string(env.temp.join("castlight-setup.log")).unwrap();
    assert!(log.contains("copied the setup executable"));
    assert!(log.contains("copied WebView2Loader.dll"));
}

#[test]
fn relaunch_falls_back_only_when_the_temp_copy_dies_with_an_error() {
    assert_eq!(relaunch_failure_code(SpawnOutcome::Running), None);
    assert_eq!(
        relaunch_failure_code(SpawnOutcome::Exited { code: 0 }),
        None
    );
    assert_eq!(
        relaunch_failure_code(SpawnOutcome::Exited { code: 1 }),
        Some(1)
    );
    assert_eq!(
        relaunch_failure_code(SpawnOutcome::Exited { code: -1073741515 }),
        Some(-1073741515)
    );
}

#[test]
fn successful_relaunch_schedules_install_folder_cleanup() {
    let (_root, mut env) = test_env();
    fs::create_dir_all(install_dir(&env)).unwrap();

    relaunch_from_temp_for_uninstall_with(
        &mut env,
        &[OsString::from("--uninstall"), OsString::from("--quiet")],
    )
    .unwrap();

    assert_eq!(env.processes.dir_deletes, vec![install_dir(&env)]);
}

#[test]
fn relaunch_falls_back_when_the_temp_copy_exits_during_startup() {
    let (_root, mut env) = test_env();
    env.processes.spawn_outcome = SpawnOutcome::Exited { code: 5 };
    let original = vec![OsString::from("--uninstall"), OsString::from("--quiet")];

    let error = relaunch_from_temp_for_uninstall_with(&mut env, &original).unwrap_err();

    assert!(error.to_string().contains('5'));
    assert_eq!(env.processes.dir_deletes.len(), 1);
    let dir = &env.processes.dir_deletes[0];
    assert!(dir.starts_with(&env.temp));
    assert!(dir.join("castlight-setup.exe").is_file());
    let log = fs::read_to_string(env.temp.join("castlight-setup.log")).unwrap();
    assert!(log.contains("falling back to uninstalling in place"));
}

#[test]
fn relaunch_falls_back_when_the_temp_copy_cannot_be_started() {
    let (_root, mut env) = test_env();
    env.processes.fail_spawns = true;

    let error = relaunch_from_temp_for_uninstall_with(
        &mut env,
        &[OsString::from("--uninstall"), OsString::from("--quiet")],
    )
    .unwrap_err();

    assert!(error.to_string().contains("simulated spawn failure"));
    assert_eq!(env.processes.dir_deletes.len(), 1);
    assert!(env.processes.dir_deletes[0].starts_with(&env.temp));
}

#[cfg(windows)]
#[test]
fn cleanup_script_retries_a_few_times() {
    let script = crate::platform::cleanup_script(Path::new(r"C:\Temp\Castlight-Uninstall-1"));
    assert!(script.contains("for /L %i in (1,1,5)"));
    assert!(script.contains(r#"rmdir /s /q "C:\Temp\Castlight-Uninstall-1""#));
}

#[test]
fn cleanup_dir_argument_is_parsed() {
    let args = [
        OsString::from("--uninstall"),
        OsString::from("--cleanup-dir"),
        OsString::from(r"C:\Temp\Castlight-Uninstall-1"),
        OsString::from("--quiet"),
    ];
    assert_eq!(
        parse_cleanup_dir(args.into_iter()),
        Some(PathBuf::from(r"C:\Temp\Castlight-Uninstall-1"))
    );
    assert_eq!(
        parse_cleanup_dir([OsString::from("--quiet")].into_iter()),
        None
    );
    assert_eq!(
        parse_cleanup_dir([OsString::from("--cleanup-dir")].into_iter()),
        None
    );
}
