//! `castlight` command-line tool.

mod desktop;
mod hardware;

use castlight_core::{
    device, probe, Driver, Effect, HidApi, Lighting, Phase, Scene, Status, Support, ZoneEffect,
};
use std::io::{self, Write};
use std::process::ExitCode;
use std::sync::mpsc;
use std::time::Duration;

const USAGE: &str = "\
castlight - control HyperX QuadCast 2 lighting

USAGE:
    castlight set --top <0-100> --bottom <0-100> [--seconds <N>]
    castlight set --effect <name> [--speed <1-100>] [--min <0-100>] [--max <0-100>]
                  [--phase sync|alternate|travel] [--seconds <N>]
    castlight set --mic-wave
    castlight list
    castlight probe

Effects: solid, breathing, pulse, blink, heartbeat, flicker, lightning.
`--effect` runs one effect on both zones; `--phase` offsets the top zone
(sync = together, alternate = half a cycle, travel = a quarter cycle).
Speeds run from 1 (slow, 8 s cycle) to 100 (fast). Blink and lightning are
capped at three on/off changes per second for photosensitivity.

Lighting only stays applied while `castlight set` keeps running.
Without --seconds it runs until you press Ctrl+C.

`castlight set --mic-wave` sends nothing and exits immediately: the mic then
falls back to its own built-in wave effect. It does not touch a Castlight app
that is already streaming.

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
    let mut effect = None;
    let mut speed = None;
    let mut min = None;
    let mut max = None;
    let mut phase = None;
    let mut seconds = None;
    let mut mic_wave = false;
    let mut it = args.iter();
    while let Some(flag) = it.next() {
        let mut value = || it.next().ok_or_else(|| format!("{flag} needs a value"));
        match flag.as_str() {
            "--top" => top = Some(parse_pct(value()?)?),
            "--bottom" => bottom = Some(parse_pct(value()?)?),
            "--effect" => effect = Some(parse_effect(value()?)?),
            "--speed" => speed = Some(parse_speed(value()?)?),
            "--min" => min = Some(parse_pct(value()?)?),
            "--max" => max = Some(parse_pct(value()?)?),
            "--phase" => phase = Some(parse_phase(value()?)?),
            "--mic-wave" => mic_wave = true,
            "--seconds" => seconds = Some(parse_seconds(value()?)?),
            other => return Err(format!("unknown option `{other}`")),
        }
    }

    let (scene, summary) = if mic_wave {
        if top.is_some()
            || bottom.is_some()
            || effect.is_some()
            || speed.is_some()
            || min.is_some()
            || max.is_some()
            || phase.is_some()
        {
            return Err("--mic-wave cannot be combined with lighting options".into());
        }
        // Sending nothing is the whole point: the mic reverts to its own wave
        // once frames stop, so there is nothing to drive here.
        println!("Handed the lights back to the mic's built-in wave effect.");
        return Ok(());
    } else if let Some(effect) = effect {
        if top.is_some() || bottom.is_some() {
            return Err("use either --top/--bottom or --effect, not both".into());
        }
        let zone = ZoneEffect::new(
            effect,
            speed.unwrap_or(50),
            min.unwrap_or(0),
            max.unwrap_or(100),
        );
        let phase = phase.unwrap_or(Phase::Sync);
        let summary = format!(
            "effect={} speed={} min={}% max={}% phase={}",
            effect_name(effect),
            zone.speed,
            zone.min,
            zone.max,
            phase_name(phase)
        );
        (
            Scene::Linked {
                effect: zone,
                phase,
            },
            summary,
        )
    } else {
        if speed.is_some() || min.is_some() || max.is_some() || phase.is_some() {
            return Err("--speed, --min, --max and --phase need --effect".into());
        }
        let lighting = Lighting::new(
            top.ok_or("missing --top or --effect")?,
            bottom.ok_or("missing --bottom or --effect")?,
        );
        (
            Scene::from(lighting),
            format!("top={}% bottom={}%", lighting.top, lighting.bottom),
        )
    };

    let driver = Driver::start(scene, |s| match s {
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
    eprintln!("{summary}");

    // Run for the requested time, or until Ctrl+C closes stdin's process.
    let (_keep, rx) = mpsc::channel::<()>();
    match seconds {
        Some(s) => {
            let _ = rx.recv_timeout(s);
        }
        None => {
            let _ = rx.recv();
        }
    }
    driver.stop();
    Ok(())
}

fn effect_name(effect: Effect) -> &'static str {
    match effect {
        Effect::Solid => "solid",
        Effect::Breathing => "breathing",
        Effect::Pulse => "pulse",
        Effect::Blink => "blink",
        Effect::Heartbeat => "heartbeat",
        Effect::Flicker => "flicker",
        Effect::Lightning => "lightning",
    }
}

fn phase_name(phase: Phase) -> &'static str {
    match phase {
        Phase::Sync => "sync",
        Phase::Alternate => "alternate",
        Phase::Travel => "travel",
    }
}

fn parse_effect(v: &str) -> Result<Effect, String> {
    match v {
        "solid" => Ok(Effect::Solid),
        "breathing" => Ok(Effect::Breathing),
        "pulse" => Ok(Effect::Pulse),
        "blink" => Ok(Effect::Blink),
        "heartbeat" => Ok(Effect::Heartbeat),
        "flicker" => Ok(Effect::Flicker),
        "lightning" => Ok(Effect::Lightning),
        _ => Err(format!(
            "`{v}` is not an effect (solid, breathing, pulse, blink, heartbeat, flicker, lightning)"
        )),
    }
}

fn parse_phase(v: &str) -> Result<Phase, String> {
    match v {
        "sync" => Ok(Phase::Sync),
        "alternate" => Ok(Phase::Alternate),
        "travel" => Ok(Phase::Travel),
        _ => Err(format!("`{v}` is not a phase (sync, alternate, travel)")),
    }
}

fn parse_pct(v: &str) -> Result<u8, String> {
    match v.parse::<u8>() {
        Ok(n) if n <= 100 => Ok(n),
        _ => Err(format!("`{v}` is not a number from 0 to 100")),
    }
}

fn parse_speed(v: &str) -> Result<u8, String> {
    match v.parse::<u8>() {
        Ok(n) if (1..=100).contains(&n) => Ok(n),
        _ => Err(format!("`{v}` is not a number from 1 to 100")),
    }
}

/// Longest accepted `--seconds`: one day, so a typo cannot run for a year.
const MAX_SECONDS: f64 = 86_400.0;

/// `--seconds`: a finite, positive duration of at most a day.
///
/// `Duration::from_secs_f64` panics on negative, NaN and infinite values, so
/// they have to be rejected here with an ordinary error message.
fn parse_seconds(v: &str) -> Result<Duration, String> {
    let seconds = v
        .parse::<f64>()
        .map_err(|_| format!("`{v}` is not a number of seconds from 0 to 86400"))?;
    if !seconds.is_finite() || seconds <= 0.0 || seconds > MAX_SECONDS {
        return Err(format!("`{v}` is not a number of seconds from 0 to 86400"));
    }
    Ok(Duration::from_secs_f64(seconds))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seconds_accepts_a_short_positive_duration() {
        assert_eq!(parse_seconds("0.5").unwrap(), Duration::from_millis(500));
        assert_eq!(parse_seconds("60").unwrap(), Duration::from_secs(60));
        assert_eq!(parse_seconds("86400").unwrap(), Duration::from_secs(86_400));
    }

    #[test]
    fn seconds_rejects_zero_negative_and_nonsense() {
        for value in [
            "0", "-1", "-0.5", "NaN", "nan", "inf", "-inf", "1e999", "x", "",
        ] {
            assert!(
                parse_seconds(value).is_err(),
                "`{value}` should have been rejected"
            );
        }
    }

    #[test]
    fn seconds_rejects_more_than_a_day() {
        assert!(parse_seconds("86400.5").is_err());
        assert!(parse_seconds("1e10").is_err());
    }
}
