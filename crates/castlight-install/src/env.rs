//! Environment abstraction used by the install engine.

use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::platform::{PlatformProcesses, PlatformRegistry, PlatformShortcuts};
use crate::{Error, Result};

/// Access to the filesystem roots and OS services used by the installer.
///
/// Implementations for tests can point the roots at temporary directories and
/// use fake registry/process/shortcut backends.
pub trait Env {
    /// `%LOCALAPPDATA%`.
    fn local_app_data(&self) -> &Path;
    /// `%APPDATA%` (the roaming application data folder).
    fn app_data(&self) -> &Path;
    /// The current user's desktop folder.
    fn desktop(&self) -> &Path;
    /// A writable temporary directory.
    fn temp_dir(&self) -> &Path;
    /// Path of the executable currently running (the setup app).
    fn current_exe(&self) -> Result<PathBuf>;
    /// Registry access under `HKEY_CURRENT_USER`.
    fn registry(&mut self) -> &mut dyn Registry;
    /// Shortcut (`.lnk`) creation.
    fn shortcuts(&mut self) -> &mut dyn Shortcuts;
    /// Process control.
    fn processes(&mut self) -> &mut dyn Processes;
}

/// Minimal `HKEY_CURRENT_USER` registry interface.
///
/// Keys are full subkey paths such as
/// `Software\Microsoft\Windows\CurrentVersion\Run`.
pub trait Registry {
    /// Reads a `REG_SZ` value. Returns `Ok(None)` if the key or value is missing.
    fn get_string(&mut self, key: &str, name: &str) -> Result<Option<String>>;
    /// Writes a `REG_SZ` value, creating the key when needed.
    fn set_string(&mut self, key: &str, name: &str, value: &str) -> Result<()>;
    /// Reads a `REG_DWORD` value. Returns `Ok(None)` if the key or value is missing.
    fn get_u32(&mut self, key: &str, name: &str) -> Result<Option<u32>>;
    /// Writes a `REG_DWORD` value, creating the key when needed.
    fn set_u32(&mut self, key: &str, name: &str, value: u32) -> Result<()>;
    /// Reads a `REG_BINARY` value. Returns `Ok(None)` if the key or value is missing.
    fn get_bytes(&mut self, key: &str, name: &str) -> Result<Option<Vec<u8>>>;
    /// Writes a `REG_BINARY` value, creating the key when needed.
    fn set_bytes(&mut self, key: &str, name: &str, value: &[u8]) -> Result<()>;
    /// Deletes a value. Missing keys and values are not an error.
    fn delete_value(&mut self, key: &str, name: &str) -> Result<()>;
    /// Deletes a key and all of its subkeys. Missing keys are not an error.
    fn delete_key(&mut self, key: &str) -> Result<()>;
    /// Returns whether the key exists.
    fn key_exists(&mut self, key: &str) -> Result<bool>;
}

/// Creates `.lnk` shortcuts.
pub trait Shortcuts {
    /// Creates or replaces `link` pointing at `target`.
    ///
    /// `args` is the command line appended after the target (possibly empty),
    /// and `working_dir` is the shortcut's working directory.
    fn create(&mut self, link: &Path, target: &Path, args: &str, working_dir: &Path) -> Result<()>;
}

/// What a detached process did during its startup grace period.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SpawnOutcome {
    /// The process was still running at the deadline.
    #[default]
    Running,
    /// The process had already exited.
    Exited {
        /// Exit code reported by the process.
        code: i32,
    },
}

/// Process control used by install and uninstall.
pub trait Processes {
    /// Terminates every process whose executable file name is `exe_name`
    /// (case-insensitive), then waits up to `timeout` for them to exit.
    ///
    /// Returns `true` when no process with that name is left running, and
    /// `false` when a process could not be opened or was still running at the
    /// deadline.
    fn terminate_by_name(&mut self, exe_name: &str, timeout: Duration) -> Result<bool>;
    /// Runs `exe` with `args` and waits for it to finish.
    ///
    /// Returns an error when the process exits with a non-zero status.
    fn run(&mut self, exe: &Path, args: &[&str]) -> Result<()>;
    /// Runs `exe` with `args` and waits up to `timeout` for it to finish.
    ///
    /// Returns `Ok(true)` when the process exited within `timeout` (with a
    /// zero status) and `Ok(false)` when it was still running at the deadline,
    /// in which case it is left running. The default implementation delegates
    /// to [`Processes::run`] and reports that the process exited.
    fn run_with_timeout(&mut self, exe: &Path, args: &[&str], _timeout: Duration) -> Result<bool> {
        self.run(exe, args)?;
        Ok(true)
    }
    /// Starts `exe` with `args` without waiting and without showing a window.
    fn spawn_detached(&mut self, exe: &Path, args: &[&str]) -> Result<()>;
    /// Starts `exe` with `args` without waiting, then waits up to
    /// `startup_grace` to see whether it survived startup.
    ///
    /// The default implementation delegates to [`Processes::spawn_detached`]
    /// and reports that the process is still running.
    fn spawn_detached_checked(
        &mut self,
        exe: &Path,
        args: &[&str],
        _startup_grace: Duration,
    ) -> Result<SpawnOutcome> {
        self.spawn_detached(exe, args)?;
        Ok(SpawnOutcome::Running)
    }
    /// Schedules deletion of `dir` after the current process has exited.
    fn schedule_dir_delete(&mut self, dir: &Path) -> Result<()>;
    /// Returns whether a process with the given executable file name is
    /// running (case-insensitive). Defaults to `false`, which keeps simple
    /// test backends working; [`crate::RealEnv`] answers from the process list.
    fn is_running(&mut self, _exe_name: &str) -> Result<bool> {
        Ok(false)
    }
}

/// The real environment: the current user's profile and `HKEY_CURRENT_USER`.
pub struct RealEnv {
    local_app_data: PathBuf,
    app_data: PathBuf,
    desktop: PathBuf,
    temp_dir: PathBuf,
    registry: PlatformRegistry,
    processes: PlatformProcesses,
    shortcuts: PlatformShortcuts,
}

impl RealEnv {
    /// Resolves the current user's profile folders and creates the backends.
    #[cfg(windows)]
    pub fn new() -> Result<Self> {
        let local_app_data = dirs::data_local_dir().ok_or(Error::MissingFolder("LocalAppData"))?;
        let app_data = dirs::data_dir().ok_or(Error::MissingFolder("AppData"))?;
        let desktop = dirs::desktop_dir().ok_or(Error::MissingFolder("Desktop"))?;
        Ok(Self {
            local_app_data,
            app_data,
            desktop,
            temp_dir: std::env::temp_dir(),
            registry: PlatformRegistry,
            processes: PlatformProcesses,
            shortcuts: PlatformShortcuts,
        })
    }

    /// Non-Windows targets only provide stubs.
    #[cfg(not(windows))]
    pub fn new() -> Result<Self> {
        Err(Error::Unsupported)
    }
}

impl Env for RealEnv {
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
        &self.temp_dir
    }

    fn current_exe(&self) -> Result<PathBuf> {
        Ok(std::env::current_exe()?)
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
