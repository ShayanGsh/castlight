//! One streamer at a time.
//!
//! Two processes sending frames to the same mic overwrite each other, so the
//! lights flicker and neither setting sticks: the tray app and a `castlight
//! set` (or two `set`s) cannot both drive it. [`LightingLock`] is a named
//! Windows mutex held for as long as a [`Driver`](crate::driver::Driver)
//! streams; the name lives in the per-session `Local\` namespace, so it needs
//! no privileges, and Windows removes it with the process even after a crash.

use crate::device::Error;

/// The mutex every streamer opens.
#[cfg(windows)]
const LOCK_NAME: &str = r"Local\Castlight.Lighting";

/// A held lock. Dropping it lets another Castlight take over the lights.
pub struct LightingLock {
    /// Raw `HANDLE` kept as an integer so the driver stays `Send`. Zero on
    /// platforms without the lock.
    #[cfg(windows)]
    handle: usize,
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

#[cfg(not(windows))]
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
