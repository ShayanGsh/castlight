//! Real platform backends, plus stubs for non-Windows targets.

#[cfg(windows)]
mod imp {
    use std::borrow::Cow;
    use std::ffi::OsString;
    use std::io;
    use std::os::windows::ffi::OsStringExt;
    use std::os::windows::io::AsRawHandle;
    use std::os::windows::process::CommandExt;
    use std::path::Path;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    use windows_sys::Win32::Foundation::{
        CloseHandle, INVALID_HANDLE_VALUE, WAIT_OBJECT_0, WAIT_TIMEOUT,
    };
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, TerminateProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
    };

    use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_BINARY};
    use winreg::{RegKey, RegValue};

    use crate::env::{Processes, Registry, Shortcuts, SpawnOutcome};
    use crate::{Error, Result};

    /// `CREATE_NO_WINDOW` from `processthreadsapi.h`.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    /// Registry backend backed by `HKEY_CURRENT_USER`.
    pub struct PlatformRegistry;

    fn open_key(key: &str, permissions: u32) -> io::Result<Option<RegKey>> {
        match RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(key, permissions) {
            Ok(subkey) => Ok(Some(subkey)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn open_read(key: &str) -> io::Result<Option<RegKey>> {
        open_key(key, KEY_READ)
    }

    impl Registry for PlatformRegistry {
        fn get_string(&mut self, key: &str, name: &str) -> Result<Option<String>> {
            let Some(subkey) = open_read(key)? else {
                return Ok(None);
            };
            match subkey.get_value::<String, _>(name) {
                Ok(value) => Ok(Some(value)),
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
                Err(e) => Err(e.into()),
            }
        }

        fn set_string(&mut self, key: &str, name: &str, value: &str) -> Result<()> {
            let (subkey, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(key)?;
            subkey.set_value(name, &value)?;
            Ok(())
        }

        fn get_u32(&mut self, key: &str, name: &str) -> Result<Option<u32>> {
            let Some(subkey) = open_read(key)? else {
                return Ok(None);
            };
            match subkey.get_value::<u32, _>(name) {
                Ok(value) => Ok(Some(value)),
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
                Err(e) => Err(e.into()),
            }
        }

        fn set_u32(&mut self, key: &str, name: &str, value: u32) -> Result<()> {
            let (subkey, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(key)?;
            subkey.set_value(name, &value)?;
            Ok(())
        }

        fn get_bytes(&mut self, key: &str, name: &str) -> Result<Option<Vec<u8>>> {
            let Some(subkey) = open_read(key)? else {
                return Ok(None);
            };
            match subkey.get_raw_value(name) {
                Ok(raw) if raw.vtype == REG_BINARY => Ok(Some(raw.bytes.into_owned())),
                Ok(_) => Ok(None),
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
                Err(e) => Err(e.into()),
            }
        }

        fn set_bytes(&mut self, key: &str, name: &str, value: &[u8]) -> Result<()> {
            let (subkey, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(key)?;
            let raw = RegValue {
                bytes: Cow::Borrowed(value),
                vtype: REG_BINARY,
            };
            subkey.set_raw_value(name, &raw)?;
            Ok(())
        }

        fn delete_value(&mut self, key: &str, name: &str) -> Result<()> {
            let Some(subkey) = open_key(key, KEY_WRITE)? else {
                return Ok(());
            };
            match subkey.delete_value(name) {
                Ok(()) => Ok(()),
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
                Err(e) => Err(e.into()),
            }
        }

        fn delete_key(&mut self, key: &str) -> Result<()> {
            match RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(key) {
                Ok(()) => Ok(()),
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
                Err(e) => Err(e.into()),
            }
        }

        fn key_exists(&mut self, key: &str) -> Result<bool> {
            Ok(open_read(key)?.is_some())
        }
    }

    /// Shortcut backend backed by the `mslnk` `.lnk` writer.
    pub struct PlatformShortcuts;

    /// Describes the shortcut the engine asked for.
    ///
    /// A shell link keeps the icon location (the file the icon comes from) and
    /// the icon index in separate fields. `IconLocation` must hold the bare
    /// executable path: putting `,<index>` there makes Windows look for a file
    /// named `castlight-app.exe,0` and show a blank icon instead.
    pub(crate) fn shell_link(
        target: &Path,
        args: &str,
        working_dir: &Path,
    ) -> Result<mslnk::ShellLink> {
        let mut shell =
            mslnk::ShellLink::new(target).map_err(|e| Error::Shortcut(e.to_string()))?;
        if !args.is_empty() {
            shell.set_arguments(Some(args.to_owned()));
        }
        shell.set_working_dir(Some(working_dir.display().to_string()));
        shell.set_icon_location(Some(target.display().to_string()));
        // The application executable's own (first) icon.
        shell.header_mut().set_icon_index(0);
        shell.set_name(Some("Castlight".to_owned()));
        Ok(shell)
    }

    impl Shortcuts for PlatformShortcuts {
        fn create(
            &mut self,
            link: &Path,
            target: &Path,
            args: &str,
            working_dir: &Path,
        ) -> Result<()> {
            let shell = shell_link(target, args, working_dir)?;
            if let Err(e) = shell.create_lnk(link) {
                let _ = std::fs::remove_file(link);
                return Err(Error::Shortcut(e.to_string()));
            }
            Ok(())
        }
    }

    /// Process backend based on the Toolhelp snapshot API.
    pub struct PlatformProcesses;

    fn find_process_ids(exe_name: &str) -> Result<Vec<u32>> {
        // SAFETY: the snapshot API is called with valid arguments and the
        // returned handle is closed before this function returns.
        let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
        if snapshot.is_null() || snapshot == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error().into());
        }

        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..PROCESSENTRY32W::default()
        };
        let mut ids = Vec::new();
        let mut found = unsafe { Process32FirstW(snapshot, &mut entry) } != 0;
        while found {
            let name = {
                let end = entry
                    .szExeFile
                    .iter()
                    .position(|&unit| unit == 0)
                    .unwrap_or(entry.szExeFile.len());
                OsString::from_wide(&entry.szExeFile[..end])
                    .to_string_lossy()
                    .into_owned()
            };
            if name.eq_ignore_ascii_case(exe_name) {
                ids.push(entry.th32ProcessID);
            }
            found = unsafe { Process32NextW(snapshot, &mut entry) } != 0;
        }

        // SAFETY: `snapshot` is a valid handle owned by this function.
        unsafe { CloseHandle(snapshot) };
        Ok(ids)
    }

    /// Builds the detached `cmd.exe` script that removes `dir`.
    ///
    /// The folder may still be locked by the process that is exiting, so the
    /// delete is retried a few times with a short pause between attempts.
    pub(crate) fn cleanup_script(dir: &Path) -> String {
        let path = dir.display();
        format!(
            "for /L %i in (1,1,5) do @(rmdir /s /q \"{path}\" 2>nul & \
             if not exist \"{path}\" exit /b 0 & ping -n 2 127.0.0.1 >nul)"
        )
    }

    impl Processes for PlatformProcesses {
        fn terminate_by_name(&mut self, exe_name: &str, timeout: Duration) -> Result<bool> {
            let ids = find_process_ids(exe_name)?;
            if ids.is_empty() {
                return Ok(true);
            }

            let mut handles = Vec::with_capacity(ids.len());
            let mut all_exited = true;
            for id in ids {
                // SAFETY: a process id from the snapshot is passed to
                // OpenProcess; the handle is closed below.
                let handle = unsafe { OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, 0, id) };
                if handle.is_null() {
                    all_exited = false;
                    continue;
                }
                // SAFETY: `handle` was just opened with PROCESS_TERMINATE.
                unsafe { TerminateProcess(handle, 1) };
                handles.push(handle);
            }

            let deadline = Instant::now() + timeout;
            for handle in &handles {
                let remaining = deadline.saturating_duration_since(Instant::now());
                let millis = remaining.as_millis().min(u32::MAX as u128) as u32;
                // SAFETY: `handle` was opened with PROCESS_SYNCHRONIZE.
                let wait = unsafe { WaitForSingleObject(*handle, millis) };
                if wait != WAIT_OBJECT_0 {
                    all_exited = false;
                }
            }

            for handle in handles {
                // SAFETY: every handle in `handles` is owned by this function.
                unsafe { CloseHandle(handle) };
            }
            Ok(all_exited)
        }

        fn run(&mut self, exe: &Path, args: &[&str]) -> Result<()> {
            let status = Command::new(exe)
                .args(args)
                .creation_flags(CREATE_NO_WINDOW)
                .status()?;
            if status.success() {
                Ok(())
            } else {
                Err(Error::Process(format!(
                    "{} exited with {status}",
                    exe.display()
                )))
            }
        }

        fn run_with_timeout(
            &mut self,
            exe: &Path,
            args: &[&str],
            timeout: Duration,
        ) -> Result<bool> {
            let mut child = Command::new(exe)
                .args(args)
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()?;
            let millis = timeout.as_millis().min(u32::MAX as u128) as u32;
            // SAFETY: the child owns the handle, which stays valid until the
            // wait below returns and the child is dropped.
            let wait = unsafe { WaitForSingleObject(child.as_raw_handle(), millis) };
            match wait {
                WAIT_OBJECT_0 => {
                    let status = child.wait()?;
                    if status.success() {
                        Ok(true)
                    } else {
                        Err(Error::Process(format!(
                            "{} exited with {status}",
                            exe.display()
                        )))
                    }
                }
                WAIT_TIMEOUT => Ok(false),
                _ => Err(io::Error::last_os_error().into()),
            }
        }

        fn spawn_detached(&mut self, exe: &Path, args: &[&str]) -> Result<()> {
            Command::new(exe)
                .args(args)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()?;
            Ok(())
        }

        fn spawn_detached_checked(
            &mut self,
            exe: &Path,
            args: &[&str],
            startup_grace: Duration,
        ) -> Result<SpawnOutcome> {
            let mut child = Command::new(exe)
                .args(args)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()?;
            let millis = startup_grace.as_millis().min(u32::MAX as u128) as u32;
            // SAFETY: the child owns the handle, which stays valid until the
            // wait below returns and the child is dropped or reaped.
            let wait = unsafe { WaitForSingleObject(child.as_raw_handle(), millis) };
            match wait {
                WAIT_OBJECT_0 => {
                    let status = child.wait()?;
                    Ok(SpawnOutcome::Exited {
                        code: status.code().unwrap_or(-1),
                    })
                }
                WAIT_TIMEOUT => Ok(SpawnOutcome::Running),
                _ => Err(io::Error::last_os_error().into()),
            }
        }

        fn is_running(&mut self, exe_name: &str) -> Result<bool> {
            Ok(!find_process_ids(exe_name)?.is_empty())
        }

        fn schedule_dir_delete(&mut self, dir: &Path) -> Result<()> {
            let comspec = std::env::var_os("COMSPEC").unwrap_or_else(|| OsString::from("cmd.exe"));
            let mut command = Command::new(comspec);
            command.arg("/c");
            command.raw_arg(cleanup_script(dir));
            command
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()?;
            Ok(())
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use std::path::Path;
    use std::time::Duration;

    use crate::env::{Processes, Registry, Shortcuts, SpawnOutcome};
    use crate::{Error, Result};

    /// Stub registry backend for non-Windows targets.
    pub struct PlatformRegistry;

    impl Registry for PlatformRegistry {
        fn get_string(&mut self, _key: &str, _name: &str) -> Result<Option<String>> {
            Err(Error::Unsupported)
        }
        fn set_string(&mut self, _key: &str, _name: &str, _value: &str) -> Result<()> {
            Err(Error::Unsupported)
        }
        fn get_u32(&mut self, _key: &str, _name: &str) -> Result<Option<u32>> {
            Err(Error::Unsupported)
        }
        fn set_u32(&mut self, _key: &str, _name: &str, _value: u32) -> Result<()> {
            Err(Error::Unsupported)
        }
        fn get_bytes(&mut self, _key: &str, _name: &str) -> Result<Option<Vec<u8>>> {
            Err(Error::Unsupported)
        }
        fn set_bytes(&mut self, _key: &str, _name: &str, _value: &[u8]) -> Result<()> {
            Err(Error::Unsupported)
        }
        fn delete_value(&mut self, _key: &str, _name: &str) -> Result<()> {
            Err(Error::Unsupported)
        }
        fn delete_key(&mut self, _key: &str) -> Result<()> {
            Err(Error::Unsupported)
        }
        fn key_exists(&mut self, _key: &str) -> Result<bool> {
            Err(Error::Unsupported)
        }
    }

    /// Stub shortcut backend for non-Windows targets.
    pub struct PlatformShortcuts;

    impl Shortcuts for PlatformShortcuts {
        fn create(
            &mut self,
            _link: &Path,
            _target: &Path,
            _args: &str,
            _working_dir: &Path,
        ) -> Result<()> {
            Err(Error::Unsupported)
        }
    }

    /// Stub process backend for non-Windows targets.
    pub struct PlatformProcesses;

    impl Processes for PlatformProcesses {
        fn terminate_by_name(&mut self, _exe_name: &str, _timeout: Duration) -> Result<bool> {
            Err(Error::Unsupported)
        }
        fn run(&mut self, _exe: &Path, _args: &[&str]) -> Result<()> {
            Err(Error::Unsupported)
        }
        fn spawn_detached(&mut self, _exe: &Path, _args: &[&str]) -> Result<()> {
            Err(Error::Unsupported)
        }
        fn spawn_detached_checked(
            &mut self,
            _exe: &Path,
            _args: &[&str],
            _startup_grace: Duration,
        ) -> Result<SpawnOutcome> {
            Err(Error::Unsupported)
        }
        fn schedule_dir_delete(&mut self, _dir: &Path) -> Result<()> {
            Err(Error::Unsupported)
        }
    }
}

#[cfg(all(windows, test))]
pub(crate) use imp::cleanup_script;
pub use imp::{PlatformProcesses, PlatformRegistry, PlatformShortcuts};
