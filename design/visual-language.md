# Castlight visual language

One idea drives everything: **light in the dark**. The UI is a calm, dark
room, and the only bright things are the parts that are "lit": the mic zones,
the active controls, the main action. Brightness in the UI means brightness on
the mic.

Values live in [`tokens.css`](tokens.css). Both the app and the installer
import it and use only those variables.

## Color

- Surfaces are near-black blue-greys (`--cl-bg` to `--cl-raised`). No pure
  black, no pure white.
- The glow gradient (amber to orange to red-orange) is the only accent. It's
  taken from the icon. Use it for things that are on, selected, or the one
  primary action on a screen. Never for decoration.
- Off and inactive things use `--cl-line`, the same color as a dark LED in the
  icon.
- Green (`--cl-ok`) appears only in the connection dot. Red (`--cl-error`)
  appears only in errors.

## Glow

Glow is a soft orange shadow (`--cl-glow-sm/md/lg`). Its strength follows the
value it represents: a zone at 15% gets a faint glow, at 100% a strong one.
Glow fades in and out over `--cl-dur-glow`, never snaps.

## Shape

- Rounded everywhere, on the radius scale: 8 (chips), 12 (controls),
  16 (cards), 22 (hero tiles, matching the icon's corner).
- Sliders and toggles are pill-shaped.
- Cards are `--cl-surface` with a 1 px `--cl-line` border and `--cl-shadow`.
  No heavy outlines.

## Type

- Segoe UI Variable (the Windows 11 system font). No web fonts.
- Sentence case for all labels and titles ("Start with Windows", not
  "Start With Windows").
- Numbers that change (percentages) use tabular figures
  (`font-variant-numeric: tabular-nums`) so they don't jitter.
- Short labels. The app has two zones and a switch; it shouldn't need
  paragraphs.

## Motion

Motion should feel like a light being dimmed: smooth, a little soft, never
bouncy except for small confirmations.

| Use | Duration | Easing |
| --- | --- | --- |
| Hover, press | `--cl-dur-fast` (120 ms) | `--cl-ease` |
| Toggle, value change | `--cl-dur-base` (200 ms) | `--cl-ease-spring` for the knob, `--cl-ease` otherwise |
| Panels, screen changes | `--cl-dur-slow` (320 ms) | `--cl-ease` |
| Glow on or off | `--cl-dur-glow` (600 ms) | `--cl-ease` |

- Screen transitions: the old screen fades out and moves up 8 px while the new
  one fades in from 8 px below, overlapping slightly.
- Buttons scale to 0.97 when pressed.
- The mic preview follows slider input directly, with no added delay. Only its
  glow eases.
- Respect `prefers-reduced-motion`; the tokens set durations to 0.

## Components

- **Mic preview:** the hero of the app window. A large capsule on a
  `--cl-radius-xl` tile, drawn like the icon. Each zone fills with the glow
  gradient at an opacity matching its level, plus a matching glow shadow.
- **Zone control:** a card with the zone name, the value as a large tabular
  number, a pill slider, and an on/off toggle. The slider fill uses
  `--cl-gradient-h`, and its thumb is white with a glow sized to the value.
  When the zone is off, the card dims to 60% opacity and the fill turns
  `--cl-line`.
- **Toggle:** a 40x24 pill. Off: `--cl-line` track. On: glow gradient track
  with `--cl-glow-sm`. The knob slides with `--cl-ease-spring`.
- **Primary button:** glow gradient background, `--cl-accent-text` label,
  `--cl-glow-sm` that grows to `--cl-glow-md` on hover. One per screen at most.
- **Secondary button:** transparent with a `--cl-line` border, and
  `--cl-raised` on hover.
- **Status:** a 8 px dot plus a short label. Connected: `--cl-ok` with a
  slow 2 s pulse. Not found: `--cl-text-faint`, no pulse.
- **Icons:** simple inline SVG line icons, 1.75 px stroke, `currentColor`,
  20 px. No icon fonts.

## Installer

The installer uses the same language, on one window:

1. Welcome: the icon large in the center, unlit, with the title and one
   primary button, **Install**. A small "Options" link opens the toggles
   (start with Windows, desktop shortcut).
2. Installing: the icon's top band fills up with the glow as progress goes
   from 0 to 100%, with a thin progress line under it and the current step in
   muted text.
3. Done: the icon finishes lighting up with a short glow bloom, then
   **Launch Castlight** (primary) and **Close** (secondary).

Errors replace the current screen with a calm message and a **Try again**
button, never a raw stack trace.
