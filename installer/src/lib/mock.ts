/**
 * Development-only stand-in for the setup backend. Open the dev server with a
 * URL hash to pick a scenario, for example `#fresh` or `#uninstalling`.
 *
 * This module is imported dynamically behind `import.meta.env.DEV`, so it is
 * not part of a production build.
 */

import type { Info, InstallOptions, Progress } from "./api";

type Scenario =
  | "fresh"
  | "update"
  | "reinstall"
  | "downgrade"
  | "running"
  | "install"
  | "done"
  | "error"
  | "uninstall"
  | "uninstalling"
  | "uninstalled"
  | "dev";

const VERSION = "1.4.0";
const INSTALLED = "1.3.2";
const INSTALLED_NEWER = "1.5.0";

const scenario: Scenario = (() => {
  const value = window.location.hash.replace(/^#/, "").toLowerCase();
  const known: Scenario[] = [
    "fresh",
    "update",
    "reinstall",
    "downgrade",
    "running",
    "install",
    "done",
    "error",
    "uninstall",
    "uninstalling",
    "uninstalled",
    "dev",
  ];
  return (known.find((candidate) => candidate === value) ?? "fresh") as Scenario;
})();

const listeners = new Set<(progress: Progress) => void>();

function emit(progress: Progress) {
  for (const listener of listeners) listener(progress);
}

type Step = readonly [label: string, percent: number];

/** Mirrors the step labels and percentages in `commands.rs`. */
const INSTALL_STEPS: readonly Step[] = [
  ["Closing Castlight", 5],
  ["Removing the old version", 10],
  ["Writing Castlight", 30],
  ["Writing the uninstaller", 55],
  ["Updating shortcuts", 70],
  ["Updating the registry", 85],
  ["Updating startup", 95],
];

const UNINSTALL_STEPS: readonly Step[] = [
  ["Closing Castlight", 10],
  ["Updating shortcuts", 25],
  ["Removing files", 50],
  ["Removing settings", 65],
  ["Updating the registry", 85],
  ["Cleaning up", 95],
];

const FAILURE =
  "Could not write to Program Files. Close any other copy of Castlight and try again.";

/**
 * Argument names each command declares in `src-tauri/src/commands.rs`, after
 * the camelCase conversion Tauri applies to Rust snake_case parameters.
 * Keep this in sync with the Rust signatures.
 */
const COMMAND_ARGS: Readonly<Record<string, readonly string[]>> = {
  get_info: [],
  install: ["opts"],
  uninstall: ["removeSettings"],
  launch_app: [],
  quit: [],
};

/**
 * Rejects a call the way Tauri's IPC layer does, so a misspelled or missing
 * argument fails in mock testing instead of only in the packaged setup.
 */
function check_args(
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

function delay(ms: number): Promise<void> {
  return new Promise((resolve) => window.setTimeout(resolve, ms));
}

function play(
  steps: readonly Step[],
  duration: number,
  failAtIndex = -1,
): Promise<void> {
  return new Promise((resolve, reject) => {
    const tick = duration / (steps.length + 1);
    steps.forEach(([label, percent], index) => {
      window.setTimeout(() => emit({ step: label, percent }), tick * index);
      if (index === failAtIndex) {
        window.setTimeout(() => reject(new Error(FAILURE)), tick * (index + 1));
      }
    });
    if (failAtIndex < 0) {
      window.setTimeout(() => {
        emit({ step: "Done", percent: 100 });
        resolve();
      }, duration);
    }
  });
}

export async function get_info(): Promise<Info> {
  check_args("get_info");
  await delay(220);
  const base: Info = {
    mode: "install",
    version: VERSION,
    installed_version: null,
    install_kind: "fresh",
    payload_size: 4_512_384,
    dev_build: false,
    app_running: false,
    start_with_windows: true,
    desktop_shortcut: false,
  };
  switch (scenario) {
    case "update":
      return {
        ...base,
        mode: "update",
        installed_version: INSTALLED,
        install_kind: "update",
        start_with_windows: false,
        desktop_shortcut: true,
      };
    case "reinstall":
      return {
        ...base,
        mode: "update",
        installed_version: VERSION,
        install_kind: "reinstall",
        start_with_windows: false,
        desktop_shortcut: true,
      };
    case "downgrade":
      return {
        ...base,
        mode: "update",
        installed_version: INSTALLED_NEWER,
        install_kind: "downgrade",
      };
    case "running":
      return { ...base, app_running: true };
    case "uninstall":
    case "uninstalling":
    case "uninstalled":
      return {
        ...base,
        mode: "uninstall",
        installed_version: VERSION,
        install_kind: "reinstall",
      };
    case "dev":
      return { ...base, version: "0.0.0", payload_size: 0, dev_build: true };
    default:
      return base;
  }
}

export async function install(args: { opts: InstallOptions }): Promise<void> {
  check_args("install", args);
  const duration = scenario === "done" || scenario === "error" ? 1_600 : 3_000;
  return play(INSTALL_STEPS, duration, scenario === "error" ? 2 : -1);
}

export async function uninstall(args: { removeSettings: boolean }): Promise<void> {
  check_args("uninstall", args);
  const duration = scenario === "uninstalled" ? 1_200 : 3_000;
  return play(UNINSTALL_STEPS, duration);
}

export async function launch_app(): Promise<void> {
  check_args("launch_app");
  await delay(260);
  console.info("[mock] launch castlight-app.exe");
}

export function quit(): void {
  check_args("quit");
  console.info("[mock] quit");
}

export function on_progress(handler: (progress: Progress) => void): () => void {
  listeners.add(handler);
  return () => listeners.delete(handler);
}

export function auto_run(): "install" | "uninstall" | null {
  switch (scenario) {
    case "install":
    case "done":
    case "error":
      return "install";
    case "uninstalling":
    case "uninstalled":
      return "uninstall";
    default:
      return null;
  }
}
