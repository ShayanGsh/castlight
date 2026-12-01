<script lang="ts">
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { listen, type UnlistenFn } from "@tauri-apps/api/event";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import MicPreview from "./lib/mics/MicPreview.svelte";

  type ZoneKey = "top" | "bottom";

  interface StateDto {
    top: number;
    bottom: number;
    connected: boolean;
    supported: boolean;
    detail: string;
    model: string | null;
    model_name: string | null;
  }

  interface DeviceStatus {
    connected: boolean;
    supported: boolean;
    detail: string;
    model: string | null;
    model_name: string | null;
  }

  interface ZoneSpec {
    key: ZoneKey;
    label: string;
  }

  const ZONES: ZoneSpec[] = [
    { key: "top", label: "Top" },
    { key: "bottom", label: "Bottom" },
  ];

  /** Level restored when a zone is switched back on and none was remembered. */
  const RESTORE_DEFAULT = 15;
  /** Minimum gap between `set_lighting` calls while dragging. */
  const THROTTLE_MS = 50;
  /** Where to read how to add support for a model Castlight cannot drive yet. */
  const SUPPORT_URL =
    "https://github.com/ShayanGsh/castlight/blob/main/docs/device-support.md";

  let levels = $state<Record<ZoneKey, number>>({ top: 15, bottom: 0 });
  let remembered = $state<Record<ZoneKey, number>>({ top: 15, bottom: 15 });
  let connected = $state(false);
  let supported = $state(false);
  let detail = $state("Starting…");
  let model = $state<string | null>(null);
  let modelName = $state<string | null>(null);

  /** A known mic is connected but Castlight cannot drive it yet. */
  let unsupported = $derived(model !== null && !supported);

  // Leading + trailing throttle: the first change goes out at once, later ones
  // are coalesced so dragging never floods the backend.
  let pending: Record<ZoneKey, number> | null = null;
  let timer: ReturnType<typeof setTimeout> | null = null;
  let lastSent = 0;

  function send() {
    if (timer !== null) {
      clearTimeout(timer);
      timer = null;
    }
    const payload = pending;
    pending = null;
    if (!payload) return;

    lastSent = performance.now();
    invoke("set_lighting", { top: payload.top, bottom: payload.bottom }).catch(
      (error: unknown) => console.warn("set_lighting failed", error),
    );
  }

  function push() {
    pending = { top: levels.top, bottom: levels.bottom };
    const wait = THROTTLE_MS - (performance.now() - lastSent);
    if (wait <= 0) {
      send();
    } else if (timer === null) {
      timer = setTimeout(send, wait);
    }
  }

  function setLevel(key: ZoneKey, value: number) {
    const level = Math.min(100, Math.max(0, Math.round(value)));
    levels[key] = level;
    if (level > 0) remembered[key] = level;
    push();
  }

  function toggle(key: ZoneKey) {
    if (levels[key] > 0) {
      remembered[key] = levels[key];
      levels[key] = 0;
    } else {
      levels[key] = remembered[key] || RESTORE_DEFAULT;
    }
    push();
  }

  function openHelp() {
    openUrl(SUPPORT_URL).catch((error: unknown) =>
      console.warn("could not open the help link", error),
    );
  }

  function applyStatus(status: DeviceStatus) {
    connected = status.connected;
    supported = status.supported;
    detail = status.detail;
    model = status.model;
    modelName = status.model_name;
  }

  onMount(() => {
    let disposed = false;
    let unlisten: UnlistenFn | undefined;
    let gotStatus = false;

    void (async () => {
      try {
        unlisten = await listen<DeviceStatus>("device-status", (event) => {
          gotStatus = true;
          applyStatus(event.payload);
        });
        if (disposed) {
          unlisten();
          unlisten = undefined;
          return;
        }

        const state = await invoke<StateDto>("get_state");
        levels.top = state.top;
        levels.bottom = state.bottom;
        remembered.top = state.top > 0 ? state.top : RESTORE_DEFAULT;
        remembered.bottom = state.bottom > 0 ? state.bottom : RESTORE_DEFAULT;
        // A status event that arrived meanwhile is newer than this snapshot.
        if (!gotStatus) {
          applyStatus({
            connected: state.connected,
            supported: state.supported,
            detail: state.detail,
            model: state.model,
            model_name: state.model_name,
          });
        }
      } catch (error: unknown) {
        detail = `Backend unavailable: ${String(error)}`;
      }
    })();

    return () => {
      disposed = true;
      unlisten?.();
      if (timer !== null) clearTimeout(timer);
    };
  });
</script>

<main
  class="flex h-screen flex-col gap-4 overflow-hidden bg-neutral-950 px-5 py-5 text-neutral-100 antialiased select-none"
>
  <header class="flex items-baseline justify-between">
    <h1 class="text-lg font-semibold tracking-tight">Castlight</h1>
    <span class="text-[10px] font-medium tracking-[0.18em] text-neutral-600 uppercase">
      {modelName ?? "QuadCast 2"}
    </span>
  </header>

  <div class="flex flex-1 items-center justify-center">
    <MicPreview
      {model}
      {modelName}
      top={levels.top}
      bottom={levels.bottom}
      mode={connected ? "custom" : "idle"}
    />
  </div>

  <div class="flex flex-col gap-3">
    {#if unsupported}
      <section class="rounded-xl border border-neutral-800 bg-neutral-900/60 px-4 py-4">
        <h2 class="text-sm font-semibold text-neutral-200">
          {modelName ?? "This mic"} detected
        </h2>
        <p class="mt-1 text-xs leading-relaxed text-neutral-400">
          Castlight doesn't support this mic yet. You can help add it.
        </p>
        <button
          type="button"
          class="mt-3 cursor-pointer rounded-lg border border-neutral-700 bg-neutral-800 px-3 py-1.5 text-xs font-medium text-neutral-100 transition-colors duration-150 hover:bg-neutral-700"
          onclick={openHelp}
        >
          How to help
        </button>
      </section>
    {:else}
      {#each ZONES as zone (zone.key)}
      {@const on = levels[zone.key] > 0}
      <section class="rounded-xl border border-neutral-800 bg-neutral-900/60 px-4 pt-3 pb-2">
        <div class="flex items-center justify-between gap-3">
          <span class="text-sm font-medium text-neutral-200">{zone.label}</span>
          <div class="flex items-center gap-3">
            <span class="w-9 text-right text-sm tabular-nums text-neutral-400">
              {levels[zone.key]}%
            </span>
            <button
              type="button"
              role="switch"
              aria-checked={on}
              aria-label="{zone.label} light"
              onclick={() => toggle(zone.key)}
              class="relative h-5 w-10 shrink-0 cursor-pointer rounded-full border transition-colors duration-150 {on
                ? 'border-red-400/60 bg-red-500/90'
                : 'border-neutral-700 bg-neutral-800'}"
            >
              <span
                class="absolute top-0.5 left-0.5 size-4 rounded-full bg-neutral-100 transition-transform duration-150 {on
                  ? 'translate-x-5'
                  : ''}"
              ></span>
            </button>
          </div>
        </div>

        <input
          type="range"
          min="0"
          max="100"
          step="1"
          class="slider"
          style="--fill: {levels[zone.key]}%"
          aria-label="{zone.label} brightness"
          value={levels[zone.key]}
          oninput={(event) => setLevel(zone.key, Number(event.currentTarget.value))}
        />
      </section>
      {/each}
    {/if}
  </div>

  <footer class="flex items-center gap-2 text-xs">
    <span
      class="size-2 shrink-0 rounded-full {connected
        ? 'bg-emerald-400 shadow-[0_0_6px_rgba(52,211,153,0.8)]'
        : unsupported
          ? 'bg-amber-400'
          : 'bg-neutral-600'}"
    ></span>
    <span
      class="shrink-0 font-medium {connected
        ? 'text-emerald-300'
        : unsupported
          ? 'text-amber-300'
          : 'text-neutral-400'}"
    >
      {connected ? "Connected" : unsupported ? "Not supported yet" : "Mic not found"}
    </span>
    <span class="truncate text-neutral-600" title={detail}>{detail}</span>
  </footer>
</main>
