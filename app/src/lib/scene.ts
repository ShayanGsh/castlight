/**
 * Scene types shared by the app, the development mock and its fake effects.
 *
 * The shapes mirror `crates/castlight-core/src/effects.rs`: the backend's
 * serde representation is the contract, so keep the field names exact.
 */

export type EffectName =
  | "solid"
  | "breathing"
  | "pulse"
  | "blink"
  | "heartbeat"
  | "flicker"
  | "lightning";

export type Phase = "sync" | "alternate" | "travel";

export type ZoneKey = "top" | "bottom";

export interface ZoneEffect {
  effect: EffectName;
  speed: number;
  min: number;
  max: number;
}

export type Scene =
  | { mode: "zones"; top: ZoneEffect; bottom: ZoneEffect }
  | { mode: "linked"; effect: ZoneEffect; phase: Phase }
  | { mode: "mic_wave" };

/** Payload of the backend's `levels` event. */
export interface Levels {
  bottom: number;
  top: number;
}

export interface EffectOption {
  id: EffectName;
  label: string;
  /** A single 16x16 path hinting at the effect's shape. */
  glyph: string;
}

const EFFECT_IDS: readonly EffectName[] = [
  "solid",
  "breathing",
  "pulse",
  "blink",
  "heartbeat",
  "flicker",
  "lightning",
];

export const EFFECTS: readonly EffectOption[] = [
  { id: "solid", label: "Solid", glyph: "M2.5 8h11" },
  {
    id: "breathing",
    label: "Breathing",
    glyph: "M8 2.5a5.5 5.5 0 0 1 0 11M8 5a3 3 0 0 1 0 6",
  },
  { id: "pulse", label: "Pulse", glyph: "M2 11.5h2.5L6 4l2.5 5 2.5 1.5H14" },
  { id: "blink", label: "Blink", glyph: "M2 11.5V5h3.5v6.5H9V5h4.5" },
  {
    id: "heartbeat",
    label: "Heartbeat",
    glyph: "M2 8h3l1.3-3.5 2 7 1.4-3.5H14",
  },
  { id: "flicker", label: "Flicker", glyph: "M2 9l2-4 2 6 2-5 2 3 2-4 2 3" },
  { id: "lightning", label: "Lightning", glyph: "M9 2 4 9h3.5L7 14l5-7H8.5z" },
];

export function isEffectName(value: unknown): value is EffectName {
  return EFFECT_IDS.includes(value as EffectName);
}

export function clampInt(value: number, min: number, max: number): number {
  if (!Number.isFinite(value)) return min;
  return Math.min(max, Math.max(min, Math.round(value)));
}

/** A complete effect with every value in the range the backend accepts. */
export function normalizeEffect(
  value: Partial<ZoneEffect> | null | undefined,
): ZoneEffect {
  const effect = isEffectName(value?.effect) ? value.effect : "solid";
  let min = clampInt(value?.min ?? 0, 0, 100);
  let max = clampInt(value?.max ?? 100, 0, 100);
  if (min > max) [min, max] = [max, min];
  // Solid only reads `max`, so an old low value must not reappear later.
  if (effect === "solid") min = 0;

  return {
    effect,
    speed: clampInt(value?.speed ?? 50, 1, 100),
    min,
    max,
  };
}

function normalizePhase(value: unknown): Phase {
  return value === "alternate" || value === "travel" ? value : "sync";
}

export function normalizeScene(scene: Scene): Scene {
  if (scene.mode === "mic_wave") return { mode: "mic_wave" };
  if (scene.mode === "linked") {
    return {
      mode: "linked",
      effect: normalizeEffect(scene.effect),
      phase: normalizePhase(scene.phase),
    };
  }
  if (scene.mode === "zones") {
    return {
      mode: "zones",
      top: normalizeEffect(scene.top),
      bottom: normalizeEffect(scene.bottom),
    };
  }

  const mode = (scene as { mode?: unknown }).mode;
  throw new Error(`unknown scene mode: ${String(mode)}`);
}

/**
 * Like `normalizeScene`, but returns `null` for a shape this build cannot use
 * instead of throwing. Startup uses this so an unreadable saved scene can be
 * reported without being replaced by the defaults.
 */
export function parseScene(value: unknown): Scene | null {
  try {
    return normalizeScene(value as Scene);
  } catch {
    return null;
  }
}

/** The highest level each zone reaches, used when no frames arrive. */
export function peakLevels(scene: Scene): Levels {
  if (scene.mode === "mic_wave") return { bottom: 0, top: 0 };
  if (scene.mode === "linked") {
    return { bottom: scene.effect.max, top: scene.effect.max };
  }
  return { bottom: scene.bottom.max, top: scene.top.max };
}
