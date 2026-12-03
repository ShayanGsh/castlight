//! Install and uninstall engine for the Castlight desktop app.
//!
//! This crate is a library only: the setup UI lives in a separate binary. It
//! writes the application payload (and, for GNU builds, the optional
//! `WebView2Loader.dll`) under `%LOCALAPPDATA%\Programs\Castlight`, installs a
//! copy of the setup executable as the uninstaller, creates the
//! Start menu and optional desktop shortcuts, and maintains the per-user
//! uninstall entry and autostart value.
//!
//! All operating-system access goes through the [`Env`] trait. [`install`] and
//! [`uninstall`] use the real environment ([`RealEnv`]); the `*_with` variants
//! accept any [`Env`] implementation, which is how the unit tests run without
//! touching the real registry or the user's profile folders.
//!
//! # Autostart
//!
//! The app uses `tauri-plugin-autostart`, which on Windows writes the value
//! `Castlight` under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.
//! This crate writes the same value name with a quoted executable path so it
//! works when the path contains spaces; the plugin only checks that the value
//! exists (and that Task Manager has not disabled it), so both forms are
//! recognised by the installer and the tray checkbox alike.

#![warn(missing_docs)]

mod engine;
mod env;
mod platform;

#[cfg(test)]
mod tests;

pub use engine::{
    autostart_command, desktop_shortcut_exists_with, install, install_with,
    installed_app_path_with, installed_setup_path_with, installed_version, installed_version_with,
    relaunch_from_temp_for_uninstall, relaunch_from_temp_for_uninstall_with,
    start_with_windows_enabled_with, uninstall, uninstall_leftovers_with, uninstall_with,
    InstallInfo, InstallOptions, Step, APP_EXE_NAME, CLEANUP_DIR_ARG, QUIET_ARG, RUN_KEY,
    RUN_VALUE, STARTUP_APPROVED_KEY, UNINSTALL_ARG, UNINSTALL_KEY, WEBVIEW2_LOADER_NAME,
};
pub use env::{Env, Processes, RealEnv, Registry, Shortcuts, SpawnOutcome};
pub use platform::PlatformProcesses;

/// Errors returned by the installer engine.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A filesystem or process operation failed.
    #[error(transparent)]
    Io(#[from] std::io::Error),
    /// Creating or configuring a shortcut failed.
    #[error("shortcut error: {0}")]
    Shortcut(String),
    /// Running a helper process failed.
    #[error("process error: {0}")]
    Process(String),
    /// A registry entry written by the install could not be read back.
    #[error("verification failed: {0}")]
    Verification(String),
    /// The operation is not supported on this platform.
    #[error("unsupported on this platform")]
    Unsupported,
    /// A standard user folder could not be located.
    #[error("could not locate system folder: {0}")]
    MissingFolder(&'static str),
}

/// Result alias used throughout the crate.
pub type Result<T> = std::result::Result<T, Error>;
