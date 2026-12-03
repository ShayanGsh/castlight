//! One-time "Updated to …" note.
//!
//! The setup restarts the app after installing a newer build, and the window
//! comes back, so this is where the first launch on the new version can say
//! what happened. The version that starts is stored in the settings, and the
//! note only appears when the stored one is older. A settings file without a
//! stored version still means an older Castlight ran, so it also gets the note.

use semver::Version;

/// What the settings said about the previous run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LastRun<'a> {
    /// No settings file at all: a fresh install.
    FreshInstall,
    /// A settings file from a build that did not store its version yet.
    NoVersion,
    /// The version the settings file recorded.
    Version(&'a str),
}

/// The version to announce, or `None` for a first install, an unchanged
/// version or an unreadable stored value.
///
/// The result is the running version, which is also what should be stored.
pub fn updated_note(last_run: LastRun<'_>, running: &str) -> Option<String> {
    let running = parse_version(running)?;
    match last_run {
        LastRun::FreshInstall => None,
        LastRun::NoVersion => Some(running.to_string()),
        LastRun::Version(stored) => {
            let stored = parse_version(stored)?;
            (running > stored).then_some(running.to_string())
        }
    }
}

fn parse_version(value: &str) -> Option<Version> {
    Version::parse(value.trim().trim_start_matches('v')).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fresh_install_shows_nothing() {
        assert_eq!(updated_note(LastRun::FreshInstall, "0.3.0"), None);
        assert_eq!(updated_note(LastRun::FreshInstall, "0.4.0"), None);
    }

    #[test]
    fn file_without_stored_version_is_announced() {
        assert_eq!(
            updated_note(LastRun::NoVersion, "0.3.0").as_deref(),
            Some("0.3.0")
        );
        assert_eq!(
            updated_note(LastRun::NoVersion, "0.4.0").as_deref(),
            Some("0.4.0")
        );
    }

    #[test]
    fn newer_version_is_announced() {
        assert_eq!(
            updated_note(LastRun::Version("0.2.0"), "0.3.0").as_deref(),
            Some("0.3.0")
        );
        assert_eq!(
            updated_note(LastRun::Version("0.2.9"), "0.3.0").as_deref(),
            Some("0.3.0")
        );
        assert_eq!(
            updated_note(LastRun::Version("0.9.0"), "0.10.0").as_deref(),
            Some("0.10.0")
        );
    }

    #[test]
    fn same_or_older_version_is_quiet() {
        assert_eq!(updated_note(LastRun::Version("0.3.0"), "0.3.0"), None);
        assert_eq!(updated_note(LastRun::Version("0.4.0"), "0.3.0"), None);
    }

    #[test]
    fn unusable_versions_show_nothing() {
        assert_eq!(updated_note(LastRun::Version(""), "0.3.0"), None);
        assert_eq!(updated_note(LastRun::Version("garbage"), "0.3.0"), None);
        assert_eq!(updated_note(LastRun::Version("0.2.0"), "garbage"), None);
        assert_eq!(updated_note(LastRun::NoVersion, "garbage"), None);
    }

    #[test]
    fn optional_v_prefix_is_accepted() {
        assert_eq!(
            updated_note(LastRun::Version("v0.2.0"), "0.3.0").as_deref(),
            Some("0.3.0")
        );
        assert_eq!(
            updated_note(LastRun::Version("0.2.0"), "v0.3.0").as_deref(),
            Some("0.3.0")
        );
    }
}
