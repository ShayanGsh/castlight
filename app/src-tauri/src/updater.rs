//! Quiet, signed update checks and installs.
//!
//! The backend asks GitHub for the latest release, compares its tag with this
//! build's version, and only considers an update when both release assets are
//! present under their exact names. Downloading keeps the files in a temporary
//! folder until the detached `.sig` file verifies against the public key
//! compiled into this binary. Only then does the setup run.
//!
//! Nothing here touches the microphone or the window. The scheduler runs in its
//! own thread, and every state change is also pushed as the `update-status`
//! event for the frontend.

use std::fs;
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use castlight_sign::verify_signature_file;
use semver::Version;
use serde::{Deserialize, Serialize};
#[cfg(not(windows))]
use tauri::Runtime;
use tauri::{AppHandle, Emitter, Manager, State};
#[cfg(not(windows))]
use tauri_plugin_opener::OpenerExt;

use crate::commands::AppState;
use crate::tray;

/// Public key shipped with the release. A placeholder means the build cannot
/// verify updates, so it never downloads one.
pub const PUBLIC_KEY: &str = include_str!("../../../crates/castlight-sign/update-public-key.txt");

/// Latest release endpoint. No authentication is used.
const RELEASE_URL: &str = "https://api.github.com/repos/ShayanGsh/castlight/releases/latest";
/// The human-facing release page, opened when a platform cannot install in place.
#[cfg(not(windows))]
pub const RELEASES_URL: &str = "https://github.com/ShayanGsh/castlight/releases/latest";
/// First automatic check after startup.
const FIRST_CHECK: Duration = Duration::from_secs(30);
/// Gap between automatic checks while the app runs.
const CHECK_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);

/// Name prefix of the signed setup asset.
const SETUP_PREFIX: &str = "Castlight-Setup-";
/// Prefix of the temporary folders that hold downloaded updates.
const UPDATE_DIR_PREFIX: &str = "castlight-update-";

/// Returns `true` when `key` is a real, decodable Ed25519 public key.
pub fn key_enables_updates(key: &str) -> bool {
    usable_key(key).is_some()
}

fn usable_key(key: &str) -> Option<&str> {
    let key = key.trim();
    if key.is_empty() || key == "PLACEHOLDER" {
        return None;
    }
    castlight_sign::decode_public_key(key).ok().map(|_| key)
}

/// What the frontend and tray show for the updater.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum UpdateState {
    Idle,
    Checking,
    Available,
    Downloading,
    Ready,
    Error,
}

/// Payload of the `update-status` event.
#[derive(Debug, Clone, Serialize)]
pub struct UpdateStatus {
    pub state: UpdateState,
    /// Whether this build can install the update itself. Elsewhere the UI
    /// offers the release page instead.
    pub can_install: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub progress: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl Default for UpdateStatus {
    fn default() -> Self {
        UpdateStatus {
            state: UpdateState::Idle,
            can_install: cfg!(windows),
            version: None,
            notes: None,
            progress: None,
            error: None,
        }
    }
}

impl UpdateStatus {
    fn error(message: impl Into<String>) -> Self {
        UpdateStatus {
            state: UpdateState::Error,
            error: Some(message.into()),
            ..UpdateStatus::default()
        }
    }
}

/// Whether [`Updater::install`] actually started a setup process.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum InstallOutcome {
    /// This call downloaded the update and spawned the setup.
    Started,
    /// Another install was already running; nothing was started or published.
    AlreadyInstalling,
}

/// One asset on a GitHub release.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Asset {
    pub name: String,
    pub browser_download_url: String,
    #[serde(default)]
    pub size: u64,
}

/// The parts of the latest-release response Castlight uses.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Release {
    pub tag_name: String,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub prerelease: bool,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub assets: Vec<Asset>,
}

/// A newer release whose setup and signature are both published.
#[derive(Debug, Clone)]
struct Available {
    version: String,
    notes: String,
    setup_name: String,
    setup_url: String,
    signature_url: String,
}

/// The HTTP operations the updater needs. Tests supply a fake.
pub trait Http: Send + Sync {
    /// Fetch `url` as text.
    fn get(&self, url: &str, user_agent: &str) -> Result<String, String>;
    /// Download `url` to `dest`, calling `progress(read, total)` as bytes arrive.
    fn download(
        &self,
        url: &str,
        user_agent: &str,
        dest: &Path,
        progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<(), String>;
}

/// The real client: `ureq` over rustls with webpki roots.
struct UreqHttp {
    api: ureq::Agent,
    files: ureq::Agent,
}

impl UreqHttp {
    fn new() -> Self {
        let api = ureq::Agent::config_builder()
            .https_only(true)
            .timeout_global(Some(Duration::from_secs(60)))
            .build()
            .into();
        let files = ureq::Agent::config_builder()
            .https_only(true)
            .timeout_global(Some(Duration::from_secs(10 * 60)))
            .build()
            .into();
        UreqHttp { api, files }
    }
}

impl Http for UreqHttp {
    fn get(&self, url: &str, user_agent: &str) -> Result<String, String> {
        let mut response = self
            .api
            .get(url)
            .header("User-Agent", user_agent)
            .call()
            .map_err(|e| format!("request failed: {e}"))?;
        response
            .body_mut()
            .read_to_string()
            .map_err(|e| format!("could not read the response: {e}"))
    }

    fn download(
        &self,
        url: &str,
        user_agent: &str,
        dest: &Path,
        progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<(), String> {
        let mut response = self
            .files
            .get(url)
            .header("User-Agent", user_agent)
            .call()
            .map_err(|e| format!("download failed: {e}"))?;
        let total = response.body().content_length();

        let mut file = fs::File::create(dest)
            .map_err(|e| format!("could not create {}: {e}", dest.display()))?;
        let mut reader = response.body_mut().as_reader();
        let mut buffer = [0_u8; 64 * 1024];
        let mut read = 0_u64;
        loop {
            let count = reader
                .read(&mut buffer)
                .map_err(|e| format!("download failed: {e}"))?;
            if count == 0 {
                break;
            }
            file.write_all(&buffer[..count])
                .map_err(|e| format!("could not write the update: {e}"))?;
            read += count as u64;
            progress(read, total);
        }
        file.flush()
            .map_err(|e| format!("could not write the update: {e}"))?;
        Ok(())
    }
}

/// Shared updater: status, the last available release and the HTTP client.
#[derive(Clone)]
pub struct Updater {
    inner: Arc<Inner>,
}

struct Inner {
    key: String,
    /// `None` until the first check needs the network. A build without a
    /// usable key never builds the agents at all.
    http: Mutex<Option<Arc<dyn Http>>>,
    status: Mutex<UpdateStatus>,
    available: Mutex<Option<Available>>,
    checking: Mutex<()>,
    installing: Mutex<()>,
    installing_now: AtomicBool,
}

impl Updater {
    /// Build the updater for this binary.
    pub fn new() -> Self {
        if !key_enables_updates(PUBLIC_KEY) {
            eprintln!(
                "update: updates are disabled (the update public key is missing or a placeholder)"
            );
        }
        Updater {
            inner: Arc::new(Inner {
                key: PUBLIC_KEY.to_owned(),
                http: Mutex::new(None),
                status: Mutex::new(UpdateStatus::default()),
                available: Mutex::new(None),
                checking: Mutex::new(()),
                installing: Mutex::new(()),
                installing_now: AtomicBool::new(false),
            }),
        }
    }

    #[cfg(test)]
    fn with(key: String, http: Arc<dyn Http>) -> Self {
        Updater {
            inner: Arc::new(Inner {
                key,
                http: Mutex::new(Some(http)),
                status: Mutex::new(UpdateStatus::default()),
                available: Mutex::new(None),
                checking: Mutex::new(()),
                installing: Mutex::new(()),
                installing_now: AtomicBool::new(false),
            }),
        }
    }

    /// Current state, for a window that was just built.
    pub fn status(&self) -> UpdateStatus {
        self.inner.status().clone()
    }

    fn publish(&self, status: UpdateStatus, emit: &dyn Fn(&UpdateStatus)) {
        *self.inner.status() = status.clone();
        emit(&status);
    }

    /// Check for a newer release. `manual` checks surface errors; scheduled
    /// checks stay quiet and leave the previous status alone.
    pub fn check(&self, manual: bool, emit: &dyn Fn(&UpdateStatus)) -> UpdateStatus {
        if !key_enables_updates(&self.inner.key) {
            if manual {
                let status = UpdateStatus::error("Updates are not available in this build.");
                self.publish(status.clone(), emit);
                return status;
            }
            return self.status();
        }
        let Ok(_checking) = self.inner.checking.try_lock() else {
            return self.status();
        };
        // Do not let a scheduled or manual check overwrite download progress.
        if self.inner.installing_now.load(Ordering::SeqCst) {
            return self.status();
        }

        let previous = self.status();
        self.publish(
            UpdateStatus {
                state: UpdateState::Checking,
                ..UpdateStatus::default()
            },
            emit,
        );

        let http = self.inner.http();
        let user_agent = format!("castlight/{}", current_version());
        let fetched = http
            .get(RELEASE_URL, &user_agent)
            .and_then(|json| {
                serde_json::from_str::<Release>(&json)
                    .map_err(|e| format!("invalid release response: {e}"))
            })
            .map(|release| update_from_release(&release, current_version()));

        match fetched {
            Ok(Some(available)) => {
                if self.inner.installing_now.load(Ordering::SeqCst) {
                    return self.status();
                }
                *self.inner.available() = Some(available.clone());
                let status = UpdateStatus {
                    state: UpdateState::Available,
                    version: Some(available.version),
                    notes: Some(available.notes),
                    ..UpdateStatus::default()
                };
                self.publish(status.clone(), emit);
                status
            }
            Ok(None) => {
                if self.inner.installing_now.load(Ordering::SeqCst) {
                    return self.status();
                }
                *self.inner.available() = None;
                let status = UpdateStatus::default();
                self.publish(status.clone(), emit);
                status
            }
            Err(error) => {
                eprintln!("update: check failed: {error}");
                if self.inner.installing_now.load(Ordering::SeqCst) {
                    return self.status();
                }
                if manual {
                    let status = UpdateStatus::error("Could not check for updates.");
                    self.publish(status.clone(), emit);
                    status
                } else {
                    // A quiet failure must not leave the window on "Checking…".
                    let status = if previous.state == UpdateState::Checking {
                        UpdateStatus::default()
                    } else {
                        previous
                    };
                    self.publish(status.clone(), emit);
                    status
                }
            }
        }
    }

    /// Download, verify and start the setup. Returns only after the setup has
    /// been spawned; the caller is expected to stop the driver, flush settings
    /// and exit.
    pub(crate) fn install(&self, emit: &dyn Fn(&UpdateStatus)) -> Result<InstallOutcome, String> {
        if !key_enables_updates(&self.inner.key) {
            let message = "Updates are not available in this build.";
            let status = UpdateStatus::error(message);
            self.publish(status, emit);
            return Err(message.to_owned());
        }
        let Ok(_installing) = self.inner.installing.try_lock() else {
            // A second click must not quit the app: the first install owns the
            // setup process and the exit. Do not publish an error state either.
            return Ok(InstallOutcome::AlreadyInstalling);
        };
        let Some(available) = self.inner.available().clone() else {
            let message = "No update is ready to install.";
            let status = UpdateStatus::error(message);
            self.publish(status, emit);
            return Err(message.to_owned());
        };

        self.inner.installing_now.store(true, Ordering::SeqCst);
        let result = self.download_and_run(&available, emit);
        self.inner.installing_now.store(false, Ordering::SeqCst);
        match result {
            Ok(()) => Ok(InstallOutcome::Started),
            Err(error) => {
                eprintln!("update: {error}");
                let status = UpdateStatus {
                    state: UpdateState::Error,
                    version: Some(available.version.clone()),
                    error: Some(error.clone()),
                    ..UpdateStatus::default()
                };
                self.publish(status, emit);
                Err(error)
            }
        }
    }

    fn download_and_run(
        &self,
        available: &Available,
        emit: &dyn Fn(&UpdateStatus),
    ) -> Result<(), String> {
        // Always download into a new, uniquely named directory. Nothing else
        // can be using it, so a later cleanup never has to delete a predictable
        // path that another process may own.
        let dir = create_update_dir(&available.version)?;

        let setup = dir.join(&available.setup_name);
        let signature = dir.join(format!("{}.sig", available.setup_name));
        let http = self.inner.http();
        let user_agent = format!("castlight/{}", current_version());

        let mut last_progress = 255_u8;
        let mut publish_progress = |progress: u8| {
            if progress == last_progress {
                return;
            }
            last_progress = progress;
            self.publish(
                UpdateStatus {
                    state: UpdateState::Downloading,
                    version: Some(available.version.clone()),
                    progress: Some(progress),
                    ..UpdateStatus::default()
                },
                emit,
            );
        };

        let downloaded = http.download(
            &available.setup_url,
            &user_agent,
            &setup,
            &mut |read, total| {
                let percent = match total {
                    Some(total) if total > 0 => ((read * 90) / total).min(90) as u8,
                    _ => 0,
                };
                publish_progress(percent);
            },
        );
        if let Err(error) = downloaded {
            let _ = fs::remove_dir_all(&dir);
            return Err(error);
        }

        publish_progress(92);
        if let Err(error) = http.download(
            &available.signature_url,
            &user_agent,
            &signature,
            &mut |_, _| {},
        ) {
            let _ = fs::remove_dir_all(&dir);
            return Err(error);
        }
        publish_progress(98);

        if !verify_download(&self.inner.key, &setup, &signature) {
            let _ = fs::remove_dir_all(&dir);
            return Err("The update signature could not be verified.".to_owned());
        }

        publish_progress(100);
        spawn_setup(&setup).map_err(|e| {
            let _ = fs::remove_dir_all(&dir);
            format!("could not start the update: {e}")
        })?;

        self.publish(
            UpdateStatus {
                state: UpdateState::Ready,
                version: Some(available.version.clone()),
                progress: Some(100),
                ..UpdateStatus::default()
            },
            emit,
        );
        Ok(())
    }
}

impl Inner {
    fn status(&self) -> MutexGuard<'_, UpdateStatus> {
        self.status.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn available(&self) -> MutexGuard<'_, Option<Available>> {
        self.available
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Returns the HTTP client, building the `ureq` agents the first time an
    /// enabled updater actually needs the network.
    fn http(&self) -> Arc<dyn Http> {
        let mut http = self.http.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(existing) = http.as_ref() {
            return Arc::clone(existing);
        }
        let created: Arc<dyn Http> = Arc::new(UreqHttp::new());
        *http = Some(Arc::clone(&created));
        created
    }
}

/// Returns `true` when `candidate` is a plain semver version newer than
/// `current`. Garbage, missing tags and prereleases never win.
pub fn is_newer(candidate: &str, current: &str) -> bool {
    let Ok(candidate) = parse_tag(candidate) else {
        return false;
    };
    let Ok(current) = Version::parse(current.trim()) else {
        return false;
    };
    candidate.pre.is_empty() && candidate.cmp_precedence(&current).is_gt()
}

fn parse_tag(tag: &str) -> Result<Version, semver::Error> {
    Version::parse(tag.trim().trim_start_matches('v'))
}

/// Pick the setup and signature assets for `version`, ignoring anything else.
fn choose_assets<'a>(assets: &'a [Asset], version: &Version) -> Option<(&'a Asset, &'a Asset)> {
    let setup_name = format!("{SETUP_PREFIX}{version}.exe");
    let signature_name = format!("{setup_name}.sig");
    let setup = assets.iter().find(|asset| asset.name == setup_name)?;
    let signature = assets.iter().find(|asset| asset.name == signature_name)?;
    Some((setup, signature))
}

/// The newer release, when the tag is usable and both assets exist.
fn update_from_release(release: &Release, current: &str) -> Option<Available> {
    if release.draft || release.prerelease {
        return None;
    }
    let version = parse_tag(&release.tag_name).ok()?;
    if !version.pre.is_empty() || !is_newer(&version.to_string(), current) {
        return None;
    }
    let (setup, signature) = choose_assets(&release.assets, &version)?;
    Some(Available {
        version: version.to_string(),
        notes: release
            .body
            .as_deref()
            .map(str::trim)
            .unwrap_or_default()
            .to_owned(),
        setup_name: setup.name.clone(),
        setup_url: setup.browser_download_url.clone(),
        signature_url: signature.browser_download_url.clone(),
    })
}

/// Verify a downloaded setup and its detached `.sig` file.
pub fn verify_download(public_key: &str, setup: &Path, signature: &Path) -> bool {
    let Ok(bytes) = fs::read(setup) else {
        return false;
    };
    let Ok(contents) = fs::read_to_string(signature) else {
        return false;
    };
    verify_signature_file(public_key, &bytes, &contents)
}

pub(crate) fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// Creates a new, uniquely named download directory under `%TEMP%`.
fn create_update_dir(version: &str) -> Result<PathBuf, String> {
    create_update_dir_in(&std::env::temp_dir(), version)
}

fn create_update_dir_in(parent: &Path, version: &str) -> Result<PathBuf, String> {
    for _ in 0..16 {
        let dir = parent.join(format!(
            "{UPDATE_DIR_PREFIX}{version}-{}",
            unique_update_suffix()
        ));
        match fs::create_dir(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("could not create {}: {e}", dir.display())),
        }
    }
    Err(format!(
        "could not create a fresh update directory in {}",
        parent.display()
    ))
}

fn unique_update_suffix() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or(0);
    format!(
        "{:x}-{nanos:x}-{:x}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

/// Removes update download folders left behind by earlier runs.
fn cleanup_old_downloads() {
    cleanup_old_downloads_in(&std::env::temp_dir());
}

fn cleanup_old_downloads_in(parent: &Path) {
    let Ok(entries) = fs::read_dir(parent) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if !name.starts_with(UPDATE_DIR_PREFIX) {
            continue;
        }
        let path = entry.path();
        let Ok(metadata) = fs::symlink_metadata(&path) else {
            continue;
        };
        if !metadata.is_dir() || is_reparse_point(&metadata) {
            continue;
        }
        if let Err(e) = fs::remove_dir_all(&path) {
            eprintln!(
                "update: could not remove the old download {}: {e}",
                path.display()
            );
        }
    }
}

fn is_reparse_point(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt as _;
        metadata.file_attributes() & 0x0400 != 0
    }
    #[cfg(not(windows))]
    {
        metadata.file_type().is_symlink()
    }
}

#[cfg(windows)]
fn spawn_setup(setup: &Path) -> std::io::Result<std::process::Child> {
    use std::os::windows::process::CommandExt as _;
    /// Do not create a console window for the detached setup.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    std::process::Command::new(setup)
        .args(["--update", "--quiet", "--relaunch"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
}

#[cfg(not(windows))]
fn spawn_setup(setup: &Path) -> std::io::Result<std::process::Child> {
    std::process::Command::new(setup)
        .args(["--update", "--quiet", "--relaunch"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
}

fn emit_status(app: &AppHandle, status: &UpdateStatus) {
    if let Err(e) = app.emit("update-status", status) {
        eprintln!("update: could not emit update-status: {e}");
    }
}

/// Runs the automatic checks in the background. The first one is 30 seconds
/// after startup, later ones once a day, and only while the setting is on.
pub fn spawn_scheduler(app: AppHandle) {
    let spawned = std::thread::Builder::new()
        .name("castlight-updater".into())
        .spawn(move || {
            // Old downloads belong to earlier installs, never to this run.
            cleanup_old_downloads();
            std::thread::sleep(FIRST_CHECK);
            loop {
                let enabled = app
                    .try_state::<AppState>()
                    .map(|state| state.check_updates_enabled())
                    .unwrap_or(false);
                if enabled {
                    let updater = app.state::<Updater>().inner().clone();
                    let handle = app.clone();
                    let status = updater.check(false, &|status| emit_status(&handle, status));
                    if let Some(state) = app.try_state::<AppState>() {
                        state.note_update_check(now_epoch());
                    }
                    tray::sync_update(&app, &status);
                }
                std::thread::sleep(CHECK_INTERVAL);
            }
        });
    if let Err(e) = spawned {
        eprintln!("update: could not start the update scheduler: {e}");
    }
}

fn now_epoch() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0)
}

/// Start an install in the background, then stop the driver, flush settings
/// and let the app exit so the setup can replace it.
fn spawn_install(app: AppHandle, updater: Updater) {
    // No second install can be started while this one runs, so take the
    // update item out of the tray for the whole download and install.
    tray::hide_update(&app);
    let spawned = std::thread::Builder::new()
        .name("castlight-update-install".into())
        .spawn(move || {
            let handle = app.clone();
            match updater.install(&|status| emit_status(&handle, status)) {
                // Only the thread that actually spawned the setup may quit the
                // app; a second click reports AlreadyInstalling.
                Ok(InstallOutcome::Started) => {
                    if let Some(state) = app.try_state::<AppState>() {
                        state.stop_driver();
                        state.flush_settings();
                    }
                    crate::request_quit();
                    app.exit(0);
                }
                Ok(InstallOutcome::AlreadyInstalling) => {}
                Err(_) => {}
            }
        });
    if let Err(e) = spawned {
        eprintln!("update: could not start the installer: {e}");
    }
}

/// Called by the tray's update item. Windows installs in place; elsewhere the
/// item opens the release page so nothing is downloaded for an unusable setup.
pub fn install_from_app(app: &AppHandle) {
    #[cfg(windows)]
    if let Some(updater) = app.try_state::<Updater>() {
        spawn_install(app.clone(), updater.inner().clone());
    }
    #[cfg(not(windows))]
    open_release_page(app);
}

/// Open the latest release page in the user's browser.
#[cfg(not(windows))]
pub fn open_release_page<R: Runtime>(app: &AppHandle<R>) {
    if let Err(e) = app.opener().open_url(RELEASES_URL, None::<&str>) {
        eprintln!("update: could not open the release page: {e}");
    }
}

/// Runs the manual check off the UI thread, updating the window and tray when
/// it finishes.
fn spawn_check(app: AppHandle, updater: Updater) {
    let spawned = std::thread::Builder::new()
        .name("castlight-update-check".into())
        .spawn(move || {
            let handle = app.clone();
            let status = updater.check(true, &|status| emit_status(&handle, status));
            if let Some(state) = app.try_state::<AppState>() {
                state.note_update_check(now_epoch());
            }
            tray::sync_update(&app, &status);
        });
    if let Err(e) = spawned {
        eprintln!("update: could not start the update check: {e}");
    }
}

#[tauri::command]
pub fn get_update_status(updater: State<'_, Updater>) -> UpdateStatus {
    updater.status()
}

#[tauri::command]
pub fn check_for_updates(app: AppHandle, updater: State<'_, Updater>) {
    spawn_check(app, updater.inner().clone());
}

#[tauri::command]
pub fn install_update(app: AppHandle, updater: State<'_, Updater>) -> Result<(), String> {
    if !cfg!(windows) {
        return Err("Installing updates is not supported on this platform.".to_owned());
    }
    if !key_enables_updates(&updater.inner.key) {
        return Err("Updates are not available in this build.".to_owned());
    }
    spawn_install(app, updater.inner().clone());
    Ok(())
}

#[tauri::command]
pub fn set_check_updates(state: State<'_, AppState>, enabled: bool) {
    state.set_check_updates(enabled);
}

#[tauri::command]
pub fn get_app_version() -> &'static str {
    current_version()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::mpsc;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let dir = std::env::temp_dir().join(format!(
                "castlight-update-test-{name}-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    struct FakeHttp {
        release: String,
        files: HashMap<String, Vec<u8>>,
    }

    impl Http for FakeHttp {
        fn get(&self, _url: &str, _user_agent: &str) -> Result<String, String> {
            Ok(self.release.clone())
        }

        fn download(
            &self,
            url: &str,
            _user_agent: &str,
            dest: &Path,
            progress: &mut dyn FnMut(u64, Option<u64>),
        ) -> Result<(), String> {
            let bytes = self
                .files
                .get(url)
                .ok_or_else(|| format!("no fake file for {url}"))?;
            fs::write(dest, bytes).map_err(|e| e.to_string())?;
            progress(bytes.len() as u64, Some(bytes.len() as u64));
            Ok(())
        }
    }

    fn asset(name: &str) -> Asset {
        Asset {
            name: name.to_owned(),
            browser_download_url: format!("https://example.invalid/{name}"),
            size: 1,
        }
    }

    fn release_with(assets: Vec<Asset>, version: &str) -> Release {
        Release {
            tag_name: format!("v{version}"),
            draft: false,
            prerelease: false,
            body: Some("A calmer night.\n".to_owned()),
            assets,
        }
    }

    fn fake_release(version: &str) -> FakeHttp {
        let setup_name = format!("{SETUP_PREFIX}{version}.exe");
        let setup_url = format!("https://example.invalid/{setup_name}");
        let signature_url = format!("https://example.invalid/{setup_name}.sig");
        let mut files = HashMap::new();
        files.insert(setup_url.clone(), b"setup bytes".to_vec());
        files.insert(signature_url.clone(), b"signature bytes".to_vec());
        let release = release_with(
            vec![
                Asset {
                    name: setup_name.clone(),
                    browser_download_url: setup_url,
                    size: 11,
                },
                Asset {
                    name: format!("{setup_name}.sig"),
                    browser_download_url: signature_url,
                    size: 15,
                },
            ],
            version,
        );
        FakeHttp {
            release: serde_json::to_string(&release).unwrap(),
            files,
        }
    }

    #[test]
    fn version_comparison_handles_normal_and_bad_tags() {
        assert!(is_newer("v0.2.0", "0.1.0"));
        assert!(is_newer("0.10.0", "0.9.0"));
        assert!(!is_newer("v0.1.0", "0.1.0"));
        assert!(!is_newer("v0.0.9", "0.1.0"));
        assert!(!is_newer("garbage", "0.1.0"));
        assert!(!is_newer("v0.2.0", "garbage"));
        assert!(!is_newer("v0.2.0-beta.1", "0.1.0"));
    }

    #[test]
    fn update_needs_both_exact_asset_names() {
        let version = Version::parse("0.2.0").unwrap();
        let assets = [
            asset("Castlight-Setup-0.2.0.exe"),
            asset("Castlight-Setup-0.2.0.exe.sig"),
        ];
        let (setup, signature) = choose_assets(&assets, &version).expect("both assets are present");
        assert_eq!(setup.name, "Castlight-Setup-0.2.0.exe");
        assert_eq!(signature.name, "Castlight-Setup-0.2.0.exe.sig");

        assert!(choose_assets(&assets[..1], &version).is_none());
        let wrong = [
            asset("Castlight-Setup-0.2.0.exe"),
            asset("Castlight-Setup-0.2.0.exe.txt"),
        ];
        assert!(choose_assets(&wrong, &version).is_none());
    }

    #[test]
    fn drafts_prereleases_and_missing_assets_are_not_updates() {
        let version = "0.2.0";
        let mut release = release_with(
            vec![
                asset("Castlight-Setup-0.2.0.exe"),
                asset("Castlight-Setup-0.2.0.exe.sig"),
            ],
            version,
        );
        assert!(update_from_release(&release, "0.1.0").is_some());

        release.draft = true;
        assert!(update_from_release(&release, "0.1.0").is_none());
        release.draft = false;

        release.prerelease = true;
        assert!(update_from_release(&release, "0.1.0").is_none());
        release.prerelease = false;

        release.assets.pop();
        assert!(update_from_release(&release, "0.1.0").is_none());
    }

    #[test]
    fn placeholder_key_disables_updates() {
        assert!(!key_enables_updates("PLACEHOLDER"));
        assert!(!key_enables_updates(""));
        assert!(!key_enables_updates("not a base64 key"));

        let pair = castlight_sign::generate_keypair();
        assert!(key_enables_updates(pair.public_key()));
    }

    struct NoHttp;

    impl Http for NoHttp {
        fn get(&self, _url: &str, _user_agent: &str) -> Result<String, String> {
            panic!("a build without a key must not touch the network");
        }

        fn download(
            &self,
            _url: &str,
            _user_agent: &str,
            _dest: &Path,
            _progress: &mut dyn FnMut(u64, Option<u64>),
        ) -> Result<(), String> {
            panic!("a build without a key must not download anything");
        }
    }

    #[test]
    fn placeholder_key_never_checks_or_downloads() {
        let updater = Updater::with("PLACEHOLDER".to_owned(), Arc::new(NoHttp));
        let status = updater.check(true, &|_| {});
        assert_eq!(status.state, UpdateState::Error);
        assert!(updater.install(&|_| {}).is_err());
    }

    #[test]
    fn valid_signature_passes_and_tampering_fails() {
        let dir = TempDir::new("signature");
        let setup = dir.path().join("setup.exe");
        let signature = dir.path().join("setup.exe.sig");
        fs::write(&setup, b"the setup bytes").unwrap();

        let pair = castlight_sign::generate_keypair();
        let signature_b64 = castlight_sign::sign(pair.private_key(), b"the setup bytes").unwrap();
        let contents = castlight_sign::signature_file_contents(&signature_b64).unwrap();
        fs::write(&signature, contents).unwrap();

        assert!(verify_download(pair.public_key(), &setup, &signature));

        fs::write(&setup, b"tampered bytes").unwrap();
        assert!(!verify_download(pair.public_key(), &setup, &signature));
    }

    #[test]
    fn check_uses_the_injected_http_layer() {
        let pair = castlight_sign::generate_keypair();
        let current = Version::parse(current_version()).unwrap();
        let next = format!("{}.{}.0", current.major, current.minor + 1);
        let updater = Updater::with(pair.public_key().to_owned(), Arc::new(fake_release(&next)));
        let status = updater.check(true, &|_| {});

        assert_eq!(status.state, UpdateState::Available);
        assert_eq!(status.version.as_deref(), Some(next.as_str()));
        assert_eq!(status.notes.as_deref(), Some("A calmer night."));
        assert!(updater.status().error.is_none());
    }

    fn next_version() -> String {
        let current = Version::parse(current_version()).unwrap();
        format!("{}.{}.0", current.major, current.minor + 1)
    }

    #[test]
    fn http_client_is_not_built_until_a_check_needs_it() {
        let updater = Updater::new();
        assert!(
            updater.inner.http.lock().unwrap().is_none(),
            "Updater::new must not construct the ureq agents"
        );
    }

    #[test]
    fn a_second_install_click_does_not_claim_it_started() {
        let pair = castlight_sign::generate_keypair();
        let next = next_version();
        let updater = Updater::with(pair.public_key().to_owned(), Arc::new(fake_release(&next)));
        updater.check(true, &|_| {});
        let before = updater.status();
        assert_eq!(before.state, UpdateState::Available);

        // Simulate the first install still holding the lock.
        let _running = updater.inner.installing.lock().unwrap();
        let outcome = updater.install(&|_| {}).unwrap();

        assert_eq!(outcome, InstallOutcome::AlreadyInstalling);
        assert_eq!(updater.status().state, UpdateState::Available);
    }

    struct FailingHttp;

    impl Http for FailingHttp {
        fn get(&self, _url: &str, _user_agent: &str) -> Result<String, String> {
            Err("simulated check failure".to_owned())
        }

        fn download(
            &self,
            _url: &str,
            _user_agent: &str,
            _dest: &Path,
            _progress: &mut dyn FnMut(u64, Option<u64>),
        ) -> Result<(), String> {
            Err("simulated download failure".to_owned())
        }
    }

    #[test]
    fn a_failed_automatic_check_does_not_stay_checking() {
        let pair = castlight_sign::generate_keypair();
        let updater = Updater::with(pair.public_key().to_owned(), Arc::new(FailingHttp));

        let status = updater.check(false, &|_| {});

        assert_ne!(status.state, UpdateState::Checking);
        assert_eq!(status.state, UpdateState::Idle);
        assert_eq!(updater.status().state, UpdateState::Idle);
    }

    #[test]
    fn a_failed_automatic_check_keeps_the_previous_available_status() {
        let pair = castlight_sign::generate_keypair();
        let next = next_version();
        let updater = Updater::with(pair.public_key().to_owned(), Arc::new(fake_release(&next)));
        let available = updater.check(true, &|_| {});
        assert_eq!(available.state, UpdateState::Available);

        *updater.inner.http.lock().unwrap() = Some(Arc::new(FailingHttp));
        let status = updater.check(false, &|_| {});

        assert_eq!(status.state, UpdateState::Available);
        assert_eq!(status.version.as_deref(), Some(next.as_str()));
    }

    struct BlockingHttp {
        release: String,
        entered: Mutex<mpsc::Sender<()>>,
        proceed: Mutex<mpsc::Receiver<()>>,
    }

    impl Http for BlockingHttp {
        fn get(&self, _url: &str, _user_agent: &str) -> Result<String, String> {
            self.entered.lock().unwrap().send(()).unwrap();
            self.proceed.lock().unwrap().recv().unwrap();
            Ok(self.release.clone())
        }

        fn download(
            &self,
            _url: &str,
            _user_agent: &str,
            _dest: &Path,
            _progress: &mut dyn FnMut(u64, Option<u64>),
        ) -> Result<(), String> {
            Err("not used".to_owned())
        }
    }

    #[test]
    fn a_check_that_finishes_during_an_install_does_not_publish() {
        let pair = castlight_sign::generate_keypair();
        let next = next_version();
        let (entered_tx, entered_rx) = mpsc::channel();
        let (proceed_tx, proceed_rx) = mpsc::channel();
        let http = Arc::new(BlockingHttp {
            release: fake_release(&next).release,
            entered: Mutex::new(entered_tx),
            proceed: Mutex::new(proceed_rx),
        });
        let updater = Updater::with(pair.public_key().to_owned(), http);

        let checking = updater.clone();
        let thread = std::thread::spawn(move || checking.check(false, &|_| {}));
        entered_rx.recv().unwrap();
        updater.inner.installing_now.store(true, Ordering::SeqCst);
        proceed_tx.send(()).unwrap();
        let status = thread.join().unwrap();

        assert_ne!(status.state, UpdateState::Available);
        assert_ne!(updater.status().state, UpdateState::Available);
        assert!(updater.status().version.is_none());
    }

    #[test]
    fn update_downloads_use_a_fresh_directory_and_old_ones_are_swept() {
        let temp = TempDir::new("sweep");
        let first = create_update_dir_in(temp.path(), "1.2.3").unwrap();
        let second = create_update_dir_in(temp.path(), "1.2.3").unwrap();
        assert_ne!(first, second);
        assert!(first.is_dir());
        assert!(second.is_dir());

        let unrelated = temp.path().join("unrelated");
        fs::create_dir(&unrelated).unwrap();
        let file = temp.path().join("castlight-update-not-a-directory");
        fs::write(&file, b"keep me").unwrap();

        cleanup_old_downloads_in(temp.path());

        assert!(!first.exists());
        assert!(!second.exists());
        assert!(unrelated.is_dir());
        assert!(file.is_file());
    }

    #[cfg(windows)]
    #[test]
    fn cleanup_skips_reparse_points() {
        let temp = TempDir::new("reparse");
        let target = temp.path().join("target");
        fs::create_dir(&target).unwrap();
        let link = temp.path().join("castlight-update-linked");
        // Creating a directory symlink needs Developer Mode or elevation; the
        // test only runs when Windows allows it.
        if std::os::windows::fs::symlink_dir(&target, &link).is_ok() {
            cleanup_old_downloads_in(temp.path());
            assert!(link.exists(), "the reparse point must not be followed");
            assert!(target.exists());
        }
    }
}
