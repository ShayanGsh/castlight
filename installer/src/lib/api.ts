/**
 * The setup window's only link to the backend. Inside Tauri this forwards to
 * the commands in `src-tauri/src/commands.rs`; in a plain browser it falls
 * back to the development mock (dev builds only).
 */

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

/** How the installed version compares with the one this setup carries. */
export type InstallKind = "fresh" | "update" | "reinstall" | "downgrade";

export interface Info {
  mode: "install" | "update" | "uninstall";
  version: string;
  installed_version: string | null;
  install_kind: InstallKind;
  payload_size: number;
  dev_build: boolean;
  app_running: boolean;
  start_with_windows: boolean;
  desktop_shortcut: boolean;
}

export interface Progress {
  step: string;
  percent: number;
}

export interface InstallOptions {
  start_with_windows: boolean;
  desktop_shortcut: boolean;
}

const inTauri =
  typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

let mockModule: Promise<typeof import("./mock")> | null = null;

/**
 * Loads the mock lazily, in development only. `import.meta.env.DEV` is folded
 * to `false` for production, so the dynamic import is dropped from the bundle.
 */
function mock(): Promise<typeof import("./mock")> | null {
  if (!import.meta.env.DEV) return null;
  mockModule ??= import("./mock");
  return mockModule;
}

function noBackend(): Error {
  return new Error("Castlight Setup is not running inside its window.");
}

export async function getInfo(): Promise<Info> {
  if (inTauri) return invoke<Info>("get_info");
  const dev = await mock();
  if (!dev) throw noBackend();
  return dev.get_info();
}

export async function install(options: InstallOptions): Promise<void> {
  if (inTauri) return invoke("install", { opts: options });
  const dev = await mock();
  if (!dev) throw noBackend();
  return dev.install({ opts: options });
}

export async function uninstall(removeSettings: boolean): Promise<void> {
  if (inTauri) return invoke("uninstall", { removeSettings });
  const dev = await mock();
  if (!dev) throw noBackend();
  return dev.uninstall({ removeSettings });
}

export async function launchApp(): Promise<void> {
  if (inTauri) return invoke("launch_app");
  const dev = await mock();
  if (!dev) throw noBackend();
  return dev.launch_app();
}

export async function quit(): Promise<void> {
  if (inTauri) return invoke("quit");
  const dev = await mock();
  if (dev) dev.quit();
}

export async function subscribeProgress(
  handler: (progress: Progress) => void,
): Promise<() => void> {
  if (inTauri) {
    return listen<Progress>("progress", (event) => handler(event.payload));
  }
  const dev = await mock();
  return dev ? dev.on_progress(handler) : () => {};
}

/** Development only: which flow the URL hash asks to run automatically. */
export async function autoRun(): Promise<"install" | "uninstall" | null> {
  if (inTauri) return null;
  const dev = await mock();
  return dev ? dev.auto_run() : null;
}
