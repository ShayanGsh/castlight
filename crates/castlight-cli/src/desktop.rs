//! Desktop actions at the end of `castlight probe`: the clipboard, the default
//! browser and Explorer.
//!
//! Everything goes through [`Desktop`] so tests can record the calls instead of
//! touching the real clipboard or opening windows.

use castlight_core::probe;
use castlight_core::MicModel;
use std::io::{self, BufRead, Write};
use std::path::Path;
use std::process::{Command, Stdio};

/// The outside world, as far as sharing a report is concerned.
pub trait Desktop {
    /// Put `text` on the clipboard.
    fn copy_to_clipboard(&mut self, text: &str) -> Result<(), String>;

    /// Open `url` in the default browser.
    fn open_browser(&mut self, url: &str) -> Result<(), String>;

    /// Open a file manager with `path` selected.
    fn reveal_file(&mut self, path: &Path) -> Result<(), String>;
}

/// The real desktop.
pub struct SystemDesktop;

impl Desktop for SystemDesktop {
    fn copy_to_clipboard(&mut self, text: &str) -> Result<(), String> {
        let mut clipboard =
            arboard::Clipboard::new().map_err(|e| format!("could not open the clipboard: {e}"))?;
        clipboard
            .set_text(text.to_string())
            .map_err(|e| format!("could not write to the clipboard: {e}"))
    }

    fn open_browser(&mut self, url: &str) -> Result<(), String> {
        open_browser(url)
    }

    fn reveal_file(&mut self, path: &Path) -> Result<(), String> {
        reveal_file(path)
    }
}

/// Copy the report, offer to open the issue form, and print the final message.
///
/// The report has already been written to `path`; the actions are best effort,
/// so a failure changes the message rather than aborting the probe.
pub fn finish<D, R, W>(
    desktop: &mut D,
    input: &mut R,
    out: &mut W,
    model: MicModel,
    markdown: &str,
    path: &Path,
) -> io::Result<()>
where
    D: Desktop + ?Sized,
    R: BufRead,
    W: Write,
{
    let copied = desktop.copy_to_clipboard(markdown).is_ok();

    let open = ask_open_browser(input, out)?;
    let mut opened = false;
    if open {
        // Ignore failures here: `share_message` tells the user what to do
        // instead, and the report is always on disk.
        opened = desktop.open_browser(&probe::issue_url(model)).is_ok();
        let _ = desktop.reveal_file(path);
    }

    writeln!(out)?;
    writeln!(
        out,
        "{}",
        probe::share_message(copied, opened, &path.to_string_lossy())
    )?;
    out.flush()
}

/// `(Y/n)` prompt: an empty answer means yes, the end of input means no.
fn ask_open_browser<R: BufRead, W: Write>(input: &mut R, out: &mut W) -> io::Result<bool> {
    loop {
        write!(
            out,
            "Open the GitHub issue form in your browser now? (Y/n) "
        )?;
        out.flush()?;
        let mut line = String::new();
        if input.read_line(&mut line)? == 0 {
            return Ok(false);
        }
        match line.trim().to_ascii_lowercase().as_str() {
            "" | "y" | "yes" => return Ok(true),
            "n" | "no" => return Ok(false),
            _ => writeln!(out, "   Please answer y or n.")?,
        }
    }
}

/// The command that hands `url` to the default browser.
///
/// `rundll32 url.dll,FileProtocolHandler` is used instead of `cmd /c start`
/// because cmd is a shell: it splits the URL at the first `&`, which silently
/// dropped every issue-form parameter after `?template=...`. rundll32 gets the
/// URL as one ordinary command-line argument (std quotes it), so the whole
/// prefilled query string arrives intact.
#[cfg(windows)]
fn browser_command(url: &str) -> Command {
    let mut command = Command::new("rundll32");
    command.args(["url.dll,FileProtocolHandler", url]);
    command
}

#[cfg(windows)]
fn open_browser(url: &str) -> Result<(), String> {
    spawn(&mut browser_command(url)).map_err(|e| format!("could not open the browser: {e}"))
}

#[cfg(target_os = "macos")]
fn open_browser(url: &str) -> Result<(), String> {
    spawn(Command::new("open").arg(url)).map_err(|e| format!("could not open the browser: {e}"))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn open_browser(url: &str) -> Result<(), String> {
    spawn(Command::new("xdg-open").arg(url)).map_err(|e| format!("could not open the browser: {e}"))
}

#[cfg(windows)]
fn reveal_file(path: &Path) -> Result<(), String> {
    spawn(Command::new("explorer").arg(format!("/select,{}", path.display())))
        .map_err(|e| format!("could not open Explorer: {e}"))
}

#[cfg(target_os = "macos")]
fn reveal_file(path: &Path) -> Result<(), String> {
    spawn(Command::new("open").arg("-R").arg(path))
        .map_err(|e| format!("could not open Finder: {e}"))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn reveal_file(path: &Path) -> Result<(), String> {
    let folder = path.parent().unwrap_or(path);
    spawn(Command::new("xdg-open").arg(folder))
        .map_err(|e| format!("could not open the file manager: {e}"))
}

/// Start a process without waiting for it, and without a console window.
fn spawn(command: &mut Command) -> io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        /// Do not flash a console window for `cmd` or Explorer.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[derive(Default)]
    struct FakeDesktop {
        copied: Vec<String>,
        copy_fails: bool,
        opened: Vec<String>,
        browser_fails: bool,
        revealed: Vec<String>,
    }

    impl Desktop for FakeDesktop {
        fn copy_to_clipboard(&mut self, text: &str) -> Result<(), String> {
            if self.copy_fails {
                return Err("no clipboard".to_string());
            }
            self.copied.push(text.to_string());
            Ok(())
        }

        fn open_browser(&mut self, url: &str) -> Result<(), String> {
            if self.browser_fails {
                return Err("no browser".to_string());
            }
            self.opened.push(url.to_string());
            Ok(())
        }

        fn reveal_file(&mut self, path: &Path) -> Result<(), String> {
            self.revealed.push(path.display().to_string());
            Ok(())
        }
    }

    fn finish_with(desktop: &mut FakeDesktop, script: &str) -> Result<String, io::Error> {
        let mut input = Cursor::new(script.as_bytes());
        let mut out = Vec::new();
        finish(
            desktop,
            &mut input,
            &mut out,
            MicModel::QuadCast2,
            "# Castlight probe report\n",
            Path::new(r"C:\Users\me\castlight-probe-report.md"),
        )?;
        Ok(String::from_utf8(out).expect("utf-8 output"))
    }

    #[test]
    fn yes_copies_opens_the_form_and_selects_the_file() {
        let mut desktop = FakeDesktop::default();
        let screen = finish_with(&mut desktop, "\n").unwrap();

        assert_eq!(desktop.copied, ["# Castlight probe report\n"]);
        assert_eq!(desktop.opened, [probe::issue_url(MicModel::QuadCast2)]);
        assert_eq!(desktop.revealed, [r"C:\Users\me\castlight-probe-report.md"]);
        assert!(screen.contains("(Y/n)"));
        assert!(screen.contains("Your report is copied."));
        assert!(screen.contains("press Ctrl+V"));
        assert!(screen.contains(r"C:\Users\me\castlight-probe-report.md"));
    }

    #[test]
    fn no_opens_nothing_but_still_copies() {
        let mut desktop = FakeDesktop::default();
        let screen = finish_with(&mut desktop, "n\n").unwrap();

        assert_eq!(desktop.copied.len(), 1);
        assert!(desktop.opened.is_empty());
        assert!(desktop.revealed.is_empty());
        assert!(screen.contains(probe::ISSUE_URL));
        assert!(screen.contains("Your report is copied."));
    }

    #[test]
    fn bad_answers_are_asked_again() {
        let mut desktop = FakeDesktop::default();
        let screen = finish_with(&mut desktop, "maybe\ny\n").unwrap();

        assert_eq!(desktop.opened.len(), 1);
        assert!(screen.contains("Please answer y or n."));
    }

    #[test]
    fn end_of_input_does_not_open_anything() {
        let mut desktop = FakeDesktop::default();
        finish_with(&mut desktop, "").unwrap();

        assert_eq!(desktop.copied.len(), 1);
        assert!(desktop.opened.is_empty());
        assert!(desktop.revealed.is_empty());
    }

    #[test]
    fn a_clipboard_failure_is_reported_and_the_file_is_the_fallback() {
        let mut desktop = FakeDesktop {
            copy_fails: true,
            ..FakeDesktop::default()
        };
        let screen = finish_with(&mut desktop, "y\n").unwrap();

        assert!(desktop.copied.is_empty());
        assert_eq!(desktop.opened.len(), 1);
        assert!(screen.contains("Could not copy the report to the clipboard."));
        assert!(screen.contains(r"C:\Users\me\castlight-probe-report.md"));
    }

    #[cfg(windows)]
    #[test]
    fn the_browser_command_keeps_the_whole_prefilled_url() {
        let url = probe::issue_url(MicModel::QuadCast2);
        let command = browser_command(&url);

        assert_eq!(command.get_program().to_string_lossy(), "rundll32");
        let args: Vec<String> = command
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        assert_eq!(args, ["url.dll,FileProtocolHandler", url.as_str()]);
        // The issue form's model and title live after `&`; cmd used to cut
        // them off. One argument means the whole URL reaches the handler.
        assert!(args[1].contains('&'), "{}", args[1]);
        assert!(args[1].contains("title="), "{}", args[1]);
    }

    #[test]
    fn a_browser_failure_tells_the_user_to_open_the_form_manually() {
        let mut desktop = FakeDesktop {
            browser_fails: true,
            ..FakeDesktop::default()
        };
        let screen = finish_with(&mut desktop, "y\n").unwrap();

        assert!(desktop.opened.is_empty());
        assert!(screen.contains("Your report is copied."));
        assert!(screen.contains(probe::ISSUE_URL));
    }
}
