/**
 * The app's only link to the backend. Inside Tauri this forwards to the
 * commands in `src-tauri/src/commands.rs`; in a plain browser it falls back to
 * the development mock (dev builds only).
 */

import { invoke as tauriInvoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { openUrl } from "@tauri-apps/plugin-opener";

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
  return new Error("Castlight is not running inside its window.");
}

export function invoke<T>(
  command: string,
  args?: Record<string, unknown>,
): Promise<T> {
  if (inTauri) return tauriInvoke<T>(command, args);

  return (async () => {
    const dev = await mock();
    if (!dev) throw noBackend();
    return dev.invoke<T>(command, args);
  })();
}

export async function listenEvent<T>(
  event: string,
  handler: (payload: T) => void,
): Promise<UnlistenFn> {
  if (inTauri) {
    return listen<T>(event, (received) => handler(received.payload));
  }

  const dev = await mock();
  if (!dev) throw noBackend();
  return dev.subscribe<T>(event, handler);
}

export function openExternal(url: string): Promise<void> {
  if (inTauri) return openUrl(url);
  window.open(url, "_blank", "noopener,noreferrer");
  return Promise.resolve();
}
