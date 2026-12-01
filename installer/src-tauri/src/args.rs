//! Command-line modes for the setup executable.
//!
//! | Arguments | Behaviour |
//! | --- | --- |
//! | none | install window |
//! | `--uninstall` | uninstall window |
//! | `--uninstall --quiet` | headless uninstall |
//! | `--update --quiet` | headless update that keeps the current options |
//! | `--update --quiet --relaunch` | headless update, then start the app |
//! | `--cleanup-dir <dir>` | internal: directory the temp uninstaller must delete |
//!
//! A quiet update never downgrades: when the installed version is newer it
//! exits with code 2 and changes nothing, which the auto-updater relies on.

use std::ffi::OsString;
use std::path::PathBuf;

use serde::Serialize;

/// What the setup executable was asked to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LaunchMode {
    /// Install Castlight (or update it from the UI).
    Install,
    /// Update over an existing install, keeping its options.
    Update,
    /// Remove Castlight.
    Uninstall,
}

impl LaunchMode {
    /// Stable lowercase name sent to the frontend.
    pub fn as_str(self) -> &'static str {
        match self {
            LaunchMode::Install => "install",
            LaunchMode::Update => "update",
            LaunchMode::Uninstall => "uninstall",
        }
    }
}

/// Parsed command line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedArgs {
    /// Install, update or uninstall.
    pub mode: LaunchMode,
    /// Run without a window and exit with a success/failure code.
    pub quiet: bool,
    /// Start the installed app after a successful quiet update.
    pub relaunch: bool,
    /// Temporary directory the uninstaller should delete after exiting.
    pub cleanup_dir: Option<PathBuf>,
}

/// Parses the arguments after the executable name. Unknown arguments are
/// ignored, which keeps future flags from breaking the current modes.
pub fn parse(args: impl Iterator<Item = OsString>) -> ParsedArgs {
    let mut uninstall = false;
    let mut update = false;
    let mut quiet = false;
    let mut relaunch = false;
    let mut cleanup_dir = None;
    let mut args = args;
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--uninstall") => uninstall = true,
            Some("--update") => update = true,
            Some("--quiet") => quiet = true,
            Some("--relaunch") => relaunch = true,
            Some("--cleanup-dir") => cleanup_dir = args.next().map(PathBuf::from),
            _ => {}
        }
    }

    let mode = if uninstall {
        LaunchMode::Uninstall
    } else if update {
        LaunchMode::Update
    } else {
        LaunchMode::Install
    };

    ParsedArgs {
        mode,
        quiet,
        relaunch,
        cleanup_dir,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_str(args: &[&str]) -> ParsedArgs {
        parse(args.iter().map(OsString::from))
    }

    #[test]
    fn no_arguments_is_the_install_window() {
        let parsed = parse_str(&[]);
        assert_eq!(parsed.mode, LaunchMode::Install);
        assert!(!parsed.quiet);
        assert_eq!(parsed.cleanup_dir, None);
    }

    #[test]
    fn uninstall_can_be_quiet() {
        let parsed = parse_str(&["--uninstall", "--quiet"]);
        assert_eq!(parsed.mode, LaunchMode::Uninstall);
        assert!(parsed.quiet);

        let parsed = parse_str(&["--uninstall"]);
        assert_eq!(parsed.mode, LaunchMode::Uninstall);
        assert!(!parsed.quiet);
    }

    #[test]
    fn quiet_update_is_recognised() {
        let parsed = parse_str(&["--update", "--quiet"]);
        assert_eq!(parsed.mode, LaunchMode::Update);
        assert!(parsed.quiet);
        assert!(!parsed.relaunch);
    }

    #[test]
    fn relaunch_is_kept_with_a_quiet_update() {
        let parsed = parse_str(&["--update", "--quiet", "--relaunch"]);
        assert_eq!(parsed.mode, LaunchMode::Update);
        assert!(parsed.quiet);
        assert!(parsed.relaunch);
    }

    #[test]
    fn uninstall_wins_over_update() {
        let parsed = parse_str(&["--update", "--uninstall"]);
        assert_eq!(parsed.mode, LaunchMode::Uninstall);
    }

    #[test]
    fn cleanup_dir_takes_the_next_argument() {
        let parsed = parse_str(&["--uninstall", "--cleanup-dir", r"C:\Temp\castlight-1"]);
        assert_eq!(
            parsed.cleanup_dir,
            Some(PathBuf::from(r"C:\Temp\castlight-1"))
        );

        let parsed = parse_str(&["--cleanup-dir"]);
        assert_eq!(parsed.cleanup_dir, None);
    }

    #[test]
    fn unknown_arguments_are_ignored() {
        let parsed = parse_str(&["--minimized", "--future-flag"]);
        assert_eq!(parsed.mode, LaunchMode::Install);
    }
}
