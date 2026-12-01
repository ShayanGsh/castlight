//! User settings, stored as JSON in the Tauri app config directory.
//!
//! Loading never fails: a missing or corrupt file falls back to the defaults and
//! only logs a warning, so a bad file can never keep the app from starting.

use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// File name inside the app config directory.
pub const FILE_NAME: &str = "settings.json";

/// Temporary file used to make saving atomic.
const TEMP_FILE_NAME: &str = "settings.json.tmp";

/// Persisted lighting levels, 0-100 per zone, and update preferences.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub top: u8,
    pub bottom: u8,
    /// Whether Castlight may check GitHub for a newer release.
    #[serde(default = "check_updates_default")]
    pub check_updates: bool,
    /// Unix timestamp of the last update check, in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_update_check: Option<u64>,
}

fn check_updates_default() -> bool {
    true
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            top: 15,
            bottom: 0,
            check_updates: true,
            last_update_check: None,
        }
    }
}

impl Settings {
    /// Levels clamped to the range the device accepts.
    pub fn clamped(self) -> Self {
        Settings {
            top: self.top.min(100),
            bottom: self.bottom.min(100),
            ..self
        }
    }

    /// Path of the settings file inside `dir`.
    pub fn path(dir: &Path) -> PathBuf {
        dir.join(FILE_NAME)
    }

    /// Read settings from `dir`, falling back to the defaults on any problem.
    pub fn load(dir: &Path) -> Self {
        let path = Self::path(dir);
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Self::default(),
            Err(e) => {
                eprintln!(
                    "settings: cannot read {}: {e}; using defaults",
                    path.display()
                );
                return Self::default();
            }
        };

        match serde_json::from_str::<Settings>(&text) {
            Ok(settings) => settings.clamped(),
            Err(e) => {
                eprintln!(
                    "settings: {} is invalid ({e}); using defaults",
                    path.display()
                );
                Self::default()
            }
        }
    }

    /// Write settings to `dir` atomically: a temp file is written and flushed,
    /// then renamed over the old file so a crash cannot leave half a file.
    pub fn save(&self, dir: &Path) -> io::Result<()> {
        fs::create_dir_all(dir)?;

        let path = Self::path(dir);
        let temp = dir.join(TEMP_FILE_NAME);
        let json = serde_json::to_vec_pretty(&self.clamped())
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;

        {
            let mut file = fs::File::create(&temp)?;
            file.write_all(&json)?;
            file.sync_all()?;
        }

        if let Err(e) = fs::rename(&temp, &path) {
            let _ = fs::remove_file(&temp);
            return Err(e);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    /// Minimal self-cleaning temp directory so the tests need no extra crates.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let dir = std::env::temp_dir().join(format!(
                "castlight-settings-test-{}-{}",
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

    #[test]
    fn defaults_when_file_is_missing() {
        let dir = TempDir::new();
        assert_eq!(
            Settings::load(dir.path()),
            Settings {
                top: 15,
                bottom: 0,
                ..Settings::default()
            }
        );
    }

    #[test]
    fn check_updates_defaults_on_for_old_files() {
        let dir = TempDir::new();
        fs::write(Settings::path(dir.path()), br#"{ "top": 10, "bottom": 5 }"#).unwrap();

        let settings = Settings::load(dir.path());
        assert!(settings.check_updates);
        assert_eq!(settings.last_update_check, None);
    }

    #[test]
    fn round_trip() {
        let dir = TempDir::new();
        let saved = Settings {
            top: 42,
            bottom: 7,
            ..Settings::default()
        };
        saved.save(dir.path()).unwrap();

        let json = fs::read_to_string(Settings::path(dir.path())).unwrap();
        assert!(json.contains("\"top\": 42"));
        assert!(json.contains("\"check_updates\": true"));

        assert_eq!(Settings::load(dir.path()), saved);
    }

    #[test]
    fn overwrite_replaces_previous_file_and_leaves_no_temp_file() {
        let dir = TempDir::new();
        Settings {
            top: 10,
            bottom: 20,
            ..Settings::default()
        }
        .save(dir.path())
        .unwrap();
        Settings {
            top: 30,
            bottom: 40,
            ..Settings::default()
        }
        .save(dir.path())
        .unwrap();

        assert_eq!(
            Settings::load(dir.path()),
            Settings {
                top: 30,
                bottom: 40,
                ..Settings::default()
            }
        );
        assert!(!dir.path().join(TEMP_FILE_NAME).exists());
    }

    #[test]
    fn corrupt_file_falls_back_to_defaults() {
        let dir = TempDir::new();
        fs::write(Settings::path(dir.path()), b"{ not json").unwrap();

        assert_eq!(Settings::load(dir.path()), Settings::default());
    }

    #[test]
    fn partial_or_out_of_range_file_is_normalised() {
        let dir = TempDir::new();
        fs::write(Settings::path(dir.path()), br#"{ "top": 250 }"#).unwrap();

        assert_eq!(
            Settings::load(dir.path()),
            Settings {
                top: 100,
                bottom: 0,
                ..Settings::default()
            }
        );
    }

    #[test]
    fn save_creates_missing_directory() {
        let dir = TempDir::new();
        let nested = dir.path().join("nested").join("config");

        Settings::default().save(&nested).unwrap();

        assert_eq!(Settings::load(&nested), Settings::default());
    }
}
