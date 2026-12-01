//! Shared app state and the commands the frontend calls.

use crate::settings::Settings;
use castlight_core::{Driver, Lighting, Status};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// Latest connection state of the lighting device.
#[derive(Debug, Clone, Serialize)]
pub struct DeviceStatus {
    pub connected: bool,
    pub detail: String,
}

impl Default for DeviceStatus {
    fn default() -> Self {
        DeviceStatus {
            connected: false,
            detail: "Starting…".into(),
        }
    }
}

impl From<Status> for DeviceStatus {
    fn from(status: Status) -> Self {
        match status {
            Status::Connected { path } => DeviceStatus {
                connected: true,
                detail: path,
            },
            Status::Disconnected { reason } => DeviceStatus {
                connected: false,
                detail: reason,
            },
        }
    }
}

/// What the frontend gets from `get_state`.
#[derive(Debug, Clone, Serialize)]
pub struct StateDto {
    pub top: u8,
    pub bottom: u8,
    pub connected: bool,
    pub detail: String,
}

/// Everything the app keeps for its lifetime.
pub struct AppState {
    config_dir: PathBuf,
    inner: Mutex<Inner>,
}

struct Inner {
    settings: Settings,
    status: DeviceStatus,
    driver: Option<Driver>,
}

impl AppState {
    pub fn new(config_dir: PathBuf, settings: Settings) -> Self {
        AppState {
            config_dir,
            inner: Mutex::new(Inner {
                settings: settings.clamped(),
                status: DeviceStatus::default(),
                driver: None,
            }),
        }
    }

    /// The driver thread reports through this, so never panic on poisoning.
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn snapshot(&self) -> StateDto {
        let inner = self.lock();
        StateDto {
            top: inner.settings.top,
            bottom: inner.settings.bottom,
            connected: inner.status.connected,
            detail: inner.status.detail.clone(),
        }
    }

    pub fn attach_driver(&self, driver: Driver) {
        self.lock().driver = Some(driver);
    }

    pub fn set_status(&self, status: DeviceStatus) {
        self.lock().status = status;
    }

    /// Apply levels to the device, keep them in memory and persist them.
    pub fn update_lighting(&self, top: u8, bottom: u8) -> Result<(), String> {
        let lighting = Lighting::new(top, bottom);

        let settings = {
            let mut inner = self.lock();
            inner.settings = Settings {
                top: lighting.top,
                bottom: lighting.bottom,
            };
            if let Some(driver) = &inner.driver {
                driver.set(lighting);
            }
            inner.settings
        };

        settings
            .save(&self.config_dir)
            .map_err(|e| format!("could not save settings: {e}"))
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
