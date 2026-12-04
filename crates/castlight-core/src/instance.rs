//! One streamer at a time.
//!
//! Two processes sending frames to the same mic overwrite each other, so the
//! lights flicker and neither setting sticks: the tray app and a `castlight
//! set` (or two `set`s) cannot both drive it. [`LightingLock`] is held for as
//! long as a [`Driver`](crate::driver::Driver) streams.
//!
//! On Windows it is a named mutex in the per-session `Local\` namespace, so it
//! needs no privileges, and Windows removes it with the process even after a
//! crash. On Unix it is an advisory `flock` on a file in `$XDG_RUNTIME_DIR`
//! (or the temp dir), which the kernel releases when the process dies.

use crate::device::Error;

/// The mutex every streamer opens.
#[cfg(windows)]
const LOCK_NAME: &str = r"Local\Castlight.Lighting";

/// The lock file inside `$XDG_RUNTIME_DIR`, which is already per user.
#[cfg(unix)]
const LOCK_FILE: &str = "castlight-lighting.lock";

/// A held lock. Dropping it lets another Castlight take over the lights.
pub struct LightingLock {
    /// Raw `HANDLE` kept as an integer so the driver stays `Send`.
    #[cfg(windows)]
    handle: usize,
    /// Raw file descriptor, kept open so the advisory lock lives until drop.
    #[cfg(unix)]
    fd: std::os::fd::RawFd,
}

#[cfg(windows)]
impl LightingLock {
    /// Take the lock, or report that another Castlight already streams.
    pub fn acquire() -> Result<Self, Error> {
        Self::acquire_named(LOCK_NAME)
    }

    /// [`LightingLock::acquire`] with an explicit name, for tests.
    fn acquire_named(name: &str) -> Result<Self, Error> {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS};
        use windows_sys::Win32::System::Threading::CreateMutexW;

        let name: Vec<u16> = std::ffi::OsStr::new(name)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        // Asking to be the initial owner means success is also ownership. When
        // the name already exists Windows ignores that flag, so the returned
        // handle owns nothing and the last error says another one is there.
        let handle = unsafe { CreateMutexW(std::ptr::null(), 1, name.as_ptr()) };
        if handle.is_null() {
            return Err(Error::Lock);
        }
        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            unsafe { CloseHandle(handle) };
            return Err(Error::AlreadyControlled);
        }
        Ok(LightingLock {
            handle: handle as usize,
        })
    }
}

#[cfg(unix)]
impl LightingLock {
    /// Take the lock, or report that another Castlight already streams.
    pub fn acquire() -> Result<Self, Error> {
        Self::acquire_named(&default_lock_name())
    }

    /// [`LightingLock::acquire`] with an explicit file name, for tests.
    fn acquire_named(name: &str) -> Result<Self, Error> {
        use std::os::fd::IntoRawFd;
        use std::os::unix::fs::OpenOptionsExt;

        let path = lock_dir().join(name);
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            // Keep the inode and its contents: truncating would replace nothing
            // useful, and the lock lives on the open description anyway.
            .truncate(false)
            // Owner-only, so nobody else can open and hold the lock file.
            .mode(0o600)
            .open(&path)
            .map_err(|_| Error::Lock)?;
        let fd = file.into_raw_fd();

        // Advisory and non-blocking: a second process fails immediately
        // instead of waiting. Closing the last descriptor, including on a
        // crash, releases it.
        let locked = unsafe { libc::flock(fd, libc::LOCK_EX | libc::LOCK_NB) };
        if locked != 0 {
            let code = std::io::Error::last_os_error().raw_os_error();
            unsafe { libc::close(fd) };
            return if code == Some(libc::EWOULDBLOCK) {
                Err(Error::AlreadyControlled)
            } else {
                Err(Error::Lock)
            };
        }

        Ok(LightingLock { fd })
    }
}

/// The directory the lock file lives in.
#[cfg(unix)]
fn lock_dir() -> std::path::PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .filter(|dir| !dir.is_empty())
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
}

/// The production lock file name.
///
/// `$XDG_RUNTIME_DIR` is private to the user, but the temp fallback is shared,
/// so the user id goes into the name there.
#[cfg(unix)]
fn default_lock_name() -> String {
    match std::env::var_os("XDG_RUNTIME_DIR") {
        Some(dir) if !dir.is_empty() => LOCK_FILE.to_string(),
        _ => format!("castlight-lighting-{}.lock", unsafe { libc::getuid() }),
    }
}

#[cfg(not(any(windows, unix)))]
impl LightingLock {
    /// Nothing to take on other platforms.
    pub fn acquire() -> Result<Self, Error> {
        Ok(LightingLock {})
    }
}

#[cfg(windows)]
impl Drop for LightingLock {
    fn drop(&mut self) {
        use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
        use windows_sys::Win32::System::Threading::ReleaseMutex;

        if self.handle != 0 {
            let handle = self.handle as HANDLE;
            unsafe {
                ReleaseMutex(handle);
                CloseHandle(handle);
            }
            self.handle = 0;
        }
    }
}

#[cfg(unix)]
impl Drop for LightingLock {
    fn drop(&mut self) {
        // Closing the descriptor drops the flock.
        unsafe { libc::close(self.fd) };
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    /// Names are per test, so tests running in parallel do not collide.
    fn unique_name() -> String {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        format!(
            r"Local\Castlight.Lighting.test.{}.{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        )
    }

    #[test]
    fn a_second_acquire_fails_and_dropping_releases_the_lock() {
        let name = unique_name();

        let first = LightingLock::acquire_named(&name).expect("first lock");
        match LightingLock::acquire_named(&name) {
            Err(Error::AlreadyControlled) => {}
            Err(e) => panic!("unexpected error: {e}"),
            Ok(_) => panic!("a second lock must not be granted"),
        }

        drop(first);

        let again = LightingLock::acquire_named(&name).expect("the lock is released on drop");
        drop(again);
    }

    #[test]
    fn the_error_says_what_to_quit() {
        let message = Error::AlreadyControlled.to_string();
        assert!(
            message.contains("already controlling the lights"),
            "{message}"
        );
        assert!(message.contains("quit the tray app"), "{message}");
    }
}

#[cfg(all(test, unix))]
mod unix_tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    /// Lock files are per test, so tests running in parallel do not collide.
    /// They are left behind in the runtime or temp dir; tiny and harmless.
    fn unique_name() -> String {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        format!(
            "castlight-lighting-test.{}.{}.lock",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        )
    }

    #[test]
    fn a_second_acquire_fails_and_dropping_releases_the_lock() {
        let name = unique_name();

        let first = LightingLock::acquire_named(&name).expect("first lock");
        match LightingLock::acquire_named(&name) {
            Err(Error::AlreadyControlled) => {}
            Err(e) => panic!("unexpected error: {e}"),
            Ok(_) => panic!("a second lock must not be granted"),
        }

        drop(first);

        let again = LightingLock::acquire_named(&name).expect("the lock is released on drop");
        drop(again);
    }

    #[test]
    fn the_error_says_what_to_quit() {
        let message = Error::AlreadyControlled.to_string();
        assert!(
            message.contains("already controlling the lights"),
            "{message}"
        );
        assert!(message.contains("quit the tray app"), "{message}");
    }
}
