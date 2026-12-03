# Changelog

## 0.3.2

Smoother effects and a round of fixes.

**Improved**

- Effects run at a steady frame rate. Pulse and lightning no longer stutter.
- Slow fades use every brightness step the mic has, and the last stretch
  down to dark no longer crawls.
- The window opens without a white flash and shows your levels right away.
- Dragging sliders quickly no longer floods the mic with updates.
- On the Brightness tab, the slider can go below an effect's low value.
- Turning "Same effect on both zones" off gives each zone its own effect back.
- The settings panel closes with Escape or a click outside it.
- The Effects tab fits the window without cutting off the last card.

**Fixed**

- "What's new" in the "Updated to" note, and links in release notes, now
  open in your browser.
- Running `castlight set` while the app is open now says so, instead of both
  fighting over the lights.
- `castlight probe` keeps the whole pre-filled issue when it opens your
  browser.
- A failed update no longer retries the same install. **Try again** checks
  for updates from scratch.
- Settings that can't be read are kept as `settings.json.bad` instead of being
  lost.

**Downloads**

- `Castlight-Setup-0.3.2.exe`: the installer. Run this.
- `castlight-0.3.2.exe`: the command-line version (optional).
- `SHA256SUMS.txt` and the `.sig` file let you check your download.

Castlight 0.2.0 and newer offer this update by itself within a day, or right
away from **Check now** in the settings panel. Your settings are kept.

## 0.3.1

Smoother updates.

**Improved**

- "What's new" in the update banner shows formatted notes instead of raw
  text.
- After an update, Castlight opens its window again and says which version
  it updated to.

**Downloads**

- `Castlight-Setup-0.3.1.exe`: the installer. Run this.
- `castlight-0.3.1.exe`: the command-line version (optional).
- `SHA256SUMS.txt` and the `.sig` file let you check your download.

Castlight 0.2.0 and newer offer this update by itself within a day, or right
away from **Check now** in the settings panel. Your settings are kept.

## 0.3.0

Lighting effects.

**New**

- Lighting effects: breathing, pulse, blink, heartbeat, flicker and
  lightning. Set speed and brightness range per zone, or run one effect on
  both zones in sync, alternating, or travelling between them.
- "Mic's own wave" hands the lights back to the mic's built-in effect.
  Castlight sends nothing while it's on.
- The window now has two tabs. Brightness works like before; Effects holds
  the rest.
- `castlight set --effect` for the command line.

**Improved**

- The preview follows the mic frame by frame.
- The window can no longer be maximized or made fullscreen.

Blink and lightning never switch faster than three times a second.

**Downloads**

- `Castlight-Setup-0.3.0.exe`: the installer. Run this.
- `castlight-0.3.0.exe`: the command-line version (optional).
- `SHA256SUMS.txt` and the `.sig` file let you check your download.

Castlight 0.2.0 offers this update by itself within a day, or right away
from **Check now** in the settings panel. Your settings are kept.

## 0.2.0

A new look, a much lighter tray app, our own installer and automatic updates.

**New**

- A redesigned window. The preview now looks like a real QuadCast 2 and
  lights up the same way your mic does.
- Automatic updates. Castlight checks for a new version once a day and
  updates itself in one click. Every update is signature-checked before it
  runs. You can turn the check off in the new settings panel.
- A new installer. No admin prompt, a cleaner setup screen, and proper
  install, update and uninstall from Windows Settings. It also removes the
  0.1.0 version for you.
- Castlight now recognizes the QuadCast S, QuadCast 2 S and DuoCast. They're
  not controlled yet, but the app tells you so and links to
  [how you can help add them](https://github.com/ShayanGsh/castlight/blob/main/docs/device-support.md).
- `castlight probe`, a guided test for helping support a new mic. It copies
  a report for you and opens a pre-filled issue.

**Improved**

- Closing the window now frees its memory. Castlight uses about 7 MB in the
  tray, down from about 175 MB.
- The Start menu shortcut and the taskbar now show the Castlight icon.

**Downloads**

- `Castlight-Setup-0.2.0.exe`: the installer. Run this.
- `castlight-0.2.0.exe`: the command-line version (optional).
- `SHA256SUMS.txt` and the `.sig` file let you check your download.

If you installed 0.1.0, just run the new setup. Your settings are kept.

## 0.1.0 (2026-12-01)

First release.

- Set the QuadCast 2's top and bottom lights to a fixed brightness, or off.
- Tray app: close to tray, lights off, start with Windows, quit.
- Settings are saved and restored on start.
- `castlight` command-line version.

Known issue: the hidden window still holds about 170 MB of memory in
WebView2. This will be fixed in the next release.
