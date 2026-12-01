# Castlight

Castlight is a small Windows tray app that controls the lighting on a
HyperX QuadCast 2 microphone. You can set the top and bottom zones to any
brightness from 0 to 100, switch the lights off, and leave HyperX NGENUITY
uninstalled.

It exists because we observed a handle leak in NGENUITY 2.35 on Windows 11:
its helper processes keep opening handles, and over time the whole PC gets
slower. Castlight does the one lighting job and nothing else. No driver, no
service.

## Features

- A small window with a brightness slider and on/off switch for each zone,
  applied live while you drag.
- Tray icon with a menu: open, lights off, start with Windows, quit.
- Closing the window keeps Castlight running in the tray.
- Lights off from the tray, without touching the levels you saved.
- Optional start with Windows. It starts hidden in the tray.
- Single instance: launching it again just opens the copy that is already
  running.
- Top and bottom levels are saved and restored on the next start.

## How it works

The QuadCast 2 does not store a lighting setting on the device. It expects a
continuous stream of lighting frames, about every 55 ms, and falls back to its
built-in wave effect as soon as they stop. That is why an app has to keep
running while you want custom lighting.

Lighting is a separate USB device (`03F0:09AF`) from the microphone's audio
interface. Castlight only talks to the lighting device, so audio is never
touched.

## Install

1. Quit HyperX NGENUITY. Two apps streaming lighting frames will fight over
   the lights.
2. Download the installer from the
   [latest release](https://github.com/ShayanGsh/castlight/releases) and run it.
3. Windows SmartScreen may warn you because the installer is not code-signed.
   Choose **More info**, then **Run anyway**.

## Command line

The release also includes a small `castlight` CLI.

```sh
castlight set --top 15 --bottom 0
castlight list
```

`castlight set` keeps running for as long as the lighting should stay applied.
Press Ctrl+C to stop, or pass `--seconds <N>` to stop automatically.
`castlight list` prints the matching lighting devices.

## Build from source

You need Rust stable, Node 24 and pnpm.

```sh
pnpm -C app install
pnpm -C app tauri build
```

The NSIS installer ends up in `target/release/bundle/nsis/`.

The MSVC toolchain works out of the box. The GNU toolchain also works; it
needs MinGW (for `dlltool`), and `build.rs` takes care of the MinGW manifest
problem. To build just the CLI:

```sh
cargo build --release -p castlight-cli
```

## Supported devices

QuadCast 2 only for now. Support for other HyperX models is welcome via pull
requests.

## Credits

The protocol knowledge comes from
[QuadcastRGB](https://github.com/Ors1mer/QuadcastRGB) by Ors1mer, which is
licensed under GPL-2.0.

## Disclaimer

Castlight is not affiliated with HP or HyperX. HyperX, QuadCast and NGENUITY
are trademarks of their respective owners.

## License

GPL-2.0-only. See [LICENSE](LICENSE).
