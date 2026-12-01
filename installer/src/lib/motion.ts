/** The design's default easing, cubic-bezier(0.2, 0.8, 0.2, 1). */
export const ease = cubicBezier(0.2, 0.8, 0.2, 1);

/** svelte/easing has no cubic-bezier helper; solve for y at the given x. */
function cubicBezier(x1: number, y1: number, x2: number, y2: number): (x: number) => number {
  const a = (p1: number, p2: number) => 1 - 3 * p2 + 3 * p1;
  const b = (p1: number, p2: number) => 3 * p2 - 6 * p1;
  const c = (p1: number) => 3 * p1;
  const calc = (t: number, p1: number, p2: number) =>
    ((a(p1, p2) * t + b(p1, p2)) * t + c(p1)) * t;
  const slope = (t: number, p1: number, p2: number) =>
    3 * a(p1, p2) * t * t + 2 * b(p1, p2) * t + c(p1);

  return (x: number) => {
    if (x <= 0) return 0;
    if (x >= 1) return 1;
    let t = x;
    for (let i = 0; i < 8; i += 1) {
      const difference = calc(t, x1, x2) - x;
      if (Math.abs(difference) < 1e-6) break;
      const derivative = slope(t, x1, x2);
      if (derivative === 0) break;
      t -= difference / derivative;
    }
    return calc(t, y1, y2);
  };
}

/**
 * Reads a duration token such as `--cl-dur-slow` and returns milliseconds.
 * The tokens drop to 0ms under `prefers-reduced-motion`, so transitions and
 * tweens automatically respect it.
 */
export function tokenMs(name: string): number {
  if (typeof window === "undefined") return 0;
  const value = getComputedStyle(document.documentElement).getPropertyValue(name).trim();
  const match = /^([\d.]+)\s*(ms|s)$/.exec(value);
  if (!match) return 0;
  const amount = Number.parseFloat(match[1]);
  return match[2] === "s" ? amount * 1000 : amount;
}

export function reducedMotion(): boolean {
  return (
    typeof window !== "undefined" &&
    typeof window.matchMedia === "function" &&
    window.matchMedia("(prefers-reduced-motion: reduce)").matches
  );
}
