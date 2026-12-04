<div align="center">

<img src="design/banner.png" alt="Castlight: control your HyperX mic's lights. No NGENUITY needed." width="100%">

[![Latest release](https://img.shields.io/github/v/release/ShayanGsh/castlight?style=flat-square&color=ff7a3d)](https://github.com/ShayanGsh/castlight/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/ShayanGsh/castlight/total?style=flat-square&color=ffb347)](https://github.com/ShayanGsh/castlight/releases)
[![CI](https://img.shields.io/github/actions/workflow/status/ShayanGsh/castlight/ci.yml?branch=main&style=flat-square&label=CI)](https://github.com/ShayanGsh/castlight/actions/workflows/ci.yml)
[![License](https://img.shields.io/github/license/ShayanGsh/castlight?style=flat-square)](LICENSE)
![Windows 11](https://img.shields.io/badge/Windows-11-2a2e38?style=flat-square&logo=windows)
![Built with Tauri and Rust](https://img.shields.io/badge/built%20with-Tauri%20%2B%20Rust-2a2e38?style=flat-square&logo=tauri)

**[Download](https://github.com/ShayanGsh/castlight/releases/latest)** · [Features](#features) · [Why](#why-i-made-this) · [Supported mics](#supported-mics) · [Roadmap](#roadmap)

<br>

<img src="design/screenshot.png" alt="The Castlight window, side by side: the Brightness tab with a lit QuadCast 2 preview and top and bottom sliders, and the Effects tab with Breathing selected" width="760">

</div>

Castlight is a small tray app that controls the lights on HyperX
microphones, so you don't need NGENUITY running. Give each zone a brightness or an
effect and it stays that way. The QuadCast 2 is supported today, with more
mics on the way.

## Features

| | |
| --- | --- |
| 🎚️ **Per-zone brightness** | A slider for the top and bottom lights. The mic follows as you drag. |
| ✨ **Effects** | Breathing, pulse, blink, heartbeat, flicker and lightning, per zone or on both zones together. Or hand the lights back to the mic's own wave. |
| 🌙 **Lights off** | Turn everything off from the tray menu. Your levels are remembered. |
| 🪶 **Stays out of the way** | Lives in the tray. Closing the window doesn't quit it. |
| 🚀 **Start with Windows** | Starts hidden when you log in and sets your lights right away. |
| 🔇 **Mute still works** | The mic's own mute light keeps working like it always did. |
| 🔄 **Automatic updates** | Checks once a day. Every update is signature-checked before it runs. You can turn it off. |
| ⌨️ **Command line too** | `castlight.exe` if you'd rather script it. |

## Why I made this

In 2025 HyperX released a new NGENUITY, and **it doesn't support the
QuadCast 2**. The only official way to set its lights is the old app, now
called NGENUITY Legacy, which HyperX says gets limited support after August
2025.

The legacy app has real problems:

- **It slowly breaks your PC.** Its helper process leaks Windows handles,
  about 76 per second on my machine, around 5 million a day. After a day my
  games ran at half their frame rate. After a few days, 1 to 5 FPS. Ending
  the helper fixed it instantly.
- **It has to run all day.** The QuadCast 2 can't store a lighting setting,
  so whatever app sets the lights has to keep running, or they go back to the
  default wave. That's fine for a tiny tray app, but NGENUITY is a big app to
  leave open around the clock, and it's the one leaking handles.

So I built the small app I wanted. Castlight does that one job and keeps
doing it.

## Install

1. **Quit NGENUITY** and remove it from your startup apps. Two apps driving
   the lights will fight over them.
2. **Download** the installer from the
   [latest release](https://github.com/ShayanGsh/castlight/releases/latest)
   and run it.
3. Windows may say **"Windows protected your PC"** because the installer isn't
   code-signed. Click **More info**, then **Run anyway**.

Tested on Windows 11. Windows 10 should work too, but hasn't been tested yet.

### Linux

Linux support is in testing.

Download the AppImage, or the `.deb` or `.rpm` for your distro, from the
[latest release](https://github.com/ShayanGsh/castlight/releases/latest).

The `.deb` and `.rpm` install the udev rule that lets Castlight open the mic's
lights. AppImage users add it once:

```sh
sudo curl -fsSL -o /etc/udev/rules.d/60-castlight.rules https://raw.githubusercontent.com/ShayanGsh/castlight/main/packaging/linux/60-castlight.rules
sudo udevadm control --reload-rules && sudo udevadm trigger
```

On Hyprland, if the window opens tiled, add this to your config:

```
windowrulev2 = float, class:^(castlight-app)$
```

<details>
<summary>Checking your download (optional)</summary>

Every release is built by GitHub Actions straight from this repo. From
version 0.2.0 on, each one also comes with a build attestation and a
`SHA256SUMS.txt`. With the
[GitHub CLI](https://cli.github.com/) you can confirm a file is exactly what
CI built:

```sh
gh attestation verify <downloaded file> --repo ShayanGsh/castlight
```

</details>

## Supported mics

| Mic | Status |
| --- | --- |
| HyperX QuadCast 2 | ✅ Supported |
| HyperX QuadCast S | Detected, needs testers |
| HyperX QuadCast 2 S | Detected, needs testers |
| HyperX DuoCast | Detected, needs testers |

Have one of the mics that needs testers? You can help add it in about ten
minutes, no coding needed: **[how to help support your mic](docs/device-support.md)**.

## Roadmap

| Feature | Status |
| --- | --- |
| Per-zone brightness, tray, start with Windows | ✅ Done |
| Command-line version | ✅ Done |
| App preview that looks and lights up like your real mic | ✅ Done |
| A new look for the app | ✅ Done |
| Low memory in the tray (about 7 MB with the window closed) | ✅ Done |
| Our own installer with a modern, animated setup | ✅ Done |
| Automatic updates, signature-checked | ✅ Done |
| QuadCast S, QuadCast 2 S and DuoCast | Needs testers |
| Effects: breathing, pulse, blink, heartbeat, flicker, lightning | ✅ Done |
| Lights that react to your voice | 📋 Planned |
| Presets you can switch from the tray | 📋 Planned |
| Switch pickup pattern (stereo, omni, cardioid, bidirectional) from the app | 📋 Planned |
| Linux | In testing |
| macOS | 📋 Planned |
| Color on the QuadCast 2 | Not possible, it only has brightness |
| Firmware updates | Not planned, use NGENUITY Legacy for those |

## Command line

```sh
castlight set --top 15 --bottom 0               # runs until Ctrl+C
castlight set --top 15 --bottom 0 --seconds 30
castlight set --effect breathing --speed 40 --min 5 --max 60
castlight set --effect pulse --phase travel     # one effect moving between zones
castlight set --mic-wave                        # hand back to the built-in wave
castlight list                                  # show connected mics
castlight probe                                 # guided test for an unsupported mic
```

The lights only hold while `castlight set` is running (see below for why).

## How it works

The QuadCast 2 has no memory for lighting. It wants a fresh lighting frame
about every 55 ms and falls back to its wave effect shortly after they stop.
Castlight sends those frames from one tiny background thread.

The lights are their own USB device (`03F0:09AF`), separate from the
microphone audio, so Castlight never touches your sound.

<details>
<summary>Build from source</summary>

You need Rust (stable), Node 24 and pnpm.

```sh
pnpm -C app install
pnpm -C app tauri build
```

The command-line version alone: `cargo build --release -p castlight-cli`.

Both Rust toolchains work on Windows. MSVC needs nothing extra. The GNU
toolchain needs MinGW for `dlltool`; `app/src-tauri/build.rs` sorts out a
manifest conflict MinGW would otherwise cause.

| Folder | What's in it |
| --- | --- |
| `crates/castlight-core` | The USB protocol and the background thread |
| `crates/castlight-cli` | The `castlight` command |
| `crates/castlight-install` | The installer's install and uninstall logic |
| `crates/castlight-sign` | Update signing and verification |
| `app` | The tray app (Tauri 2, Svelte 5, Tailwind) |
| `installer` | The setup app |
| `design` | Icon, banner, design tokens and the visual language |

</details>

## Credits

The lighting protocol was worked out by
[QuadcastRGB](https://github.com/Ors1mer/QuadcastRGB) by Ors1mer. Thank you!
(On the QuadCast 2 the two zones turn out to be the other way round, which
Castlight accounts for.)

## License

[GPL-2.0-only](LICENSE).

<sub>Castlight isn't affiliated with HP or HyperX. HyperX, QuadCast and NGENUITY are trademarks of their owners.</sub>
