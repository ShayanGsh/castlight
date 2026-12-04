# Castlight — notes for coding agents

Castlight is a small tray app that controls the lighting of a **HyperX QuadCast 2** microphone,
replacing HyperX NGENUITY (which leaks memory). Goal: tiny, reliable, runs all day.

## Layout
- `crates/castlight-core` — protocol (`protocol.rs`), device access (`device.rs`), streaming thread (`driver.rs`). No UI code here.
- `crates/castlight-cli` — `castlight` binary (`set`, `list`).
- `app/` — Tauri 2 desktop app (Svelte 5 + Tailwind) — being added.

## Hardware facts (verified, do not change without being told)
- Lighting device: USB `03F0:09AF`, interface 0. Audio is a different device; never touch it.
- Frame = two 64-byte HID feature reports (report id 0): header `04 F2 00.. [8]=01`, then data with `81 R G B` per zone.
- Slot 0 = **bottom** zone, slot 4 = **top** zone. Brightness only (0–100), scaled into the RGB bytes.
- Frames must be sent continuously (~55 ms). If they stop, the mic reverts to its built-in wave effect.

## Toolchain (Windows)
- Rust stable **GNU** toolchain. No MSVC/Visual Studio is installed — never require it.
- Before running cargo in a shell, set:
  `$env:RUSTUP_HOME='D:\dev\rust\rustup'; $env:CARGO_HOME='D:\dev\rust\cargo'; $env:Path="D:\dev\rust\cargo\bin;D:\dev\mingw64\bin;$env:Path"`
- `hidapi` uses the `windows-native` feature (pure Rust). Do not add crates that need MSVC.
- Node 24 + pnpm are available for the frontend.
- Linux checks: `./tools/linux.ps1 cargo clippy -p castlight-core -p castlight-cli --all-targets -- -D warnings`
  runs the command in a Debian container (`tools/linux/Dockerfile`, tagged `castlight-linux-dev`) with the
  repo at `/src`; build output goes to a named `/target` volume, never the Windows `target/` folder.

## Rules
- Do **not** run `git commit`, `git push`, `git reset`, `git checkout`, `git rebase`, `git clean`. The lead reviews and commits.
- Do not install global tools or system software. Project-local deps (cargo, pnpm) are fine.
- Stay inside this repository. Do not touch files outside `D:\dev\castlight`.
- Do not run anything that talks to the microphone unless the brief says so.
- Keep changes focused on the brief. No drive-by refactors.
- Before finishing: `cargo fmt --all`, `cargo clippy --workspace` (no new warnings), `cargo test --workspace`.
- Finish with a short report (max ~15 lines): what you changed (files), commands run and their results, anything unfinished or uncertain. No code dumps in the report.
