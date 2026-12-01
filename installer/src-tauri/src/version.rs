//! Compares the installed Castlight version with the one this setup carries.
//!
//! Versions are compared as semver, not as strings, so `0.10.0` is newer than
//! `0.9.0`. The result decides the welcome screen and lets the headless
//! updater refuse to replace a newer install with an older one.

use std::cmp::Ordering;

use semver::Version;
use serde::Serialize;

/// Relationship between this setup and the copy already on the machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum InstallKind {
    /// Nothing is installed yet.
    Fresh,
    /// The installed version is older than this setup.
    Update,
    /// The installed version is this setup's version.
    Reinstall,
    /// The installed version is newer than this setup.
    Downgrade,
}

/// Classifies the install the way the welcome screen and quiet update need.
///
/// An installed version that does not parse (written by an old release, or
/// damaged) is treated as an update: the setup never claims to know more than
/// it does. The same applies to a setup version that does not parse.
pub fn install_kind(installed: Option<&str>, setup: &str) -> InstallKind {
    let Some(installed) = installed else {
        return InstallKind::Fresh;
    };
    let (Ok(installed), Ok(setup)) = (Version::parse(installed), Version::parse(setup)) else {
        return InstallKind::Update;
    };

    // `cmp_precedence` follows SemVer: prereleases sort below the release and
    // build metadata is ignored, so `1.2.3+built` is not a downgrade of `1.2.3`.
    match installed.cmp_precedence(&setup) {
        Ordering::Less => InstallKind::Update,
        Ordering::Equal => InstallKind::Reinstall,
        Ordering::Greater => InstallKind::Downgrade,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_installed_is_fresh() {
        assert_eq!(install_kind(None, "0.1.0"), InstallKind::Fresh);
    }

    #[test]
    fn older_installed_is_an_update() {
        assert_eq!(install_kind(Some("0.1.0"), "0.2.0"), InstallKind::Update);
        assert_eq!(install_kind(Some("0.9.0"), "0.10.0"), InstallKind::Update);
        assert_eq!(
            install_kind(Some("1.0.0-rc.1"), "1.0.0"),
            InstallKind::Update
        );
    }

    #[test]
    fn same_version_is_a_reinstall() {
        assert_eq!(install_kind(Some("1.2.3"), "1.2.3"), InstallKind::Reinstall);
        // Build metadata does not make a version different.
        assert_eq!(
            install_kind(Some("1.2.3+built"), "1.2.3"),
            InstallKind::Reinstall
        );
    }

    #[test]
    fn newer_installed_is_a_downgrade() {
        assert_eq!(install_kind(Some("0.2.0"), "0.1.0"), InstallKind::Downgrade);
        assert_eq!(
            install_kind(Some("0.10.0"), "0.9.0"),
            InstallKind::Downgrade
        );
        assert_eq!(
            install_kind(Some("1.0.0"), "1.0.0-rc.1"),
            InstallKind::Downgrade
        );
    }

    #[test]
    fn garbage_installed_version_is_an_update() {
        assert_eq!(install_kind(Some(""), "0.1.0"), InstallKind::Update);
        assert_eq!(install_kind(Some("1.2"), "0.1.0"), InstallKind::Update);
        assert_eq!(install_kind(Some("newest"), "0.1.0"), InstallKind::Update);
        assert_eq!(
            install_kind(Some("garbage"), "also garbage"),
            InstallKind::Update
        );
    }

    #[test]
    fn serialises_to_lowercase_names() {
        let names = [
            (InstallKind::Fresh, "\"fresh\""),
            (InstallKind::Update, "\"update\""),
            (InstallKind::Reinstall, "\"reinstall\""),
            (InstallKind::Downgrade, "\"downgrade\""),
        ];
        for (kind, expected) in names {
            assert_eq!(serde_json::to_string(&kind).unwrap(), expected);
        }
    }
}
