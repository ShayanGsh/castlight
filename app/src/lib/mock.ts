/**
 * Development-only stand-in for the app backend, used when the window is
 * opened in a plain browser. Add a URL hash to review a state:
 *
 *   #disconnected  no mic, static scene preview
 *   #wave          the mic's built-in wave
 *   #update        an update is available, with Markdown release notes
 *   #updated       the one-time note shown after an update
 *   #unknown       a saved scene this build cannot read
 *   #slow          the snapshots take a moment, like a cold start
 *
 * Levels are generated at the driver's frame rate from the same shape maths,
 * so the preview behaves like the real app while the scene changes.
 */

import { normalizeEffect, normalizeScene, peakLevels } from "./scene";
import type { Scene } from "./scene";
import { sceneLevels } from "./mock-effects";

interface UpdateStatus {
  state: "idle" | "checking" | "available" | "downloading" | "ready" | "error";
  version?: string;
  notes?: string;
  progress?: number;
  error?: string;
}

type Scenario =
  | "connected"
  | "disconnected"
  | "update"
  | "updated"
  | "wave"
  | "unknown"
  | "slow";

const SCENARIOS: readonly Scenario[] = [
  "connected",
  "disconnected",
  "update",
  "updated",
  "wave",
  "unknown",
  "slow",
];

const scenario: Scenario = (() => {
  const value = window.location.hash.replace(/^#/, "").toLowerCase();
  return SCENARIOS.find((candidate) => candidate === value) ?? "connected";
})();

const connected = scenario !== "disconnected";

let scene: Scene =
  scenario === "wave"
    ? { mode: "mic_wave" }
    : {
        mode: "zones",
        top: normalizeEffect({ effect: "solid", max: 15 }),
        bottom: normalizeEffect({ effect: "solid", max: 0 }),
      };

let checkUpdates = true;
/** The one-time note is consumed by the first window that asks for it. */
let updatedNote: string | null = scenario === "updated" ? "0.3.0" : null;

/** A release body with every note feature the banner understands. */
const RELEASE_NOTES = [
  "**New**",
  "",
  "- Effects remember their speed between launches",
  "- `Solid` is still brightness-only",
  "",
  "Fixed a preview that could stutter while the mic reconnected.",
  "",
  "Read the [release notes](https://github.com/ShayanGsh/castlight/releases/tag/v0.3.0) for details.",
].join("\n");

function offeredUpdate(): UpdateStatus {
  return {
    state: "available",
    version: "0.3.0",
    notes: RELEASE_NOTES,
  };
}

let updateStatus: UpdateStatus =
  scenario === "update" ? offeredUpdate() : { state: "idle" };

/**
 * Argument names each command declares in `src-tauri/src/commands.rs`, after
 * the camelCase conversion Tauri applies to Rust snake_case parameters.
 * Keep this in sync with the Rust signatures.
 */
const COMMAND_ARGS: Readonly<Record<string, readonly string[]>> = {
  get_state: [],
  set_lighting: ["top", "bottom"],
  get_scene: [],
  set_scene: ["scene"],
  get_update_status: [],
  check_for_updates: [],
  install_update: [],
  set_check_updates: ["enabled"],
  get_app_version: [],
  get_updated_note: [],
  window_ready: [],
};

/**
 * Rejects a call the way Tauri's IPC layer does, so a misspelled or missing
 * argument fails in mock testing instead of only in the packaged app.
 */
function checkArgs(
  command: string,
  args: Readonly<Record<string, unknown>> = {},
): void {
  const expected = COMMAND_ARGS[command] ?? [];
  for (const key of expected) {
    if (!(key in args)) {
      throw new Error(
        `invalid args \`${key}\` for command \`${command}\`: command ${command} missing required key ${key}`,
      );
    }
  }
  for (const key of Object.keys(args)) {
    if (!expected.includes(key)) {
      throw new Error(
        `invalid args \`${key}\` for command \`${command}\`: command ${command} does not have a key ${key}`,
      );
    }
  }
}

function numberArg(value: unknown, name: string): number {
  if (typeof value !== "number" || !Number.isFinite(value)) {
    throw new Error(`command expects a number for ${name}`);
  }
  return value;
}

function readScene(value: unknown): Scene {
  if (typeof value !== "object" || value === null) {
    throw new Error("set_scene expects a scene object");
  }
  return normalizeScene(value as Scene);
}

type Handler = (payload: unknown) => void;

const listeners = new Map<string, Set<Handler>>();

function listenersFor(event: string): Set<Handler> {
  let set = listeners.get(event);
  if (!set) {
    set = new Set();
    listeners.set(event, set);
  }
  return set;
}

function emit(event: string, payload: unknown): void {
  const set = listeners.get(event);
  if (!set) return;
  for (const handler of set) handler(payload);
}

function deviceStatus() {
  return connected
    ? {
        connected: true,
        supported: true,
        detail: "mock device",
        model: "quadcast2",
        model_name: "HyperX QuadCast 2",
      }
    : {
        connected: false,
        supported: false,
        detail: "no supported microphone found",
        model: null,
        model_name: null,
      };
}

function stateDto() {
  const peaks = peakLevels(scene);
  return {
    top: peaks.top,
    bottom: peaks.bottom,
    ...deviceStatus(),
    check_updates: checkUpdates,
  };
}

const clockStart = performance.now();
let levelTimer: number | null = null;

function tick(): void {
  if (!connected) return;
  const levels = sceneLevels(scene, (performance.now() - clockStart) / 1000);
  if (levels) emit("levels", levels);
}

function startLevels(): void {
  if (levelTimer !== null || !connected) return;
  levelTimer = window.setInterval(tick, 55);
}

function stopLevels(): void {
  if (levelTimer === null) return;
  window.clearInterval(levelTimer);
  levelTimer = null;
}

function checkForUpdates(): void {
  updateStatus = { state: "checking" };
  emit("update-status", updateStatus);

  window.setTimeout(() => {
    updateStatus = scenario === "update" ? offeredUpdate() : { state: "idle" };
    emit("update-status", updateStatus);
  }, 700);
}

function installUpdate(): void {
  const version = updateStatus.version;
  if (!version) return;

  updateStatus = { state: "downloading", version, progress: 0 };
  emit("update-status", updateStatus);

  window.setTimeout(() => {
    updateStatus = { state: "downloading", version, progress: 55 };
    emit("update-status", updateStatus);
  }, 450);

  window.setTimeout(() => {
    updateStatus = { state: "ready", version };
    emit("update-status", updateStatus);
  }, 1200);
}

export async function invoke<T>(
  command: string,
  args: Record<string, unknown> = {},
): Promise<T> {
  checkArgs(command, args);

  if (
    scenario === "slow" &&
    (command === "get_state" || command === "get_scene")
  ) {
    await new Promise((resolve) => window.setTimeout(resolve, 1200));
  }

  switch (command) {
    case "get_state":
      return stateDto() as T;
    case "get_scene":
      // An unknown mode stands in for a scene written by a newer build.
      if (scenario === "unknown") return { mode: "future" } as unknown as T;
      return normalizeScene(scene) as T;
    case "set_scene":
      scene = readScene(args.scene);
      return undefined as T;
    case "set_lighting":
      scene = {
        mode: "zones",
        top: normalizeEffect({
          effect: "solid",
          max: numberArg(args.top, "top"),
        }),
        bottom: normalizeEffect({
          effect: "solid",
          max: numberArg(args.bottom, "bottom"),
        }),
      };
      return undefined as T;
    case "get_app_version":
      return "0.3.0-mock" as T;
    case "get_updated_note": {
      const note = updatedNote;
      updatedNote = null;
      return note as T;
    }
    case "window_ready":
      return undefined as T;
    case "get_update_status":
      return updateStatus as T;
    case "check_for_updates":
      checkForUpdates();
      return undefined as T;
    case "install_update":
      installUpdate();
      return undefined as T;
    case "set_check_updates":
      checkUpdates = args.enabled === true;
      return undefined as T;
    default:
      throw new Error(`unknown command: ${command}`);
  }
}

export function subscribe<T>(
  event: string,
  handler: (payload: T) => void,
): () => void {
  const wrapped = handler as Handler;
  const set = listenersFor(event);
  set.add(wrapped);

  if (event === "levels") startLevels();
  if (event === "device-status") {
    queueMicrotask(() => {
      if (set.has(wrapped)) handler(deviceStatus() as T);
    });
  }
  if (event === "update-status") {
    queueMicrotask(() => {
      if (set.has(wrapped)) handler(updateStatus as T);
    });
  }

  return () => {
    set.delete(wrapped);
    if (event === "levels" && set.size === 0) stopLevels();
  };
}
