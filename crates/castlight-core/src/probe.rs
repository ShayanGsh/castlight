//! `castlight probe`: a guided test that turns a user's microphone into a
//! report we can act on.
//!
//! The flow is plain text on purpose: it has to work for someone who is not
//! technical. All prompting goes through a [`BufRead`]/[`Write`] pair and all
//! hardware access goes through [`Hardware`], so the whole conversation can be
//! tested with fake answers and no microphone.

use crate::device::DeviceInfo;
use crate::model::{MicModel, Support};
use std::fmt;
use std::io::{self, BufRead, Write};
use std::time::Duration;

/// Where the report is written, relative to the current directory.
pub const REPORT_FILE: &str = "castlight-probe-report.md";
/// The device-support issue form.
pub const ISSUE_URL: &str =
    "https://github.com/ShayanGsh/castlight/issues/new?template=device-support.yml";
/// The `id` of the issue form field the report is pasted into.
pub const ISSUE_REPORT_FIELD: &str = "Probe report";
/// One-liner for users whose mic Castlight does not recognise.
pub const PNP_HINT: &str = "Get-PnpDevice -PresentOnly | Where-Object { $_.InstanceId -match 'VID_(03F0|0951)' } | Select-Object FriendlyName, InstanceId";

/// How long each light test streams frames for.
pub const TEST_DURATION: Duration = Duration::from_secs(6);

/// One lighting pattern the user is asked about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LightTest {
    /// Short description for the report and the screen.
    pub label: &'static str,
    /// `(slot offset, [r, g, b])` pairs sent in every frame.
    pub slots: &'static [(usize, [u8; 3])],
}

/// Data report offset of the first slot we test (slot 1).
const SLOT1_OFFSET: usize = 0;
/// Data report offset of the second slot we test (slot 2).
const SLOT2_OFFSET: usize = 4;

/// The tests we run on models that use the classic protocol.
///
/// Slots are named by their position in the lighting command, not by the part
/// of the mic they light: for most models we do not know which is the top or
/// bottom zone, so the labels stay neutral.
pub const LIGHT_TESTS: &[LightTest] = &[
    LightTest {
        label: "slot 1 red, slot 2 off",
        slots: &[(SLOT1_OFFSET, [255, 0, 0]), (SLOT2_OFFSET, [0, 0, 0])],
    },
    LightTest {
        label: "slot 1 off, slot 2 red",
        slots: &[(SLOT1_OFFSET, [0, 0, 0]), (SLOT2_OFFSET, [255, 0, 0])],
    },
    LightTest {
        label: "both slots green",
        slots: &[(SLOT1_OFFSET, [0, 255, 0]), (SLOT2_OFFSET, [0, 255, 0])],
    },
    LightTest {
        label: "both slots blue",
        slots: &[(SLOT1_OFFSET, [0, 0, 255]), (SLOT2_OFFSET, [0, 0, 255])],
    },
    LightTest {
        label: "both slots white at 25%",
        // 25% of 255, rounded.
        slots: &[(SLOT1_OFFSET, [64, 64, 64]), (SLOT2_OFFSET, [64, 64, 64])],
    },
];

/// A recognised microphone, one entry per physical device.
///
/// The serial number is used only to tell identical devices apart while
/// detecting them; it is deliberately never written to the report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetectedMic {
    pub vendor_id: u16,
    pub product_id: u16,
    pub model: MicModel,
    pub product: Option<String>,
    pub serial: Option<String>,
}

impl DetectedMic {
    /// How well Castlight knows this model.
    pub fn support(&self) -> Support {
        self.model.support()
    }

    /// `QuadCast S (untested)`.
    pub fn label(&self) -> String {
        format!("{} ({})", self.model.name(), support_label(self.support()))
    }
}

/// One HID interface of the probed device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InterfaceInfo {
    pub interface: i32,
    pub usage_page: u16,
    pub usage: u16,
    pub product: Option<String>,
    /// Hex dump of the HID report descriptor, if the interface could be opened.
    pub descriptor: Option<String>,
    /// Why the descriptor is missing.
    pub error: Option<String>,
}

/// Everything the report says about the device itself.
///
/// It intentionally holds no serial numbers or device paths: reports are
/// pasted into public issues.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceDetails {
    pub vendor_id: u16,
    pub product_id: u16,
    pub model: MicModel,
    pub product: Option<String>,
    pub interfaces: Vec<InterfaceInfo>,
}

/// What the user said they saw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    TopOnly,
    BottomOnly,
    Both,
    NothingChanged,
    Other(String),
}

impl Answer {
    /// Lettered answer as it appears in the report.
    pub fn label(&self) -> String {
        match self {
            Answer::TopOnly => "a) only the top lit".to_string(),
            Answer::BottomOnly => "b) only the bottom lit".to_string(),
            Answer::Both => "c) both lit".to_string(),
            Answer::NothingChanged => "d) nothing changed / still the wave".to_string(),
            Answer::Other(text) => format!("e) something else: {text}"),
        }
    }
}

/// Result of one light test.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TestResult {
    Answered(Answer),
    /// Sending frames failed; the remaining tests are skipped.
    Failed(String),
}

/// The finished report, ready to be turned into Markdown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub castlight_version: String,
    pub platform: String,
    pub mic: DetectedMic,
    pub details: DeviceDetails,
    pub tests: Vec<(LightTest, TestResult)>,
    pub notes: Vec<String>,
}

impl Report {
    /// The Markdown the user pastes into the issue. Deterministic: no
    /// timestamps, so it can be compared in tests.
    pub fn to_markdown(&self) -> String {
        let mut s = String::new();
        s.push_str("# Castlight probe report\n\n");
        s.push_str(&format!(
            "- Castlight version: {}\n",
            self.castlight_version
        ));
        s.push_str(&format!("- Windows version: {}\n", self.platform));
        if self.mic.model == MicModel::QuadCast2 {
            s.push_str("\n## Known so far\n\n");
            s.push_str(
                "- QuadCast 2: slot 1 = bottom, slot 2 = top; brightness comes from the red value only.\n",
            );
        }
        s.push_str("\n## Microphone\n\n");
        s.push_str(&format!(
            "- Model: {} ({})\n",
            self.mic.model.name(),
            support_label(self.mic.support())
        ));
        s.push_str(&format!(
            "- USB ID: {:04X}:{:04X}\n",
            self.mic.vendor_id, self.mic.product_id
        ));
        s.push_str(&format!(
            "- Product string: {}\n",
            or_none(self.mic.product.as_deref())
        ));

        s.push_str("\n### HID interfaces\n");
        if self.details.interfaces.is_empty() {
            s.push_str("\nNo interfaces could be read.\n");
        }
        for i in &self.details.interfaces {
            s.push_str(&format!("\n#### Interface {}\n\n", i.interface));
            s.push_str(&format!("- Usage page: 0x{:04X}\n", i.usage_page));
            s.push_str(&format!("- Usage: 0x{:04X}\n", i.usage));
            s.push_str(&format!("- Product: {}\n", or_none(i.product.as_deref())));
            match &i.descriptor {
                Some(hex) => {
                    let bytes = hex.split_whitespace().count();
                    s.push_str(&format!(
                        "- Report descriptor ({bytes} bytes):\n\n```\n{hex}\n```\n"
                    ));
                }
                None => s.push_str(&format!(
                    "- Report descriptor: could not read{}\n",
                    i.error
                        .as_deref()
                        .map(|e| format!(" ({})", one_line(e)))
                        .unwrap_or_default()
                )),
            }
        }

        s.push_str("\n## Light tests\n\n");
        if !self.mic.model.classic_protocol() {
            s.push_str(&format!(
                "Skipped: the {} uses a different lighting protocol and Castlight does not know its commands yet.\n",
                self.mic.model.name()
            ));
        } else if self.tests.is_empty() {
            s.push_str("Skipped: you chose not to run the light tests.\n");
        } else {
            s.push_str("| # | What Castlight sent | What you saw |\n");
            s.push_str("| --- | --- | --- |\n");
            for (n, (test, result)) in self.tests.iter().enumerate() {
                let saw = match result {
                    TestResult::Answered(a) => one_line(&a.label()),
                    TestResult::Failed(e) => format!("could not run: {}", one_line(e)),
                };
                s.push_str(&format!("| {} | {} | {} |\n", n + 1, test.label, saw));
            }
        }

        if !self.notes.is_empty() {
            s.push_str("\n## Notes\n\n");
            for note in &self.notes {
                s.push_str(&format!("- {}\n", one_line(note)));
            }
        }

        s
    }
}

/// Title of the issue the report is meant for, e.g. `[Device] QuadCast 2`.
pub fn issue_title(model: MicModel) -> String {
    format!("[Device] {}", model.name())
}

/// Link to the device-support issue form, prefilled with the title and the
/// model dropdown.
///
/// GitHub prefills issue-form fields from query parameters named after the
/// field `id`, which is why the parameter is `model` and the value is the
/// option text (`QuadCast 2 S`, not `quadcast-2s`).
pub fn issue_url(model: MicModel) -> String {
    format!(
        "{ISSUE_URL}&title={}&model={}",
        url_encode(&issue_title(model)),
        url_encode(model.name())
    )
}

/// Percent-encode `text` for use in a URL query parameter.
fn url_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// The last thing `castlight probe` prints.
///
/// `copied` says whether the clipboard step worked and `opened_browser`
/// whether the issue form was opened; the message only promises what actually
/// happened.
pub fn share_message(copied: bool, opened_browser: bool, path: &str) -> String {
    match (copied, opened_browser) {
        (true, true) => format!(
            "Your report is copied. In the browser, click the '{ISSUE_REPORT_FIELD}' box and press Ctrl+V, then submit. (It's also saved here: {path})"
        ),
        (true, false) => format!(
            "Your report is copied. Open {ISSUE_URL} and click the '{ISSUE_REPORT_FIELD}' box, then press Ctrl+V and submit. (It's also saved here: {path})"
        ),
        (false, true) => format!(
            "Could not copy the report to the clipboard. Drag the report file into the '{ISSUE_REPORT_FIELD}' box in the browser, or open it and paste its contents. (It's saved here: {path})"
        ),
        (false, false) => format!(
            "Could not copy the report to the clipboard. Open {path}, copy its contents into the '{ISSUE_REPORT_FIELD}' box at {ISSUE_URL}, and submit."
        ),
    }
}

/// Everything the probe needs from the outside world.
///
/// The CLI implements this with `hidapi`; tests implement it with canned data,
/// so no microphone is ever touched.
pub trait Hardware {
    /// Recognised microphones that are connected right now.
    fn detected(&mut self) -> Result<Vec<DetectedMic>, String>;

    /// Every HID interface of `mic`, with report descriptors where possible.
    fn describe(&mut self, mic: &DetectedMic) -> Result<DeviceDetails, String>;

    /// Stream `test` on interface 0 for [`TEST_DURATION`], then stop.
    fn run_light_test(&mut self, mic: &DetectedMic, test: &LightTest) -> Result<(), String>;
}

/// What went wrong while running the probe.
#[derive(Debug)]
pub enum ProbeError {
    Io(io::Error),
    Hardware(String),
}

impl fmt::Display for ProbeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ProbeError::Io(e) => write!(f, "could not read or write the terminal: {e}"),
            ProbeError::Hardware(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for ProbeError {}

impl From<io::Error> for ProbeError {
    fn from(e: io::Error) -> Self {
        ProbeError::Io(e)
    }
}

/// Run the whole conversation.
///
/// Returns `Ok(None)` when there is nothing to report (the user stopped, or no
/// mic was found), and `Ok(Some(report))` when the report should be written.
pub fn run<H, R, W>(
    hardware: &mut H,
    input: &mut R,
    out: &mut W,
    castlight_version: &str,
    platform: &str,
) -> Result<Option<Report>, ProbeError>
where
    H: Hardware,
    R: BufRead,
    W: Write,
{
    writeln!(out, "Castlight probe")?;
    writeln!(out)?;
    writeln!(out, "1. Before we start")?;
    writeln!(out)?;
    writeln!(
        out,
        "   This guided test takes about two minutes. Castlight will collect"
    )?;
    writeln!(
        out,
        "   details about your microphone, try a few lighting commands, and"
    )?;
    writeln!(out, "   write a report you can paste into a GitHub issue.")?;
    writeln!(out)?;
    writeln!(
        out,
        "   Please close HyperX NGENUITY and any running Castlight app"
    )?;
    writeln!(out, "   first, so they do not interfere with the lights.")?;
    writeln!(out)?;
    if !ask_yes_no(input, out, "Continue?")? {
        writeln!(out)?;
        writeln!(out, "No problem. Nothing was sent to your mic.")?;
        writeln!(out, "Run `castlight probe` again when you are ready.")?;
        return Ok(None);
    }

    let mics = hardware.detected().map_err(ProbeError::Hardware)?;

    writeln!(out)?;
    writeln!(out, "2. Your microphone")?;
    writeln!(out)?;
    if mics.is_empty() {
        writeln!(
            out,
            "   Castlight did not find a microphone it knows. That is fine!"
        )?;
        writeln!(out)?;
        writeln!(
            out,
            "   Please run this in PowerShell and paste the result into the issue:"
        )?;
        writeln!(out)?;
        writeln!(out, "   {PNP_HINT}")?;
        writeln!(out)?;
        writeln!(
            out,
            "   Then open an issue at {ISSUE_URL} and paste the output there."
        )?;
        return Ok(None);
    }

    for (n, mic) in mics.iter().enumerate() {
        writeln!(out, "   {}) {}", n + 1, mic.label())?;
    }
    writeln!(out)?;
    let chosen = if mics.len() == 1 {
        0
    } else {
        match ask_number(input, out, "   Which one should we test?", mics.len())? {
            Some(index) => index,
            None => {
                writeln!(out)?;
                writeln!(out, "No more input. Nothing was sent to your mic.")?;
                return Ok(None);
            }
        }
    };
    let mic = mics[chosen].clone();
    writeln!(out, "   Testing {}.", mic.label())?;

    writeln!(out)?;
    writeln!(out, "3. Device details")?;
    writeln!(out)?;
    writeln!(
        out,
        "   Reading the HID interfaces of your {}...",
        mic.model.name()
    )?;
    let details = hardware.describe(&mic).map_err(ProbeError::Hardware)?;
    writeln!(
        out,
        "   Found {} HID interface(s):",
        details.interfaces.len()
    )?;
    for i in &details.interfaces {
        let descriptor = match &i.descriptor {
            Some(hex) => format!(
                "report descriptor, {} bytes",
                hex.split_whitespace().count()
            ),
            None => "report descriptor not readable".to_string(),
        };
        writeln!(
            out,
            "   - interface {}, usage page 0x{:04X}, usage 0x{:04X}: {descriptor}",
            i.interface, i.usage_page, i.usage
        )?;
    }

    let mut tests = Vec::new();
    let mut notes = Vec::new();

    writeln!(out)?;
    writeln!(out, "4. Light tests")?;
    writeln!(out)?;
    if !mic.model.classic_protocol() {
        writeln!(
            out,
            "   Skipped. The {} uses a different lighting protocol, and",
            mic.model.name()
        )?;
        writeln!(
            out,
            "   Castlight does not know its commands yet. The device details"
        )?;
        writeln!(out, "   above are the useful part of this report.")?;
    } else {
        writeln!(
            out,
            "   Castlight does not know which slot lights which part of your"
        )?;
        writeln!(
            out,
            "   mic yet, so just watch what changes on the microphone itself."
        )?;
        writeln!(out)?;
        writeln!(
            out,
            "   Castlight will now send lighting commands to your mic. This"
        )?;
        writeln!(out, "   is the same kind of command NGENUITY sends.")?;
        writeln!(out)?;
        if ask_yes_no(input, out, "Continue?")? {
            run_tests(hardware, input, out, &mic, &mut tests, &mut notes)?;
        } else {
            writeln!(out)?;
            writeln!(
                out,
                "   No problem. The light tests were skipped; the device details"
            )?;
            writeln!(out, "   above still go into the report.")?;
        }
    }

    Ok(Some(Report {
        castlight_version: castlight_version.to_string(),
        platform: platform.to_string(),
        mic,
        details,
        tests,
        notes,
    }))
}

fn run_tests<H, R, W>(
    hardware: &mut H,
    input: &mut R,
    out: &mut W,
    mic: &DetectedMic,
    tests: &mut Vec<(LightTest, TestResult)>,
    notes: &mut Vec<String>,
) -> Result<(), ProbeError>
where
    H: Hardware,
    R: BufRead,
    W: Write,
{
    let total = LIGHT_TESTS.len();
    for (n, test) in LIGHT_TESTS.iter().enumerate() {
        writeln!(out)?;
        writeln!(out, "   Test {} of {}: {}", n + 1, total, test.label)?;
        write!(
            out,
            "   Sending frames for {} seconds...",
            TEST_DURATION.as_secs()
        )?;
        out.flush()?;
        match hardware.run_light_test(mic, test) {
            Ok(()) => {
                writeln!(out, " done.")?;
                writeln!(out)?;
                let answer = ask_answer(input, out)?;
                tests.push((*test, TestResult::Answered(answer)));
            }
            Err(e) => {
                writeln!(out)?;
                writeln!(out, "   Stopped: {e}")?;
                writeln!(out, "   Your mic is back to its own lighting effect.")?;
                notes.push(format!("Test {} stopped early: {e}", n + 1));
                tests.push((*test, TestResult::Failed(e)));
                break;
            }
        }
    }
    Ok(())
}

/// Collapse [`crate::device::list`] output into one entry per physical mic.
pub fn detected_from(devices: &[DeviceInfo]) -> Vec<DetectedMic> {
    let mut mics: Vec<DetectedMic> = Vec::new();
    for d in devices {
        if let Some(existing) = mics.iter_mut().find(|m| {
            m.vendor_id == d.vendor_id && m.product_id == d.product_id && m.serial == d.serial
        }) {
            if existing.product.is_none() {
                existing.product = d.product.clone();
            }
            continue;
        }
        mics.push(DetectedMic {
            vendor_id: d.vendor_id,
            product_id: d.product_id,
            model: d.model,
            product: d.product.clone(),
            serial: d.serial.clone(),
        });
    }
    mics
}

/// Space-separated hex bytes, 16 per line.
pub fn hex_dump(bytes: &[u8]) -> String {
    let mut out = String::new();
    for (i, b) in bytes.iter().enumerate() {
        if i > 0 {
            if i % 16 == 0 {
                out.push('\n');
            } else {
                out.push(' ');
            }
        }
        out.push_str(&format!("{b:02X}"));
    }
    out
}

fn support_label(support: Support) -> &'static str {
    match support {
        Support::Supported => "supported",
        Support::Untested => "untested",
    }
}

fn or_none(value: Option<&str>) -> &str {
    value.unwrap_or("(none)")
}

/// Keep a value usable inside a Markdown table cell or list item.
fn one_line(text: &str) -> String {
    text.replace(['\r', '\n'], " ").replace('|', "\\|")
}

fn read_line<R: BufRead>(input: &mut R) -> io::Result<Option<String>> {
    let mut line = String::new();
    if input.read_line(&mut line)? == 0 {
        Ok(None)
    } else {
        Ok(Some(line.trim().to_string()))
    }
}

fn ask_yes_no<R: BufRead, W: Write>(input: &mut R, out: &mut W, prompt: &str) -> io::Result<bool> {
    loop {
        write!(out, "{prompt} (y/n) ")?;
        out.flush()?;
        let Some(line) = read_line(input)? else {
            return Ok(false);
        };
        match line.to_ascii_lowercase().as_str() {
            "y" | "yes" => return Ok(true),
            "n" | "no" => return Ok(false),
            _ => writeln!(out, "   Please answer y or n.")?,
        }
    }
}

fn ask_number<R: BufRead, W: Write>(
    input: &mut R,
    out: &mut W,
    prompt: &str,
    count: usize,
) -> io::Result<Option<usize>> {
    loop {
        write!(out, "{prompt} (1-{count}) ")?;
        out.flush()?;
        let Some(line) = read_line(input)? else {
            return Ok(None);
        };
        match line.parse::<usize>() {
            Ok(n) if (1..=count).contains(&n) => return Ok(Some(n - 1)),
            _ => writeln!(out, "   Please type a number from 1 to {count}.")?,
        }
    }
}

fn ask_answer<R: BufRead, W: Write>(input: &mut R, out: &mut W) -> io::Result<Answer> {
    writeln!(out, "   What did you see?")?;
    writeln!(out, "     a) only the top lit")?;
    writeln!(out, "     b) only the bottom lit")?;
    writeln!(out, "     c) both lit")?;
    writeln!(out, "     d) nothing changed / still the wave")?;
    writeln!(out, "     e) something else")?;
    loop {
        write!(out, "   Answer (a-e) ")?;
        out.flush()?;
        let Some(line) = read_line(input)? else {
            return Ok(Answer::Other("no answer recorded".to_string()));
        };
        match line.to_ascii_lowercase().as_str() {
            "a" => return Ok(Answer::TopOnly),
            "b" => return Ok(Answer::BottomOnly),
            "c" => return Ok(Answer::Both),
            "d" => return Ok(Answer::NothingChanged),
            "e" => {
                write!(out, "   Describe what you saw in a few words: ")?;
                out.flush()?;
                let description = read_line(input)?.unwrap_or_default();
                let description = if description.is_empty() {
                    "no description given".to_string()
                } else {
                    description
                };
                return Ok(Answer::Other(description));
            }
            _ => writeln!(out, "   Please answer with a letter from a to e.")?,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn quadcast_s() -> DetectedMic {
        DetectedMic {
            vendor_id: 0x0951,
            product_id: 0x171F,
            model: MicModel::QuadCastS,
            product: Some("HyperX QuadCast S".to_string()),
            serial: Some("ABC123".to_string()),
        }
    }

    fn details(model: MicModel) -> DeviceDetails {
        DeviceDetails {
            vendor_id: 0x0951,
            product_id: 0x171F,
            model,
            product: Some("HyperX QuadCast S".to_string()),
            interfaces: vec![
                InterfaceInfo {
                    interface: 0,
                    usage_page: 0xFF00,
                    usage: 0x0001,
                    product: Some("HyperX QuadCast S".to_string()),
                    descriptor: Some(hex_dump(&[0x06, 0x00, 0xFF, 0x09, 0x01])),
                    error: None,
                },
                InterfaceInfo {
                    interface: 1,
                    usage_page: 0x000C,
                    usage: 0x0001,
                    product: None,
                    descriptor: None,
                    error: Some("hid error: access denied".to_string()),
                },
            ],
        }
    }

    struct FakeHardware {
        mics: Vec<DetectedMic>,
        details: DeviceDetails,
        fail_on: Option<usize>,
        runs: usize,
        described: usize,
    }

    impl FakeHardware {
        fn with_mics(mics: Vec<DetectedMic>, model: MicModel) -> Self {
            FakeHardware {
                mics,
                details: details(model),
                fail_on: None,
                runs: 0,
                described: 0,
            }
        }
    }

    impl Hardware for FakeHardware {
        fn detected(&mut self) -> Result<Vec<DetectedMic>, String> {
            Ok(self.mics.clone())
        }

        fn describe(&mut self, _mic: &DetectedMic) -> Result<DeviceDetails, String> {
            self.described += 1;
            Ok(self.details.clone())
        }

        fn run_light_test(&mut self, _mic: &DetectedMic, _test: &LightTest) -> Result<(), String> {
            self.runs += 1;
            if Some(self.runs) == self.fail_on {
                Err("could not send frames".to_string())
            } else {
                Ok(())
            }
        }
    }

    fn run_flow(hw: &mut FakeHardware, script: &str) -> (Option<Report>, String) {
        let mut input = Cursor::new(script.as_bytes());
        let mut out = Vec::new();
        let report = run(
            hw,
            &mut input,
            &mut out,
            "0.1.0",
            "Microsoft Windows [Version 10.0.1]",
        )
        .expect("the flow should not fail");
        (report, String::from_utf8(out).expect("utf-8 output"))
    }

    #[test]
    fn yes_no_accepts_words_and_reports_bad_input() {
        let mut out = Vec::new();
        let mut input = Cursor::new(b"maybe\nYES\n".as_slice());
        assert!(ask_yes_no(&mut input, &mut out, "Continue?").unwrap());
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("Please answer y or n."));
    }

    #[test]
    fn yes_no_stops_at_end_of_input() {
        let mut out = Vec::new();
        let mut input = Cursor::new(b"".as_slice());
        assert!(!ask_yes_no(&mut input, &mut out, "Continue?").unwrap());
    }

    #[test]
    fn number_retries_until_in_range() {
        let mut out = Vec::new();
        let mut input = Cursor::new(b"0\n99\n2\n".as_slice());
        let picked = ask_number(&mut input, &mut out, "Which one?", 3).unwrap();
        assert_eq!(picked, Some(1));
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("from 1 to 3"));
    }

    #[test]
    fn answers_map_to_choices() {
        let cases = [
            ("a\n", Answer::TopOnly),
            ("b\n", Answer::BottomOnly),
            ("c\n", Answer::Both),
            ("d\n", Answer::NothingChanged),
            (
                "e\nblinking purple\n",
                Answer::Other("blinking purple".to_string()),
            ),
        ];
        for (script, expected) in cases {
            let mut out = Vec::new();
            let mut input = Cursor::new(script.as_bytes());
            assert_eq!(ask_answer(&mut input, &mut out).unwrap(), expected);
        }
    }

    #[test]
    fn bad_answer_letter_is_asked_again() {
        let mut out = Vec::new();
        let mut input = Cursor::new(b"z\nc\n".as_slice());
        assert_eq!(ask_answer(&mut input, &mut out).unwrap(), Answer::Both);
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("letter from a to e"));
    }

    #[test]
    fn full_flow_with_fake_answers() {
        let mut hw = FakeHardware::with_mics(vec![quadcast_s()], MicModel::QuadCastS);
        let (report, screen) = run_flow(&mut hw, "y\ny\na\nb\nc\nd\ne\nstrobing red\n");
        let report = report.expect("a report");

        assert_eq!(hw.runs, LIGHT_TESTS.len(), "every test ran");
        assert_eq!(report.tests.len(), LIGHT_TESTS.len());
        assert!(screen.contains("1. Before we start"));
        assert!(screen.contains("4. Light tests"));
        assert!(screen.contains("Castlight will now send lighting commands"));
        assert!(!screen.contains("Please answer y or n."));

        let md = report.to_markdown();
        assert!(md.contains("# Castlight probe report"));
        assert!(md.contains("Castlight version: 0.1.0"));
        assert!(md.contains("Windows version: Microsoft Windows [Version 10.0.1]"));
        assert!(md.contains("Model: QuadCast S (untested)"));
        assert!(md.contains("USB ID: 0951:171F"));
        assert!(md.contains("#### Interface 0"));
        assert!(md.contains("06 00 FF 09 01"));
        assert!(md.contains("| 1 | slot 1 red, slot 2 off | a) only the top lit |"));
        assert!(md.contains("| 2 | slot 1 off, slot 2 red | b) only the bottom lit |"));
        assert!(md.contains("| 3 | both slots green | c) both lit |"));
        assert!(md.contains("| 4 | both slots blue | d) nothing changed / still the wave |"));
        assert!(md.contains("| 5 | both slots white at 25% | e) something else: strobing red |"));
        assert!(screen.contains("Test 1 of 5: slot 1 red, slot 2 off"));
        assert!(!screen.contains("bottom red, top off"));
    }

    #[test]
    fn report_never_contains_the_serial_number() {
        let mut mic = quadcast_s();
        mic.serial = Some("SN-LEAK-1234".to_string());
        let report = Report {
            castlight_version: "0.1.0".to_string(),
            platform: "Windows".to_string(),
            mic,
            details: details(MicModel::QuadCastS),
            tests: vec![(LIGHT_TESTS[0], TestResult::Answered(Answer::Both))],
            notes: Vec::new(),
        };
        let md = report.to_markdown();
        assert!(!md.contains("SN-LEAK-1234"), "the serial must not leak");
        assert!(
            !md.to_ascii_lowercase().contains("serial"),
            "the report should not even have a serial field"
        );
    }

    #[test]
    fn quadcast_2_report_says_what_is_known_so_far() {
        let mic = DetectedMic {
            vendor_id: 0x03F0,
            product_id: 0x09AF,
            model: MicModel::QuadCast2,
            product: Some("HyperX QuadCast 2".to_string()),
            serial: Some("ZZZ".to_string()),
        };
        let report = Report {
            castlight_version: "0.1.0".to_string(),
            platform: "Windows".to_string(),
            mic,
            details: details(MicModel::QuadCast2),
            tests: Vec::new(),
            notes: Vec::new(),
        };
        let md = report.to_markdown();
        assert!(md.contains("## Known so far"));
        assert!(md.contains(
            "QuadCast 2: slot 1 = bottom, slot 2 = top; brightness comes from the red value only."
        ));

        let other = Report {
            castlight_version: "0.1.0".to_string(),
            platform: "Windows".to_string(),
            mic: quadcast_s(),
            details: details(MicModel::QuadCastS),
            tests: Vec::new(),
            notes: Vec::new(),
        };
        assert!(!other.to_markdown().contains("Known so far"));
    }

    #[test]
    fn user_can_decline_at_the_start() {
        let mut hw = FakeHardware::with_mics(vec![quadcast_s()], MicModel::QuadCastS);
        let (report, screen) = run_flow(&mut hw, "n\n");
        assert!(report.is_none());
        assert_eq!(hw.described, 0);
        assert_eq!(hw.runs, 0);
        assert!(screen.contains("Nothing was sent to your mic."));
    }

    #[test]
    fn no_mic_found_points_at_the_powershell_hint() {
        let mut hw = FakeHardware::with_mics(Vec::new(), MicModel::QuadCastS);
        let (report, screen) = run_flow(&mut hw, "y\n");
        assert!(report.is_none());
        assert!(screen.contains(PNP_HINT));
        assert!(screen.contains(ISSUE_URL));
        assert_eq!(hw.described, 0);
    }

    #[test]
    fn several_mics_can_be_picked_by_number() {
        let duo = DetectedMic {
            vendor_id: 0x03F0,
            product_id: 0x098C,
            model: MicModel::DuoCast,
            product: Some("HyperX DuoCast".to_string()),
            serial: Some("DUO".to_string()),
        };
        let mut hw = FakeHardware::with_mics(vec![quadcast_s(), duo], MicModel::QuadCastS);
        let (report, screen) = run_flow(&mut hw, "y\n2\ny\nc\nc\nc\nc\nc\n");
        let report = report.expect("a report");
        assert!(screen.contains("1) QuadCast S (untested)"));
        assert!(screen.contains("2) DuoCast (untested)"));
        assert_eq!(report.mic.model, MicModel::DuoCast);
        assert!(report.to_markdown().contains("Model: DuoCast (untested)"));
    }

    #[test]
    fn declining_the_light_tests_still_produces_a_report() {
        let mut hw = FakeHardware::with_mics(vec![quadcast_s()], MicModel::QuadCastS);
        let (report, _) = run_flow(&mut hw, "y\nn\n");
        let report = report.expect("a report");
        assert_eq!(hw.runs, 0);
        assert!(report.tests.is_empty());
        assert!(report
            .to_markdown()
            .contains("Skipped: you chose not to run the light tests."));
    }

    #[test]
    fn quadcast_2s_skips_the_light_tests_and_says_why() {
        let mic = DetectedMic {
            vendor_id: 0x03F0,
            product_id: 0x02B5,
            model: MicModel::QuadCast2S,
            product: Some("HyperX QuadCast 2 S".to_string()),
            serial: None,
        };
        let mut hw = FakeHardware::with_mics(vec![mic], MicModel::QuadCast2S);
        let (report, screen) = run_flow(&mut hw, "y\n");
        let report = report.expect("a report");
        assert_eq!(hw.runs, 0);
        assert!(screen.contains("uses a different lighting protocol"));
        let md = report.to_markdown();
        assert!(md.contains("uses a different lighting protocol"));
        assert!(!md.contains("| # | What Castlight sent |"));
    }

    #[test]
    fn a_send_error_stops_the_tests_and_is_reported() {
        let mut hw = FakeHardware::with_mics(vec![quadcast_s()], MicModel::QuadCastS);
        hw.fail_on = Some(2);
        let (report, screen) = run_flow(&mut hw, "y\ny\nc\n");
        let report = report.expect("a report");
        assert_eq!(hw.runs, 2);
        assert_eq!(report.tests.len(), 2);
        assert!(matches!(report.tests[1].1, TestResult::Failed(_)));
        assert!(screen.contains("Stopped: could not send frames"));
        let md = report.to_markdown();
        assert!(
            md.contains("| 2 | slot 1 off, slot 2 red | could not run: could not send frames |")
        );
        assert!(md.contains("## Notes"));
    }

    #[test]
    fn interfaces_are_grouped_into_one_mic() {
        let devices = vec![
            DeviceInfo {
                path: "p0".to_string(),
                vendor_id: 0x03F0,
                product_id: 0x02B5,
                interface: 0,
                usage_page: 0xFF00,
                usage: 1,
                model: MicModel::QuadCast2S,
                product: None,
                serial: Some("S1".to_string()),
            },
            DeviceInfo {
                path: "p1".to_string(),
                vendor_id: 0x03F0,
                product_id: 0x02B5,
                interface: 1,
                usage_page: 0x000C,
                usage: 1,
                model: MicModel::QuadCast2S,
                product: Some("HyperX QuadCast 2 S".to_string()),
                serial: Some("S1".to_string()),
            },
        ];
        let mics = detected_from(&devices);
        assert_eq!(mics.len(), 1);
        assert_eq!(mics[0].product.as_deref(), Some("HyperX QuadCast 2 S"));
    }

    #[test]
    fn hex_dump_wraps_after_sixteen_bytes() {
        let bytes: Vec<u8> = (0..17).collect();
        let text = hex_dump(&bytes);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0], "00 01 02 03 04 05 06 07 08 09 0A 0B 0C 0D 0E 0F");
        assert_eq!(lines[1], "10");
    }

    #[test]
    fn report_keeps_free_text_on_one_line() {
        let report = Report {
            castlight_version: "0.1.0".to_string(),
            platform: "Windows".to_string(),
            mic: quadcast_s(),
            details: details(MicModel::QuadCastS),
            tests: vec![(
                LIGHT_TESTS[0],
                TestResult::Answered(Answer::Other("red | then\nblue".to_string())),
            )],
            notes: vec!["one\ntwo".to_string()],
        };
        let md = report.to_markdown();
        assert!(md.contains("e) something else: red \\| then blue"));
        assert!(md.contains("- one two"));
    }

    #[test]
    fn issue_url_prefills_the_title_and_model_field() {
        assert_eq!(issue_title(MicModel::QuadCast2), "[Device] QuadCast 2");

        let url = issue_url(MicModel::QuadCast2S);
        assert!(url.starts_with(ISSUE_URL), "{url}");
        assert!(
            url.contains("&title=%5BDevice%5D%20QuadCast%202%20S"),
            "{url}"
        );
        assert!(url.contains("&model=QuadCast%202%20S"), "{url}");
        assert!(!url.contains(' '), "the URL must not contain raw spaces");
        assert!(!url.contains('['), "the title must be encoded");

        let duo = issue_url(MicModel::DuoCast);
        assert!(duo.ends_with("&title=%5BDevice%5D%20DuoCast&model=DuoCast"));
    }

    #[test]
    fn url_encoding_covers_reserved_and_non_ascii_text() {
        assert_eq!(url_encode("A-Z a_z.~"), "A-Z%20a_z.~");
        assert_eq!(url_encode("a&b=c?d#e/f"), "a%26b%3Dc%3Fd%23e%2Ff");
        assert_eq!(url_encode("é"), "%C3%A9");
    }

    #[test]
    fn share_message_only_promises_what_happened() {
        let path = r"C:\Users\me\castlight-probe-report.md";

        let both = share_message(true, true, path);
        assert!(both.starts_with("Your report is copied."));
        assert!(both.contains("click the 'Probe report' box and press Ctrl+V, then submit"));
        assert!(both.contains(path));

        let no_browser = share_message(true, false, path);
        assert!(no_browser.starts_with("Your report is copied."));
        assert!(no_browser.contains(ISSUE_URL));
        assert!(!no_browser.contains("In the browser"));

        let no_copy = share_message(false, true, path);
        assert!(no_copy.starts_with("Could not copy the report to the clipboard."));
        assert!(no_copy.contains("'Probe report' box"));
        assert!(no_copy.contains(path));

        let nothing = share_message(false, false, path);
        assert!(nothing.contains(path));
        assert!(nothing.contains(ISSUE_URL));
    }
}
