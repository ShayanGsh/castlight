//! `castlight` command-line tool.

mod desktop;
mod hardware;

use castlight_core::{device, probe, Driver, HidApi, Lighting, Status, Support};
use std::io::{self, Write};
use std::process::ExitCode;
use std::sync::mpsc;
use std::time::Duration;

const USAGE: &str = "\
castlight - control HyperX QuadCast 2 lighting

USAGE:
    castlight set --top <0-100> --bottom <0-100> [--seconds <N>]
    castlight list
    castlight probe

Lighting only stays applied while `castlight set` keeps running.
Without --seconds it runs until you press Ctrl+C.

`castlight probe` is a guided test. It writes castlight-probe-report.md,
copies the report to your clipboard, and can open the device-support form
with the title and model already filled in.";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("set") => cmd_set(&args[1..]),
        Some("list") => cmd_list(),
        Some("probe") => cmd_probe(),
        Some("-h" | "--help" | "help") | None => {
            println!("{USAGE}");
            Ok(())
        }
        Some(other) => Err(format!("unknown command `{other}`\n\n{USAGE}")),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn cmd_list() -> Result<(), String> {
    let mut api = HidApi::new().map_err(|e| e.to_string())?;
    let devices = device::list(&mut api).map_err(|e| e.to_string())?;
    if devices.is_empty() {
        println!("No HyperX microphone found.");
    }
    for d in devices {
        let support = match d.model.support() {
            Support::Supported => "supported",
            Support::Untested => "untested",
        };
        println!(
            "interface {}  {} ({})  {} [{}]  serial={}  {}",
            d.interface,
            d.model.name(),
            support,
            d.product.as_deref().unwrap_or("?"),
            d.model.id(),
            d.serial.as_deref().unwrap_or("?"),
            d.path
        );
    }
    Ok(())
}

fn cmd_probe() -> Result<(), String> {
    let mut hw = hardware::HidHardware::new().map_err(|e| e.to_string())?;
    let stdin = io::stdin();
    let mut input = stdin.lock();
    let stdout = io::stdout();
    let mut out = stdout.lock();

    let report = probe::run(
        &mut hw,
        &mut input,
        &mut out,
        env!("CARGO_PKG_VERSION"),
        &hardware::platform_description(),
    )
    .map_err(|e| e.to_string())?;

    let Some(report) = report else {
        return Ok(());
    };
    let markdown = report.to_markdown();
    let path = std::env::current_dir()
        .map_err(|e| format!("could not find the current folder: {e}"))?
        .join(probe::REPORT_FILE);
    std::fs::write(&path, &markdown)
        .map_err(|e| format!("could not write {}: {e}", path.display()))?;

    (|| -> io::Result<()> {
        writeln!(out)?;
        writeln!(out, "5. Report")?;
        writeln!(out)?;
        writeln!(out, "   Saved to {}", path.display())?;
        writeln!(out)?;
        writeln!(out, "{markdown}")?;
        out.flush()
    })()
    .map_err(|e| e.to_string())?;

    desktop::finish(
        &mut desktop::SystemDesktop,
        &mut input,
        &mut out,
        report.mic.model,
        &markdown,
        &path,
    )
    .map_err(|e| e.to_string())
}

fn cmd_set(args: &[String]) -> Result<(), String> {
    let mut top = None;
    let mut bottom = None;
    let mut seconds = None;
    let mut it = args.iter();
    while let Some(flag) = it.next() {
        let mut value = || it.next().ok_or_else(|| format!("{flag} needs a value"));
        match flag.as_str() {
            "--top" => top = Some(parse_pct(value()?)?),
            "--bottom" => bottom = Some(parse_pct(value()?)?),
            "--seconds" => {
                let v = value()?;
                seconds = Some(
                    v.parse::<f64>()
                        .map_err(|_| format!("invalid --seconds `{v}`"))?,
                );
            }
            other => return Err(format!("unknown option `{other}`")),
        }
    }
    let lighting = Lighting::new(
        top.ok_or("missing --top")?,
        bottom.ok_or("missing --bottom")?,
    );

    let driver = Driver::start(lighting, |s| match s {
        Status::Connected { path, model } => {
            eprintln!("connected: {} ({}) {path}", model.id(), model.name())
        }
        Status::Unsupported { model } => eprintln!(
            "detected {} ({}), but Castlight does not support it yet",
            model.name(),
            model.id()
        ),
        Status::Disconnected { reason } => eprintln!("waiting for device: {reason}"),
    })
    .map_err(|e| e.to_string())?;
    eprintln!("top={}% bottom={}%", lighting.top, lighting.bottom);

    // Run for the requested time, or until Ctrl+C closes stdin's process.
    let (_keep, rx) = mpsc::channel::<()>();
    match seconds {
        Some(s) => {
            let _ = rx.recv_timeout(Duration::from_secs_f64(s));
        }
        None => {
            let _ = rx.recv();
        }
    }
    driver.stop();
    Ok(())
}

fn parse_pct(v: &str) -> Result<u8, String> {
    match v.parse::<u8>() {
        Ok(n) if n <= 100 => Ok(n),
        _ => Err(format!("`{v}` is not a number from 0 to 100")),
    }
}
