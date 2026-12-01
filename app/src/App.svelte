<script lang="ts">
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { listen, type UnlistenFn } from "@tauri-apps/api/event";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import MicPreview from "./lib/mics/MicPreview.svelte";
  import Slider from "./lib/ui/Slider.svelte";
  import Toggle from "./lib/ui/Toggle.svelte";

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
  /** Quiet line shown while no mic is around. */
  const PLUG_IN = "Plug in your mic — Castlight will connect automatically.";
  /** The backend's own wording when no supported mic is present. */
  const NOT_FOUND = "no supported microphone found";

  let levels = $state<Record<ZoneKey, number>>({ top: 15, bottom: 0 });
  let remembered = $state<Record<ZoneKey, number>>({ top: 15, bottom: 15 });
  // Once the user has touched a control their value wins over a state snapshot
  // that was already in flight; a late echo must never repaint the drawing.
  let edited = false;
  let connected = $state(false);
  let supported = $state(false);
  let detail = $state("Starting…");
  let model = $state<string | null>(null);
  let modelName = $state<string | null>(null);

  /** A known mic is connected but Castlight cannot drive it yet. */
  let unsupported = $derived(model !== null && !supported);
  let statusLabel = $derived(
    connected ? "Connected" : unsupported ? "Not supported" : "Mic not found",
  );

  /** The backend detail can be a raw HID path; that only ever goes to the console. */
  const looksLikePath = (text: string) =>
    text.includes("\\\\?\\") || /hid#/i.test(text);

  /**
   * Human line for the footer. `null` means there is nothing worth saying, which
   * is the normal connected case: the zones get the room instead.
   */
  let notice = $derived.by(() => {
    if (connected || unsupported) return null;
    const text = detail.trim();
    if (text === "" || text === "Starting…") return null;
    if (text === NOT_FOUND || looksLikePath(text)) return PLUG_IN;
    return text;
  });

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
    edited = true;
    levels[key] = level;
    if (level > 0) remembered[key] = level;
    push();
  }

  function toggle(key: ZoneKey) {
    edited = true;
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
    // The raw detail (often a HID device path) is for debugging only.
    console.debug("device status", {
      connected: status.connected,
      supported: status.supported,
      detail: status.detail,
      model: status.model,
    });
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
        // Only seed the controls if the user has not edited them meanwhile.
        if (!edited) {
          levels.top = state.top;
          levels.bottom = state.bottom;
          remembered.top = state.top > 0 ? state.top : RESTORE_DEFAULT;
          remembered.bottom = state.bottom > 0 ? state.bottom : RESTORE_DEFAULT;
        }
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

<main class="window">
  <header class="head">
    <span class="mark" aria-hidden="true"></span>
    <h1 class="title">Castlight</h1>
    {#if modelName}
      <span class="model">{modelName}</span>
    {/if}
    <span class="status" class:is-on={connected}>
      <span class="dot" aria-hidden="true"></span>
      <span>{statusLabel}</span>
    </span>
  </header>

  <MicPreview
    {model}
    {modelName}
    top={levels.top}
    bottom={levels.bottom}
    mode={connected ? "custom" : "idle"}
  />

  <div class="zones">
    {#if unsupported}
      <section class="support">
        <h2 class="support-title">{modelName ?? "This mic"} detected</h2>
        <p class="support-copy">
          Castlight doesn't support this mic yet. You can help add it.
        </p>
        <button type="button" class="primary" onclick={openHelp}>
          How to help
        </button>
      </section>
    {:else}
      {#each ZONES as zone (zone.key)}
        {@const on = levels[zone.key] > 0}
        <section class="zone" data-on={on}>
          <div class="zone-head">
            <span class="zone-name">{zone.label}</span>
            <span class="zone-value">
              <span class="zone-number">{levels[zone.key]}</span>
              <span class="zone-unit">%</span>
            </span>
            <Toggle
              checked={on}
              label="{zone.label} light"
              ontoggle={() => toggle(zone.key)}
            />
          </div>
          <Slider
            value={levels[zone.key]}
            label="{zone.label} brightness"
            off={!on}
            onchange={(value) => setLevel(zone.key, value)}
          />
        </section>
      {/each}
    {/if}
  </div>

  {#if notice}
    <footer class="foot">
      <span class="detail">{notice}</span>
    </footer>
  {/if}
</main>

<style>
  .window {
    display: flex;
    flex-direction: column;
    gap: var(--cl-space-3);
    height: 100vh;
    padding: var(--cl-space-4);
    overflow: hidden;
    color: var(--cl-text);
    font-family: var(--cl-font);
    background: var(--cl-bg);
  }

  /* ---------- header ---------- */

  .head {
    display: flex;
    flex: none;
    align-items: center;
    gap: var(--cl-space-2);
    min-width: 0;
  }

  .mark {
    position: relative;
    flex: none;
    width: 26px;
    height: 26px;
    border: 1px solid var(--cl-line);
    border-radius: var(--cl-radius-sm);
    background: radial-gradient(circle at 50% 38%, var(--cl-surface), var(--cl-bg));
  }

  .mark::before {
    content: "";
    position: absolute;
    left: 50%;
    top: 6px;
    width: 10px;
    height: 15px;
    margin-left: -5px;
    border-radius: 5px;
    background: linear-gradient(180deg, var(--cl-line), var(--cl-raised));
  }

  .mark::after {
    content: "";
    position: absolute;
    left: 50%;
    top: 6px;
    width: 10px;
    height: 8px;
    margin-left: -5px;
    border-radius: 5px 5px 0 0;
    background: var(--cl-gradient);
  }

  .title {
    flex: none;
    font-family: var(--cl-font-display);
    font-size: var(--cl-text-md);
    font-weight: var(--cl-weight-medium);
    line-height: 1;
  }

  .model {
    overflow: hidden;
    font-size: var(--cl-text-xs);
    color: var(--cl-text-faint);
    white-space: nowrap;
    text-overflow: ellipsis;
  }

  .status {
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: var(--cl-space-2);
    margin-left: auto;
    padding: var(--cl-space-1) var(--cl-space-3);
    border: 1px solid var(--cl-line);
    border-radius: var(--cl-radius-pill);
    background: var(--cl-surface);
    font-size: var(--cl-text-xs);
    color: var(--cl-text-muted);
    white-space: nowrap;
  }

  .dot {
    position: relative;
    flex: none;
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--cl-text-faint);
  }

  .is-on .dot {
    background: var(--cl-ok);
  }

  .is-on .dot::after {
    content: "";
    position: absolute;
    inset: 0;
    border-radius: 50%;
    background: var(--cl-ok);
    animation: status-pulse 2s var(--cl-ease) infinite;
  }

  @keyframes status-pulse {
    0% {
      transform: scale(1);
      opacity: 0.45;
    }
    70% {
      transform: scale(2.4);
      opacity: 0;
    }
    100% {
      transform: scale(2.4);
      opacity: 0;
    }
  }

  /* ---------- zones ---------- */

  .zones {
    display: flex;
    flex: none;
    flex-direction: column;
    gap: var(--cl-space-3);
  }

  .zone {
    display: flex;
    flex-direction: column;
    gap: var(--cl-space-2);
    padding: var(--cl-space-3);
    background: var(--cl-surface);
    border: 1px solid var(--cl-line);
    border-radius: var(--cl-radius-lg);
    box-shadow: var(--cl-shadow);
    transition: opacity var(--cl-dur-base) var(--cl-ease);
  }

  .zone[data-on="false"] {
    opacity: 0.6;
  }

  .zone-head {
    display: flex;
    align-items: center;
    gap: var(--cl-space-2);
  }

  .zone-name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    font-size: var(--cl-text-sm);
    font-weight: var(--cl-weight-medium);
    color: var(--cl-text-muted);
    white-space: nowrap;
    text-overflow: ellipsis;
  }

  .zone-value {
    display: inline-flex;
    align-items: baseline;
    gap: 2px;
    color: var(--cl-text);
    font-family: var(--cl-font-display);
    font-size: var(--cl-text-xl);
    font-weight: var(--cl-weight-bold);
    font-variant-numeric: tabular-nums;
    line-height: 1;
  }

  .zone-unit {
    font-size: var(--cl-text-xs);
    font-weight: var(--cl-weight-regular);
    color: var(--cl-text-faint);
  }

  /* ---------- unsupported mic ---------- */

  .support {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: var(--cl-space-2);
    padding: var(--cl-space-4);
    background: var(--cl-surface);
    border: 1px solid var(--cl-line);
    border-radius: var(--cl-radius-lg);
    box-shadow: var(--cl-shadow);
  }

  .support-title {
    font-size: var(--cl-text-md);
    font-weight: var(--cl-weight-medium);
    line-height: 1.2;
  }

  .support-copy {
    font-size: var(--cl-text-sm);
    line-height: 1.45;
    color: var(--cl-text-muted);
  }

  .primary {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    height: 36px;
    margin-top: var(--cl-space-1);
    padding: 0 var(--cl-space-4);
    border: 0;
    border-radius: var(--cl-radius-md);
    background: var(--cl-gradient);
    color: var(--cl-accent-text);
    font-size: var(--cl-text-sm);
    font-weight: var(--cl-weight-medium);
    line-height: 1;
    cursor: pointer;
    box-shadow: var(--cl-glow-sm);
    transition:
      transform var(--cl-dur-fast) var(--cl-ease),
      box-shadow var(--cl-dur-fast) var(--cl-ease);
  }

  .primary:hover {
    box-shadow: var(--cl-glow-md);
  }

  .primary:active {
    transform: scale(0.97);
  }

  .primary:focus-visible {
    outline: 2px solid var(--cl-line-strong);
    outline-offset: 2px;
  }

  /* ---------- footer ---------- */

  /* Only rendered when there is something human to say, so the mic's tile can
     take the freed space while it is connected. */
  .foot {
    display: flex;
    flex: none;
    align-items: center;
    min-width: 0;
    min-height: 14px;
  }

  .detail {
    font-size: var(--cl-text-xs);
    line-height: 1.35;
    color: var(--cl-text-faint);
  }

  @media (prefers-reduced-motion: reduce) {
    .is-on .dot::after {
      animation: none;
    }
  }
</style>
