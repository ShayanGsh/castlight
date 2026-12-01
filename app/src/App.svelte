<script lang="ts">
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { listen, type UnlistenFn } from "@tauri-apps/api/event";

  type ZoneKey = "top" | "bottom";

  interface StateDto {
    top: number;
    bottom: number;
    connected: boolean;
    detail: string;
  }

  interface DeviceStatus {
    connected: boolean;
    detail: string;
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

  let levels = $state<Record<ZoneKey, number>>({ top: 15, bottom: 0 });
  let remembered = $state<Record<ZoneKey, number>>({ top: 15, bottom: 15 });
  let connected = $state(false);
  let detail = $state("Starting…");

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

  function glow(level: number): number {
    return 0.08 + 0.92 * (level / 100);
  }

  onMount(() => {
    let disposed = false;
    let unlisten: UnlistenFn | undefined;
    let gotStatus = false;

    void (async () => {
      try {
        unlisten = await listen<DeviceStatus>("device-status", (event) => {
          gotStatus = true;
          connected = event.payload.connected;
          detail = event.payload.detail;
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
          connected = state.connected;
          detail = state.detail;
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
      QuadCast 2
    </span>
  </header>

  <div class="flex flex-1 items-center justify-center">
    <svg viewBox="0 0 160 190" class="h-44 w-auto" aria-hidden="true">
      <defs>
        <radialGradient id="glow-top" cx="50%" cy="50%" r="50%">
          <stop offset="0%" stop-color="#ff5a4d" stop-opacity="1" />
          <stop offset="60%" stop-color="#ef2b20" stop-opacity="0.55" />
          <stop offset="100%" stop-color="#b91c1c" stop-opacity="0" />
        </radialGradient>
        <radialGradient id="glow-bottom" cx="50%" cy="50%" r="50%">
          <stop offset="0%" stop-color="#ff5a4d" stop-opacity="1" />
          <stop offset="60%" stop-color="#ef2b20" stop-opacity="0.55" />
          <stop offset="100%" stop-color="#b91c1c" stop-opacity="0" />
        </radialGradient>
        <clipPath id="capsule">
          <rect x="48" y="4" width="64" height="124" rx="32" />
        </clipPath>
      </defs>

      <!-- stand -->
      <path d="M80 128v34" stroke="#3f3f46" stroke-width="5" stroke-linecap="round" />
      <rect x="54" y="164" width="52" height="9" rx="4.5" fill="#27272a" />

      <!-- capsule body -->
      <rect
        x="48"
        y="4"
        width="64"
        height="124"
        rx="32"
        fill="#131316"
        stroke="#3f3f46"
        stroke-width="1.5"
      />
      <rect
        x="55"
        y="11"
        width="50"
        height="110"
        rx="25"
        fill="none"
        stroke="#232327"
        stroke-width="1"
      />

      <!-- glows, clipped to the capsule -->
      <g clip-path="url(#capsule)">
        <ellipse
          cx="80"
          cy="34"
          rx="48"
          ry="42"
          fill="url(#glow-top)"
          style:opacity={glow(levels.top)}
        />
        <ellipse
          cx="80"
          cy="108"
          rx="48"
          ry="42"
          fill="url(#glow-bottom)"
          style:opacity={glow(levels.bottom)}
        />
      </g>
    </svg>
  </div>

  <div class="flex flex-col gap-3">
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
  </div>

  <footer class="flex items-center gap-2 text-xs">
    <span
      class="size-2 shrink-0 rounded-full {connected
        ? 'bg-emerald-400 shadow-[0_0_6px_rgba(52,211,153,0.8)]'
        : 'bg-neutral-600'}"
    ></span>
    <span class="shrink-0 font-medium {connected ? 'text-emerald-300' : 'text-neutral-400'}">
      {connected ? "Connected" : "Mic not found"}
    </span>
    <span class="truncate text-neutral-600" title={detail}>{detail}</span>
  </footer>
</main>
