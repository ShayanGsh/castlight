//! Shared app state and the commands the frontend calls.

use crate::saver::Saver;
use crate::settings::{LoadedSettings, Settings};
use castlight_core::{Driver, FrameListener, Scene, Status};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};
use tauri::{AppHandle, Emitter, Runtime};

/// Latest connection state of the lighting device.
#[derive(Debug, Clone, Serialize)]
pub struct DeviceStatus {
    pub connected: bool,
    /// Whether Castlight can drive the detected model.
    pub supported: bool,
    pub detail: String,
    /// Stable model id (e.g. `quadcast2`); `None` while no mic is detected.
    pub model: Option<String>,
    /// Human-readable model name, for the app's title and preview.
    pub model_name: Option<String>,
}

impl Default for DeviceStatus {
    fn default() -> Self {
        DeviceStatus {
            connected: false,
            supported: false,
            detail: "Starting…".into(),
            model: None,
            model_name: None,
        }
    }
}

impl From<Status> for DeviceStatus {
    fn from(status: Status) -> Self {
        match status {
            Status::Connected { path, model } => DeviceStatus {
                connected: true,
                supported: true,
                detail: path,
                model: Some(model.id().to_owned()),
                model_name: Some(model.name().to_owned()),
            },
            Status::Unsupported { model } => DeviceStatus {
                connected: false,
                supported: false,
                detail: format!("{} is not supported yet", model.name()),
                model: Some(model.id().to_owned()),
                model_name: Some(model.name().to_owned()),
            },
            Status::Disconnected { reason } => DeviceStatus {
                connected: false,
                supported: false,
                detail: reason,
                model: None,
                model_name: None,
            },
        }
    }
}

/// Payload of the `levels` preview event, in the same `[bottom, top]` order as
/// the driver's per-frame levels.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct Levels {
    pub bottom: u8,
    pub top: u8,
}

/// What the frontend gets from `get_state`.
#[derive(Debug, Clone, Serialize)]
pub struct StateDto {
    pub top: u8,
    pub bottom: u8,
    pub connected: bool,
    pub supported: bool,
    pub detail: String,
    pub model: Option<String>,
    pub model_name: Option<String>,
    /// Whether Castlight may check for updates automatically.
    pub check_updates: bool,
}

/// Everything the app keeps for its lifetime.
pub struct AppState {
    saver: Saver,
    inner: Mutex<Inner>,
}

struct Inner {
    settings: Settings,
    /// The tray's "Lights off" holds the device dark without touching
    /// `settings`, so unchecking it can restore the user's scene.
    lights_off: bool,
    status: DeviceStatus,
    driver: Option<Driver>,
    /// Version this launch replaced, for the one-time note.
    updated: Option<String>,
}

impl AppState {
    pub fn new(config_dir: PathBuf, loaded: LoadedSettings) -> Self {
        // The next save would replace a file this build could not parse, so
        // keep it aside first.
        if loaded.corrupt {
            Settings::quarantine_corrupt(&config_dir);
        }

        let running = crate::updater::current_version();
        let mut settings = loaded.settings.clamped();
        // A file without the field means an older Castlight ran, while no file
        // at all is a fresh install that must stay quiet.
        let last_run = match (loaded.file_existed, settings.last_run_version.as_deref()) {
            (false, _) => crate::updated::LastRun::FreshInstall,
            (true, None) => crate::updated::LastRun::NoVersion,
            (true, Some(stored)) => crate::updated::LastRun::Version(stored),
        };
        let updated = crate::updated::updated_note(last_run, running);

        // Remember the version that started, so the note is one-time. A first
        // install stores it without announcing anything.
        let changed = settings.last_run_version.as_deref() != Some(running);
        settings.last_run_version = Some(running.to_owned());

        let saver = Saver::start(config_dir);
        if changed {
            saver.schedule(settings.clone());
        }

        AppState {
            saver,
            inner: Mutex::new(Inner {
                settings,
                lights_off: false,
                status: DeviceStatus::default(),
                driver: None,
                updated,
            }),
        }
    }

    /// The driver thread reports through this, so never panic on poisoning.
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn snapshot(&self) -> StateDto {
        let inner = self.lock();
        // The old two-slider UI only understands plain levels, so it sees each
        // zone's peak. `get_scene` has the full picture.
        let [bottom, top] = inner.settings.scene.peak_levels();
        StateDto {
            top,
            bottom,
            connected: inner.status.connected,
            supported: inner.status.supported,
            detail: inner.status.detail.clone(),
            model: inner.status.model.clone(),
            model_name: inner.status.model_name.clone(),
            check_updates: inner.settings.check_updates,
        }
    }

    pub fn scene(&self) -> Scene {
        self.lock().settings.scene
    }

    pub fn attach_driver(&self, driver: Driver) {
        self.lock().driver = Some(driver);
    }

    pub fn set_status(&self, status: DeviceStatus) {
        self.lock().status = status;
    }

    /// Install a listener that forwards every sent frame to the preview, or
    /// remove it with `None` when the window is gone.
    pub fn set_preview<R: Runtime>(&self, app: Option<AppHandle<R>>) {
        let listener: Option<FrameListener> = app.map(|app| {
            Box::new(move |[bottom, top]: [u8; 2]| {
                if let Err(e) = app.emit("levels", Levels { bottom, top }) {
                    eprintln!("preview: could not emit levels: {e}");
                }
            }) as FrameListener
        });

        let inner = self.lock();
        if let Some(driver) = &inner.driver {
            driver.set_frame_listener(listener);
        }
    }

    /// Take the version to announce once, after an update replaced the app.
    ///
    /// The note belongs to one window: closing that window (or dismissing the
    /// banner) must not let the next one show it again.
    pub fn take_updated_note(&self) -> Option<String> {
        self.lock().updated.take()
    }

    /// Apply a scene to the device, keep it in memory and persist it.
    ///
    /// The device sees every change at once; the file is only written once the
    /// scene has been quiet for a moment (see [`Saver`]).
    pub fn set_scene(&self, scene: Scene) -> Result<(), String> {
        let scene = scene.clamped();

        let settings = {
            let mut inner = self.lock();
            inner.settings.scene = scene;
            // While "Lights off" is checked the device stays dark; the new
            // scene is kept and restored when it is unchecked again.
            if !inner.lights_off {
                if let Some(driver) = &inner.driver {
                    driver.set_scene(scene);
                }
            }
            inner.settings.clone()
        };

        self.saver.schedule(settings);
        Ok(())
    }

    /// Apply plain levels, as the original two-slider UI does.
    pub fn update_lighting(&self, top: u8, bottom: u8) -> Result<(), String> {
        self.set_scene(Scene::solid(top, bottom))
    }

    pub fn lights_off(&self) -> bool {
        self.lock().lights_off
    }

    /// Hold the device dark (`off`) or restore the saved scene.
    pub fn set_lights_off(&self, off: bool) {
        let mut inner = self.lock();
        inner.lights_off = off;
        // A plain black scene wins over every effect; restoring brings back
        // whatever the user had, including the built-in wave.
        let scene = if off {
            Scene::solid(0, 0)
        } else {
            inner.settings.scene
        };
        if let Some(driver) = &inner.driver {
            driver.set_scene(scene);
        }
    }

    /// Whether the automatic update check is enabled.
    pub fn check_updates_enabled(&self) -> bool {
        self.lock().settings.check_updates
    }

    /// Remember the user's update preference and persist it.
    pub fn set_check_updates(&self, enabled: bool) {
        let settings = {
            let mut inner = self.lock();
            inner.settings.check_updates = enabled;
            inner.settings.clone()
        };
        self.saver.schedule(settings);
    }

    /// Record when an update check last ran, for the settings JSON.
    pub fn note_update_check(&self, epoch: u64) {
        let settings = {
            let mut inner = self.lock();
            inner.settings.last_update_check = Some(epoch);
            inner.settings.clone()
        };
        self.saver.schedule(settings);
    }

    /// Write settings that are still waiting for the debounce timer.
    pub fn flush_settings(&self) {
        self.saver.flush();
    }

    /// Stop the driver outside the lock: stopping joins the driver thread, and
    /// that thread may be waiting for the lock to report its final status.
    pub fn stop_driver(&self) {
        let driver = self.lock().driver.take();
        if let Some(driver) = driver {
            driver.stop();
        }
    }
}

#[tauri::command]
pub fn get_state(state: tauri::State<'_, AppState>) -> StateDto {
    state.snapshot()
}

#[tauri::command]
pub fn set_lighting(state: tauri::State<'_, AppState>, top: u8, bottom: u8) -> Result<(), String> {
    state.update_lighting(top, bottom)
}

#[tauri::command]
pub fn get_scene(state: tauri::State<'_, AppState>) -> Scene {
    state.scene()
}

#[tauri::command]
pub fn set_scene(state: tauri::State<'_, AppState>, scene: Scene) -> Result<(), String> {
    state.set_scene(scene)
}

#[tauri::command]
pub fn get_updated_note(state: tauri::State<'_, AppState>) -> Option<String> {
    state.take_updated_note()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicU32, Ordering};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let dir = std::env::temp_dir().join(format!(
                "castlight-commands-test-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }

        fn path(&self) -> &std::path::Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_updated_note_is_reported_only_once() {
        let dir = TempDir::new();
        // A file from an older build stores no version, so this launch is newer.
        fs::write(Settings::path(dir.path()), br#"{ "top": 10 }"#).unwrap();
        let loaded = Settings::load(dir.path());
        let state = AppState::new(dir.path().to_path_buf(), loaded);

        let note = state.take_updated_note();
        assert_eq!(note.as_deref(), Some(crate::updater::current_version()));
        assert_eq!(state.take_updated_note(), None);
    }

    #[test]
    fn a_corrupt_file_is_kept_before_the_first_save() {
        let dir = TempDir::new();
        fs::write(Settings::path(dir.path()), b"{ not json").unwrap();
        let loaded = Settings::load(dir.path());
        assert!(loaded.corrupt);

        let state = AppState::new(dir.path().to_path_buf(), loaded);
        state.flush_settings();

        assert!(!Settings::load(dir.path()).corrupt);
        assert_eq!(
            fs::read(dir.path().join(crate::settings::BAD_FILE_NAME)).unwrap(),
            b"{ not json"
        );
        assert_eq!(
            Settings::load(dir.path()).settings.scene,
            Settings::default().scene
        );
    }
}
