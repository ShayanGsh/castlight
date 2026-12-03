//! Sandboxed [`Env`] used when `CASTLIGHT_SETUP_TEST_ROOT` is set.
//!
//! Every profile root points under the test folder and the registry is a JSON
//! file there, so the whole install/uninstall flow can run without touching
//! the real user profile or `HKEY_CURRENT_USER`. Process actions stay safe:
//! nothing is killed and nothing outside the test root is started. The
//! uninstall relaunch and its cleanup command are real, because the sandbox
//! test has to exercise the temporary copy and the folder deletion.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use castlight_install::{
    Env, Error, PlatformProcesses, Processes, Registry, Result, Shortcuts, SpawnOutcome,
};
use serde::{Deserialize, Serialize};

/// An executable and its arguments that a test observed being started.
pub type SpawnedProcess = (PathBuf, Vec<String>);

/// Environment whose roots all live under one test directory.
pub struct TestEnv {
    local_app_data: PathBuf,
    app_data: PathBuf,
    desktop: PathBuf,
    temp_dir: PathBuf,
    registry: FileRegistry,
    processes: TestProcesses,
    shortcuts: TestShortcuts,
}

impl TestEnv {
    /// Creates the roots under `root` and points the registry at
    /// `root/registry.json`.
    pub fn new(root: PathBuf) -> Result<Self> {
        Self::with_processes(root, false)
    }

    /// Like [`TestEnv::new`], but records detached starts instead of running
    /// them. Used by tests that only need to see what would have started.
    pub fn new_recording(root: PathBuf) -> Result<Self> {
        Self::with_processes(root, true)
    }

    fn with_processes(root: PathBuf, record_only: bool) -> Result<Self> {
        let local_app_data = root.join("LocalAppData");
        let app_data = root.join("AppData");
        let desktop = root.join("Desktop");
        let temp_dir = root.join("Temp");
        for directory in [&local_app_data, &app_data, &desktop, &temp_dir] {
            fs::create_dir_all(directory)?;
        }

        Ok(Self {
            registry: FileRegistry::new(root.join("registry.json")),
            local_app_data,
            app_data,
            desktop,
            temp_dir,
            processes: TestProcesses {
                real: PlatformProcesses,
                record_only,
                spawned: Arc::new(Mutex::new(Vec::new())),
            },
            shortcuts: TestShortcuts,
        })
    }

    /// Detached starts recorded by [`TestEnv::new_recording`].
    pub fn spawned(&self) -> Vec<SpawnedProcess> {
        self.processes
            .spawned
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl Env for TestEnv {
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

// ---------------------------------------------------------------------------
// File-backed registry
// ---------------------------------------------------------------------------

#[derive(Default, Serialize, Deserialize)]
struct RegistryData {
    keys: BTreeMap<String, BTreeMap<String, StoredValue>>,
}

#[derive(Serialize, Deserialize)]
enum StoredValue {
    Sz(String),
    Dword(u32),
    Binary(Vec<u8>),
}

struct FileRegistry {
    path: PathBuf,
}

impl FileRegistry {
    fn new(path: PathBuf) -> Self {
        Self { path }
    }

    fn load(&self) -> Result<RegistryData> {
        match fs::read(&self.path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(registry_error),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(RegistryData::default()),
            Err(e) => Err(e.into()),
        }
    }

    fn save(&self, data: &RegistryData) -> Result<()> {
        let bytes = serde_json::to_vec_pretty(data).map_err(registry_error)?;
        fs::write(&self.path, bytes)?;
        Ok(())
    }

    fn set(&mut self, key: &str, name: &str, value: StoredValue) -> Result<()> {
        let mut data = self.load()?;
        data.keys
            .entry(key.to_owned())
            .or_default()
            .insert(name.to_owned(), value);
        self.save(&data)
    }
}

fn registry_error(error: serde_json::Error) -> Error {
    Error::Process(format!("test registry: {error}"))
}

impl Registry for FileRegistry {
    fn get_string(&mut self, key: &str, name: &str) -> Result<Option<String>> {
        Ok(
            match self
                .load()?
                .keys
                .get(key)
                .and_then(|values| values.get(name))
            {
                Some(StoredValue::Sz(value)) => Some(value.clone()),
                _ => None,
            },
        )
    }

    fn set_string(&mut self, key: &str, name: &str, value: &str) -> Result<()> {
        self.set(key, name, StoredValue::Sz(value.to_owned()))
    }

    fn get_u32(&mut self, key: &str, name: &str) -> Result<Option<u32>> {
        Ok(
            match self
                .load()?
                .keys
                .get(key)
                .and_then(|values| values.get(name))
            {
                Some(StoredValue::Dword(value)) => Some(*value),
                _ => None,
            },
        )
    }

    fn set_u32(&mut self, key: &str, name: &str, value: u32) -> Result<()> {
        self.set(key, name, StoredValue::Dword(value))
    }

    fn get_bytes(&mut self, key: &str, name: &str) -> Result<Option<Vec<u8>>> {
        Ok(
            match self
                .load()?
                .keys
                .get(key)
                .and_then(|values| values.get(name))
            {
                Some(StoredValue::Binary(value)) => Some(value.clone()),
                _ => None,
            },
        )
    }

    fn set_bytes(&mut self, key: &str, name: &str, value: &[u8]) -> Result<()> {
        self.set(key, name, StoredValue::Binary(value.to_vec()))
    }

    fn delete_value(&mut self, key: &str, name: &str) -> Result<()> {
        let mut data = self.load()?;
        let mut changed = false;
        if let Some(values) = data.keys.get_mut(key) {
            changed = values.remove(name).is_some();
        }
        if changed {
            self.save(&data)?;
        }
        Ok(())
    }

    fn delete_key(&mut self, key: &str) -> Result<()> {
        let mut data = self.load()?;
        let prefix = format!("{key}\\");
        let before = data.keys.len();
        data.keys.remove(key);
        data.keys
            .retain(|existing, _| !existing.starts_with(&prefix));
        if data.keys.len() != before {
            self.save(&data)?;
        }
        Ok(())
    }

    fn key_exists(&mut self, key: &str) -> Result<bool> {
        Ok(self.load()?.keys.contains_key(key))
    }
}

// ---------------------------------------------------------------------------
// Process and shortcut backends
// ---------------------------------------------------------------------------

struct TestProcesses {
    /// Used only for the uninstall relaunch and its cleanup, which point at
    /// paths under the test root.
    real: PlatformProcesses,
    /// Tests that must not start a process record the call instead.
    record_only: bool,
    spawned: Arc<Mutex<Vec<SpawnedProcess>>>,
}

impl Processes for TestProcesses {
    fn terminate_by_name(&mut self, exe_name: &str, _timeout: Duration) -> Result<bool> {
        eprintln!("castlight-setup/test: not stopping {exe_name}");
        Ok(true)
    }

    fn run(&mut self, exe: &Path, args: &[&str]) -> Result<()> {
        // Never execute anything from the sandbox (for example the old NSIS
        // uninstaller); report what would have run.
        eprintln!(
            "castlight-setup/test: not running {} {}",
            exe.display(),
            args.join(" ")
        );
        Ok(())
    }

    fn spawn_detached(&mut self, exe: &Path, args: &[&str]) -> Result<()> {
        eprintln!(
            "castlight-setup/test: starting {} {}",
            exe.display(),
            args.join(" ")
        );
        if self.record_only {
            self.spawned
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push((
                    exe.to_path_buf(),
                    args.iter().map(|arg| (*arg).to_owned()).collect(),
                ));
            return Ok(());
        }
        self.real.spawn_detached(exe, args)
    }

    fn spawn_detached_checked(
        &mut self,
        exe: &Path,
        args: &[&str],
        startup_grace: Duration,
    ) -> Result<SpawnOutcome> {
        eprintln!(
            "castlight-setup/test: starting and watching {} {}",
            exe.display(),
            args.join(" ")
        );
        self.real.spawn_detached_checked(exe, args, startup_grace)
    }

    fn schedule_dir_delete(&mut self, dir: &Path) -> Result<()> {
        eprintln!(
            "castlight-setup/test: scheduling deletion of {}",
            dir.display()
        );
        self.real.schedule_dir_delete(dir)
    }

    fn is_running(&mut self, _exe_name: &str) -> Result<bool> {
        // The test run must not depend on (or influence) the user's app.
        Ok(false)
    }
}

struct TestShortcuts;

impl Shortcuts for TestShortcuts {
    fn create(&mut self, link: &Path, target: &Path, args: &str, working_dir: &Path) -> Result<()> {
        if let Some(parent) = link.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(
            link,
            format!(
                "test shortcut\ntarget={}\nargs={args}\nworking_dir={}\n",
                target.display(),
                working_dir.display()
            ),
        )?;
        Ok(())
    }
}
