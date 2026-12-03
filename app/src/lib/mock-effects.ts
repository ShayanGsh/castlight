/**
 * The shape maths from `crates/castlight-core/src/effects.rs`, ported for the
 * development mock only. The real app never calls this: it draws the `levels`
 * event that the driver emits after sending each frame.
 */

import type { Levels, Scene, ZoneEffect } from "./scene";

const SLOW_PERIOD = 8;
const FAST_PERIOD = 0.6;
const MIN_BLINK_PERIOD = 0.72;
const MIN_LIGHTNING_PERIOD = 1.4;

/** How much of a shape's low end the LED cannot show smoothly. */
const CUT = 0.05;

function periodSecs(effect: ZoneEffect): number {
  const speed = Math.min(100, Math.max(1, effect.speed));
  const period = SLOW_PERIOD * Math.pow(FAST_PERIOD / SLOW_PERIOD, (speed - 1) / 99);
  if (effect.effect === "blink") return Math.max(period, MIN_BLINK_PERIOD);
  if (effect.effect === "lightning") return Math.max(period, MIN_LIGHTNING_PERIOD);
  return period;
}

function effectRange(effect: ZoneEffect): [number, number] {
  const min = Math.min(100, Math.max(0, effect.min));
  const max = Math.min(100, Math.max(0, effect.max));
  return min <= max ? [min, max] : [max, min];
}

function smooth(x: number): number {
  const value = Math.min(1, Math.max(0, x));
  return value * value * (3 - 2 * value);
}

/** Rescale a shape so its lowest `CUT` of the range sits at zero. */
function floorCut(shape: number): number {
  return Math.max(0, (shape - CUT) / (1 - CUT));
}

function hashU32(mut: number): number {
  let x = mut >>> 0;
  x = (x ^ (x >>> 16)) >>> 0;
  x = Math.imul(x, 0x7feb352d) >>> 0;
  x = (x ^ (x >>> 15)) >>> 0;
  x = Math.imul(x, 0x846ca68b) >>> 0;
  x = (x ^ (x >>> 16)) >>> 0;
  return x;
}

function hashUnit(bucket: number, seed: number): number {
  const n = Math.floor(bucket);
  const low = n >>> 0;
  const high = Math.floor(n / 4294967296) >>> 0;
  const hash = hashU32((low ^ high ^ seed) >>> 0);
  return (hash >>> 8) / 16777216;
}

function valueNoise(position: number, seed: number): number {
  const base = Math.floor(position);
  const fraction = position - base;
  const a = hashUnit(base, seed);
  const b = hashUnit(base + 1, seed);
  return a + (b - a) * smooth(fraction);
}

function beat(tau: number, at: number): number {
  const rise = 0.03;
  const span = 0.22;
  const end = Math.exp(-5);
  const x = tau - at;
  if (x < 0 || x >= span) return 0;
  if (x < rise) return smooth(x / rise);
  const fall = (x - rise) / (span - rise);
  return (Math.exp(-5 * fall) - end) / (1 - end);
}

function flash(x: number): number {
  const span = 0.55;
  const end = Math.exp(-5 * span);
  return x >= 0 && x < span ? (Math.exp(-5 * x) - end) / (1 - end) : 0;
}

function shapeAt(effect: ZoneEffect, t: number): number {
  const period = periodSecs(effect);
  let tau = t / period;
  tau -= Math.floor(tau);

  switch (effect.effect) {
    case "solid":
      return 1;
    case "breathing": {
      // 40% in, 10% held at the top, 35% out, 15% resting low.
      const rise = 0.4;
      const hold = 0.1;
      const fall = 0.35;
      if (tau < rise) return smooth(tau / rise);
      if (tau < rise + hold) return 1;
      if (tau < rise + hold + fall) {
        return 1 - smooth((tau - rise - hold) / fall);
      }
      return 0;
    }
    case "pulse": {
      const rise = 0.15;
      if (tau < rise) return smooth(tau / rise);
      const fall = (tau - rise) / (1 - rise);
      const end = Math.exp(-4);
      return (Math.exp(-4 * fall) - end) / (1 - end);
    }
    case "blink":
      return tau < 0.5 ? 1 : 0;
    case "heartbeat":
      return Math.max(beat(tau, 0), beat(tau, 0.3));
    case "flicker": {
      // One noise bucket every tenth of a cycle, but never under 50 ms.
      const bucket = Math.max(period / 10, 0.05);
      return Math.pow(valueNoise(t / bucket, 0x5f356495), 0.35);
    }
    case "lightning": {
      let value = flash(tau);
      const cycle = Math.floor(t / period);
      if (hashUnit(cycle, 0x68ebc8dd) < 0.55) {
        value = Math.max(value, flash(tau - 0.62));
      }
      return value;
    }
    default:
      return 0;
  }
}

function level(effect: ZoneEffect, t: number): number {
  const [min, max] = effectRange(effect);
  if (effect.effect === "solid") return max;

  const shape = Math.min(1, Math.max(0, shapeAt(effect, t)));
  // Solid (already returned above) and Blink are square on purpose; every
  // other effect drops the dim tail that the LED cannot show smoothly.
  const shaped = effect.effect === "blink" ? shape : floorCut(shape);
  const value = min + (max - min) * shaped;
  return Math.min(100, Math.max(0, Math.round(value)));
}

/** Levels for a moment, in the same `{ bottom, top }` shape as the event. */
export function sceneLevels(scene: Scene, t: number): Levels | null {
  if (scene.mode === "mic_wave") return null;

  if (scene.mode === "zones") {
    return {
      bottom: level(scene.bottom, t),
      top: level(scene.top, t),
    };
  }

  const period = periodSecs(scene.effect);
  const offset =
    scene.phase === "alternate" ? period / 2 : scene.phase === "travel" ? period / 4 : 0;

  return {
    bottom: level(scene.effect, t),
    top: level(scene.effect, t + offset),
  };
}
