//! User settings, stored as JSON in the Tauri app config directory.
//!
//! Loading never fails: a missing or corrupt file falls back to the defaults and
//! only logs a warning, so a bad file can never keep the app from starting.
//!
//! Older versions stored brightness as `top`/`bottom`. Those fields are still
//! read and turned into an equivalent solid [`Scene`]; new files carry the
//! scene and also write each zone's peak as legacy `top`/`bottom`, so a build
//! that predates effects still opens with sensible brightness.

use castlight_core::effects::Scene;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// File name inside the app config directory.
pub const FILE_NAME: &str = "settings.json";

/// Where a settings file that could not be parsed is kept before the next save.
pub const BAD_FILE_NAME: &str = "settings.json.bad";

/// Temporary file used to make saving atomic.
pub(crate) const TEMP_FILE_NAME: &str = "settings.json.tmp";

/// Brightness an old settings file gets when it had no `top`.
const LEGACY_TOP: u8 = 15;
/// Brightness an old settings file gets when it had no `bottom`.
const LEGACY_BOTTOM: u8 = 0;

/// Persisted lighting scene and update preferences.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "SettingsFile", into = "SettingsFile")]
pub struct Settings {
    pub scene: Scene,
    /// Whether Castlight may check GitHub for a newer release.
    pub check_updates: bool,
    /// Unix timestamp of the last update check, in seconds.
    pub last_update_check: Option<u64>,
    /// Version that last started, so a newer launch can say "Updated to …".
    pub last_run_version: Option<String>,
}

fn check_updates_default() -> bool {
    true
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            scene: Scene::solid(LEGACY_TOP, LEGACY_BOTTOM),
            check_updates: true,
            last_update_check: None,
            last_run_version: None,
        }
    }
}

/// Settings read from disk, plus what the loader found there.
///
/// The two are kept apart because a file that predates [`Settings::last_run_version`]
/// still means Castlight ran before, while no file at all means a fresh install.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedSettings {
    pub settings: Settings,
    /// Whether a settings file was there, whether or not it was valid.
    pub file_existed: bool,
    /// Whether the file was there but could not be parsed.
    pub corrupt: bool,
}

impl Settings {
    /// Every value brought into the range the device accepts.
    pub fn clamped(&self) -> Self {
        Settings {
            scene: self.scene.clamped(),
            ..self.clone()
        }
    }

    /// Path of the settings file inside `dir`.
    pub fn path(dir: &Path) -> PathBuf {
        dir.join(FILE_NAME)
    }

    /// Read settings from `dir`, falling back to the defaults on any problem,
    /// and report whether a settings file was found so callers can tell a
    /// fresh install from an older one.
    pub fn load(dir: &Path) -> LoadedSettings {
        let path = Self::path(dir);
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return LoadedSettings {
                    settings: Self::default(),
                    file_existed: false,
                    corrupt: false,
                };
            }
            Err(e) => {
                eprintln!(
                    "settings: cannot read {}: {e}; using defaults",
                    path.display()
                );
                return LoadedSettings {
                    settings: Self::default(),
                    file_existed: true,
                    corrupt: false,
                };
            }
        };

        match serde_json::from_str::<Settings>(&text) {
            Ok(settings) => LoadedSettings {
                settings: settings.clamped(),
                file_existed: true,
                corrupt: false,
            },
            Err(e) => {
                eprintln!(
                    "settings: {} is invalid ({e}); using defaults",
                    path.display()
                );
                LoadedSettings {
                    settings: Self::default(),
                    file_existed: true,
                    corrupt: true,
                }
            }
        }
    }

    /// Keep a settings file that failed to parse next to the fresh one, so the
    /// next save cannot silently destroy what was there. An older backup is
    /// replaced. Never fails: a file that cannot be moved is only logged.
    pub fn quarantine_corrupt(dir: &Path) {
        let path = Self::path(dir);
        let bad = dir.join(BAD_FILE_NAME);
        // Windows cannot rename over an existing file.
        if bad.exists() {
            if let Err(e) = fs::remove_file(&bad) {
                eprintln!("settings: could not replace {}: {e}", bad.display());
                return;
            }
        }
        match fs::rename(&path, &bad) {
            Ok(()) => eprintln!(
                "settings: kept the unreadable {} as {}",
                path.display(),
                bad.display()
            ),
            Err(e) => eprintln!(
                "settings: could not keep the unreadable {}: {e}",
                path.display()
            ),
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

/// On-disk form. `top`/`bottom` are read from old files and also written as
/// each zone's peak, so a build without effects still gets sensible brightness.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
struct SettingsFile {
    #[serde(skip_serializing_if = "Option::is_none")]
    scene: Option<Scene>,
    /// Legacy brightness, written from the scene's peaks.
    #[serde(skip_serializing_if = "Option::is_none")]
    top: Option<u8>,
    /// Legacy brightness, written from the scene's peaks.
    #[serde(skip_serializing_if = "Option::is_none")]
    bottom: Option<u8>,
    check_updates: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    last_update_check: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_run_version: Option<String>,
}

impl Default for SettingsFile {
    fn default() -> Self {
        SettingsFile {
            scene: None,
            top: None,
            bottom: None,
            check_updates: check_updates_default(),
            last_update_check: None,
            last_run_version: None,
        }
    }
}

impl From<SettingsFile> for Settings {
    fn from(file: SettingsFile) -> Self {
        // A file without a scene is an old one: keep its exact look as a solid
        // scene. A file with neither form at all gets the defaults.
        let scene = match file.scene {
            Some(scene) => scene,
            None => match (file.top, file.bottom) {
                (None, None) => Settings::default().scene,
                (top, bottom) => {
                    Scene::solid(top.unwrap_or(LEGACY_TOP), bottom.unwrap_or(LEGACY_BOTTOM))
                }
            },
        };

        Settings {
            scene,
            check_updates: file.check_updates,
            last_update_check: file.last_update_check,
            last_run_version: file.last_run_version,
        }
    }
}

impl From<Settings> for SettingsFile {
    fn from(settings: Settings) -> Self {
        let [bottom, top] = settings.scene.peak_levels();
        SettingsFile {
            scene: Some(settings.scene),
            top: Some(top),
            bottom: Some(bottom),
            check_updates: settings.check_updates,
            last_update_check: settings.last_update_check,
            last_run_version: settings.last_run_version,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use castlight_core::effects::{Effect, Phase, ZoneEffect};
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

    fn solid(top: u8, bottom: u8) -> Settings {
        Settings {
            scene: Scene::solid(top, bottom),
            ..Settings::default()
        }
    }

    #[test]
    fn defaults_when_file_is_missing() {
        let dir = TempDir::new();
        let settings = Settings::load(dir.path()).settings;
        assert_eq!(settings.scene, Scene::solid(15, 0));
        assert!(settings.check_updates);
        assert_eq!(settings.last_update_check, None);
    }

    #[test]
    fn check_updates_defaults_on_for_old_files() {
        let dir = TempDir::new();
        fs::write(Settings::path(dir.path()), br#"{ "top": 10, "bottom": 5 }"#).unwrap();

        let settings = Settings::load(dir.path()).settings;
        assert!(settings.check_updates);
        assert_eq!(settings.last_update_check, None);
        assert_eq!(settings.scene, Scene::solid(10, 5));
    }

    #[test]
    fn last_run_version_is_optional_and_round_trips() {
        let dir = TempDir::new();
        fs::write(Settings::path(dir.path()), br#"{ "top": 10 }"#).unwrap();
        assert_eq!(Settings::load(dir.path()).settings.last_run_version, None);

        let saved = Settings {
            last_run_version: Some("0.3.0".to_owned()),
            ..Settings::default()
        };
        saved.save(dir.path()).unwrap();
        assert_eq!(Settings::load(dir.path()).settings, saved);
    }

    #[test]
    fn loader_reports_whether_the_file_existed() {
        let dir = TempDir::new();
        let fresh = Settings::load(dir.path());
        assert!(!fresh.file_existed);
        assert_eq!(fresh.settings, Settings::default());

        // An older file with no `last_run_version` did exist, so the note can
        // still be shown without guessing from other fields.
        fs::write(Settings::path(dir.path()), br#"{ "top": 10 }"#).unwrap();
        let old = Settings::load(dir.path());
        assert!(old.file_existed);
        assert_eq!(old.settings.last_run_version, None);
        assert_eq!(old.settings.scene, Scene::solid(10, 0));
    }

    #[test]
    fn old_top_bottom_file_migrates_to_a_solid_scene() {
        let dir = TempDir::new();
        fs::write(
            Settings::path(dir.path()),
            br#"{ "top": 15, "bottom": 0, "check_updates": false }"#,
        )
        .unwrap();

        let settings = Settings::load(dir.path()).settings;
        assert_eq!(settings.scene, Scene::solid(15, 0));
        assert!(!settings.check_updates);
    }

    #[test]
    fn new_file_wins_over_leftover_legacy_fields() {
        let dir = TempDir::new();
        fs::write(
            Settings::path(dir.path()),
            br#"{
                "scene": { "mode": "linked", "effect": { "effect": "wave", "speed": 20, "min": 5, "max": 80 }, "phase": "travel" },
                "top": 90,
                "bottom": 90
            }"#,
        )
        .unwrap();

        let settings = Settings::load(dir.path()).settings;
        assert_eq!(
            settings.scene,
            Scene::Linked {
                // `wave` is an old name for breathing.
                effect: ZoneEffect::new(Effect::Breathing, 20, 5, 80),
                phase: Phase::Travel,
            }
        );
    }

    #[test]
    fn saved_file_contains_scene_and_legacy_peaks() {
        let dir = TempDir::new();
        let saved = Settings {
            scene: Scene::Linked {
                effect: ZoneEffect::new(Effect::Breathing, 50, 20, 73),
                phase: Phase::Alternate,
            },
            ..Settings::default()
        };
        saved.save(dir.path()).unwrap();

        let json = fs::read_to_string(Settings::path(dir.path())).unwrap();
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert!(value.get("scene").is_some());
        assert_eq!(value["top"], 73);
        assert_eq!(value["bottom"], 73);

        // Loading still prefers the scene over the legacy peaks.
        assert_eq!(Settings::load(dir.path()).settings, saved);
    }

    #[test]
    fn round_trip() {
        let dir = TempDir::new();
        let saved = solid(42, 7);
        saved.save(dir.path()).unwrap();

        let json = fs::read_to_string(Settings::path(dir.path())).unwrap();
        assert!(json.contains("\"scene\""));
        assert!(json.contains("\"mode\": \"zones\""));
        assert!(json.contains("\"check_updates\": true"));
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["top"], 42);
        assert_eq!(value["bottom"], 7);

        assert_eq!(Settings::load(dir.path()).settings, saved);
    }

    #[test]
    fn effect_scene_round_trips() {
        let dir = TempDir::new();
        let saved = Settings {
            scene: Scene::Linked {
                effect: ZoneEffect::new(Effect::Heartbeat, 33, 10, 70),
                phase: Phase::Alternate,
            },
            ..Settings::default()
        };
        saved.save(dir.path()).unwrap();

        assert_eq!(Settings::load(dir.path()).settings, saved);
    }

    #[test]
    fn overwrite_replaces_previous_file_and_leaves_no_temp_file() {
        let dir = TempDir::new();
        solid(10, 20).save(dir.path()).unwrap();
        solid(30, 40).save(dir.path()).unwrap();

        assert_eq!(Settings::load(dir.path()).settings, solid(30, 40));
        assert!(!dir.path().join(TEMP_FILE_NAME).exists());
    }

    #[test]
    fn corrupt_file_falls_back_to_defaults() {
        let dir = TempDir::new();
        fs::write(Settings::path(dir.path()), b"{ not json").unwrap();

        let loaded = Settings::load(dir.path());
        assert_eq!(loaded.settings, Settings::default());
        assert!(loaded.corrupt);
    }

    #[test]
    fn corrupt_file_is_kept_as_a_backup_before_the_next_save() {
        let dir = TempDir::new();
        let path = Settings::path(dir.path());
        fs::write(&path, b"{ not json").unwrap();
        // An older backup must be replaced, not kept next to the new one.
        fs::write(dir.path().join(BAD_FILE_NAME), b"older").unwrap();

        let loaded = Settings::load(dir.path());
        assert!(loaded.corrupt);
        Settings::quarantine_corrupt(dir.path());

        assert!(!path.exists());
        let kept = fs::read(dir.path().join(BAD_FILE_NAME)).unwrap();
        assert_eq!(kept, b"{ not json");

        // The default save that follows now writes a fresh, readable file.
        Settings::default().save(dir.path()).unwrap();
        assert_eq!(Settings::load(dir.path()).settings, Settings::default());
        assert_eq!(
            fs::read(dir.path().join(BAD_FILE_NAME)).unwrap(),
            b"{ not json"
        );
    }

    #[test]
    fn a_good_file_is_not_quarantined() {
        let dir = TempDir::new();
        solid(10, 20).save(dir.path()).unwrap();

        let loaded = Settings::load(dir.path());
        assert!(!loaded.corrupt);
        assert!(!dir.path().join(BAD_FILE_NAME).exists());
    }

    #[test]
    fn partial_or_out_of_range_file_is_normalised() {
        let dir = TempDir::new();
        fs::write(Settings::path(dir.path()), br#"{ "top": 250 }"#).unwrap();

        assert_eq!(Settings::load(dir.path()).settings, solid(100, 0));
    }

    #[test]
    fn out_of_range_scene_is_clamped_on_load() {
        let dir = TempDir::new();
        fs::write(
            Settings::path(dir.path()),
            br#"{
                "scene": { "mode": "linked", "effect": { "effect": "pulse", "speed": 0, "min": 200, "max": 250 }, "phase": "sync" }
            }"#,
        )
        .unwrap();

        let settings = Settings::load(dir.path()).settings;
        assert_eq!(
            settings.scene,
            Scene::Linked {
                effect: ZoneEffect::new(Effect::Pulse, 1, 100, 100),
                phase: Phase::Sync,
            }
        );
    }

    #[test]
    fn save_creates_missing_directory() {
        let dir = TempDir::new();
        let nested = dir.path().join("nested").join("config");

        Settings::default().save(&nested).unwrap();

        assert_eq!(Settings::load(&nested).settings, Settings::default());
    }
}
