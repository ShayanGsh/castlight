# Castlight

Castlight controls the lights on a HyperX QuadCast 2 microphone. You set the
top and bottom zones to the brightness you want, or turn them off, and they
stay that way. It runs quietly in the tray.

It only supports the QuadCast 2 (not the 2 S or the original QuadCast).

## Why I made this

In 2025 HyperX released a new version of NGENUITY. It doesn't support the
QuadCast 2. The old app, now called NGENUITY Legacy, is the only official way
to set its lights, and HyperX says it gets limited support and maintenance
after August 2025. In practice the QuadCast 2 has been left behind.

The legacy app has problems I couldn't live with:

- Its helper process (`NGenuity2Helper.exe`) leaks Windows handles. On my PC
  it opened about 76 per second, around 5 million in a day. After a day of
  uptime my games ran at half their usual frame rate, and after a few days
  they dropped to 1 to 5 FPS. Ending the helper fixed it right away.
- The mic doesn't keep its lighting. If NGENUITY isn't running, the lights go
  back to the default wave effect, so you can't just set them once and close
  the app.
- All I wanted was a dim top light and the bottom one off. That shouldn't need
  a large app that slowly drags down the whole system.

Castlight does that one job and keeps doing it.

## Install

1. Quit NGENUITY and remove it from startup apps. If both are running they
   fight over the lights.
2. Download `Castlight_x.y.z_x64-setup.exe` from the
   [latest release](https://github.com/ShayanGsh/castlight/releases/latest)
   and run it.
3. The installer isn't code-signed yet, so Windows SmartScreen may warn you.
   Click **More info**, then **Run anyway**.

Tested on Windows 11.

## Using it

The window has a slider and an on/off switch for each zone. Changes show up on
the mic as you drag. Closing the window hides it; Castlight keeps running in
the tray.

Right-click the tray icon for:

- **Lights off**, which turns both zones off without forgetting your levels
- **Start with Windows**, which starts Castlight hidden in the tray at login
- **Quit**, after which the mic goes back to its wave effect

Your levels are saved and restored the next time it starts. The mic's mute
light works as usual.

## Command line

Each release also has `castlight.exe`, a small command-line version:

```sh
castlight set --top 15 --bottom 0     # runs until Ctrl+C
castlight set --top 15 --bottom 0 --seconds 30
castlight list                        # show the mic's lighting device
```

The lighting only lasts while `castlight set` is running.

## How it works

The QuadCast 2 has no memory for lighting. It expects the computer to send it
a lighting frame about every 55 ms and goes back to the wave effect when the
frames stop. Castlight sends those frames from one background thread.

The lights are a separate USB device (`03F0:09AF`) from the microphone audio,
so Castlight never touches your audio.

## Roadmap

| Feature | Status |
| --- | --- |
| Brightness per zone, live preview | Done |
| Lights off, start with Windows, tray menu | Done |
| Command-line version | Done |
| Free the window's memory when it's closed (about 170 MB now) | Next release |
| Effects: breathing, pulse, blink, wave with adjustable speed | Planned |
| Lights that react to your voice | Planned |
| Saved presets you can switch from the tray | Planned |
| Mute state shown in the app and tray | Planned |
| Linux and macOS builds | Planned |
| Code-signed installer and automatic updates | Planned |
| QuadCast S, QuadCast 2 S and DuoCast | Help wanted |
| Color control | Not possible, the QuadCast 2 has brightness only |
| Firmware updates | Not planned, use NGENUITY Legacy for those |

## Build from source

You need Rust (stable), Node 24 and pnpm.

```sh
pnpm -C app install
pnpm -C app tauri build
```

The installer ends up in `target/release/bundle/nsis/`. To build only the
command-line version, run `cargo build --release -p castlight-cli`.

Both Rust toolchains work on Windows. MSVC needs nothing extra. The GNU
toolchain needs MinGW for `dlltool`; `app/src-tauri/build.rs` handles a
manifest conflict MinGW would otherwise cause.

The code is split into three parts:

- `crates/castlight-core`: the USB protocol and the background thread
- `crates/castlight-cli`: the `castlight` command
- `app`: the tray app (Tauri 2, Svelte 5, Tailwind)

## Credits

I learned the lighting protocol from
[QuadcastRGB](https://github.com/Ors1mer/QuadcastRGB) by Ors1mer. On the
QuadCast 2 the zone order is reversed from what it documents, which Castlight
accounts for.

## License

GPL-2.0-only. See [LICENSE](LICENSE).

Castlight isn't affiliated with HP or HyperX. HyperX, QuadCast and NGENUITY
are trademarks of their owners.
