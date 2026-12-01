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
    check_updates: boolean;
  }

  type UpdateState =
    | "idle"
    | "checking"
    | "available"
    | "downloading"
    | "ready"
    | "error";

  interface UpdateStatus {
    state: UpdateState;
    version?: string;
    notes?: string;
    progress?: number;
    error?: string;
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

  /** Update state mirrored from the backend's `update-status` event. */
  let update = $state<UpdateStatus>({ state: "idle" });
  let appVersion = $state("");
  let checkUpdates = $state(true);
  let settingsOpen = $state(false);
  let notesOpen = $state(false);
  /** Set while a manual check is in flight, so its result can be reported. */
  let checkRequested = $state(false);
  let checkResult = $state("");

  let showUpdateBanner = $derived(
    update.state === "available" ||
      update.state === "downloading" ||
      update.state === "ready" ||
      update.state === "error",
  );
  let updateProgress = $derived(
    Math.min(100, Math.max(0, Math.round(update.progress ?? 0))),
  );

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

  function applyUpdate(status: UpdateStatus) {
    update = status;
    // Notes belong to the offer, not to a download in progress.
    if (status.state !== "available") notesOpen = false;

    switch (status.state) {
      case "checking":
        checkResult = "Checking…";
        break;
      case "available":
        checkResult = `Castlight ${status.version ?? "update"} is available.`;
        checkRequested = false;
        break;
      case "idle":
        if (checkRequested) {
          checkResult = "You're up to date.";
          checkRequested = false;
        }
        break;
      case "downloading":
        checkResult = `Downloading ${status.progress ?? 0}%…`;
        break;
      case "ready":
        checkResult = "Restarting to update…";
        break;
      case "error":
        checkResult =
          status.error ?? "The update could not be installed.";
        checkRequested = false;
        break;
    }
  }

  function checkNow() {
    if (update.state === "checking") return;
    checkRequested = true;
    checkResult = "Checking…";
    invoke("check_for_updates").catch((error: unknown) => {
      checkRequested = false;
      checkResult = "Could not check for updates.";
      console.warn("check_for_updates failed", error);
    });
  }

  function installUpdate() {
    notesOpen = false;
    invoke("install_update").catch((error: unknown) => {
      update = {
        state: "error",
        version: update.version,
        error: "Could not start the update.",
      };
      checkResult = "Could not start the update.";
      console.warn("install_update failed", error);
    });
  }

  function retryUpdate() {
    if (update.version) {
      installUpdate();
    } else {
      checkNow();
    }
  }

  function toggleCheckUpdates() {
    const enabled = !checkUpdates;
    checkUpdates = enabled;
    invoke("set_check_updates", { enabled }).catch((error: unknown) => {
      checkUpdates = !enabled;
      checkResult = "Could not save the setting.";
      console.warn("set_check_updates failed", error);
    });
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
    let unlistenUpdate: UnlistenFn | undefined;
    let gotStatus = false;

    void (async () => {
      try {
        unlisten = await listen<DeviceStatus>("device-status", (event) => {
          gotStatus = true;
          applyStatus(event.payload);
        });
        unlistenUpdate = await listen<UpdateStatus>("update-status", (event) => {
          applyUpdate(event.payload);
        });
        if (disposed) {
          unlisten();
          unlisten = undefined;
          unlistenUpdate();
          unlistenUpdate = undefined;
          return;
        }

        const state = await invoke<StateDto>("get_state");
        checkUpdates = state.check_updates;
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

        invoke<string>("get_app_version")
          .then((version) => {
            if (!disposed) appVersion = version;
          })
          .catch((error: unknown) =>
            console.warn("get_app_version failed", error),
          );
        invoke<UpdateStatus>("get_update_status")
          .then((status) => {
            if (!disposed) applyUpdate(status);
          })
          .catch((error: unknown) =>
            console.warn("get_update_status failed", error),
          );
      } catch (error: unknown) {
        detail = `Backend unavailable: ${String(error)}`;
      }
    })();

    return () => {
      disposed = true;
      unlisten?.();
      unlistenUpdate?.();
      if (timer !== null) clearTimeout(timer);
    };
  });
</script>

<main class="window">
  {#if showUpdateBanner}
    <section
      class="banner"
      class:is-error={update.state === "error"}
      aria-live="polite"
    >
      {#if update.state === "available"}
        <div class="banner-row">
          <p class="banner-text">
            Castlight <span class="banner-version">{update.version}</span> is
            available
          </p>
          <div class="banner-actions">
            <button
              type="button"
              class="banner-link"
              aria-expanded={notesOpen}
              onclick={() => (notesOpen = !notesOpen)}
            >
              What's new
            </button>
            <button type="button" class="banner-primary" onclick={installUpdate}>
              Update
            </button>
          </div>
        </div>
        {#if notesOpen}
          <p class="banner-notes">
            {update.notes?.trim() || "No release notes for this version."}
          </p>
        {/if}
      {:else if update.state === "downloading"}
        <div class="banner-row">
          <p class="banner-text">
            Downloading Castlight <span class="banner-version"
              >{update.version}</span
            >…
          </p>
          <span class="banner-percent">{updateProgress}%</span>
        </div>
        <div
          class="progress"
          role="progressbar"
          aria-label="Update download"
          aria-valuemin="0"
          aria-valuemax="100"
          aria-valuenow={updateProgress}
        >
          <span style="width: {updateProgress}%"></span>
        </div>
      {:else if update.state === "ready"}
        <p class="banner-text">Update ready. Restarting…</p>
      {:else if update.state === "error"}
        <div class="banner-row">
          <p class="banner-text banner-error">
            {update.error ?? "The update could not be installed."}
          </p>
          <button type="button" class="banner-secondary" onclick={retryUpdate}>
            Try again
          </button>
        </div>
      {/if}
    </section>
  {/if}

  <div class="topbar">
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
      <button
        type="button"
        class="gear"
        class:is-open={settingsOpen}
        aria-label="Settings"
        aria-expanded={settingsOpen}
        aria-controls="settings-panel"
        onclick={() => (settingsOpen = !settingsOpen)}
      >
        <svg
          viewBox="0 0 20 20"
          width="18"
          height="18"
          fill="none"
          stroke="currentColor"
          stroke-width="1.75"
          stroke-linecap="round"
          stroke-linejoin="round"
          aria-hidden="true"
        >
          <circle cx="10" cy="10" r="2.5" />
          <path
            d="M10 2.8v2M10 15.2v2M2.8 10h2M15.2 10h2M4.9 4.9l1.4 1.4M13.7 13.7l1.4 1.4M15.1 4.9l-1.4 1.4M6.3 13.7l-1.4 1.4"
          />
        </svg>
      </button>
    </header>

    {#if settingsOpen}
      <aside id="settings-panel" class="settings" aria-label="Settings">
      <div class="settings-head">
        <h2 class="settings-title">Settings</h2>
        <button
          type="button"
          class="settings-close"
          aria-label="Close settings"
          onclick={() => (settingsOpen = false)}
        >
          <svg
            viewBox="0 0 20 20"
            width="16"
            height="16"
            fill="none"
            stroke="currentColor"
            stroke-width="1.75"
            stroke-linecap="round"
            aria-hidden="true"
          >
            <path d="m5 5 10 10M15 5 5 15" />
          </svg>
        </button>
      </div>

      <div class="setting-row">
        <div class="setting-copy">
          <span class="setting-name">Check for updates automatically</span>
          <span class="setting-note">Once a day while Castlight is running.</span>
        </div>
        <Toggle
          checked={checkUpdates}
          label="Check for updates automatically"
          ontoggle={toggleCheckUpdates}
        />
      </div>

      <div class="setting-row">
        <div class="setting-copy">
          <span class="setting-name">Updates</span>
          <span class="setting-note"
            >{checkResult || "Castlight checks quietly in the background."}</span
          >
        </div>
        <button
          type="button"
          class="secondary"
          onclick={checkNow}
          disabled={update.state === "checking"}
        >
          Check now
        </button>
      </div>

      <div class="settings-foot">
        <span>Version</span>
        <span class="settings-version">{appVersion || "…"}</span>
      </div>
      </aside>
    {/if}
  </div>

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
    position: relative;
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

  /* ---------- update banner ---------- */

  .banner {
    display: flex;
    flex: none;
    flex-direction: column;
    gap: var(--cl-space-2);
    padding: var(--cl-space-2) var(--cl-space-3);
    background: var(--cl-surface);
    border: 1px solid var(--cl-line);
    border-radius: var(--cl-radius-md);
    box-shadow: var(--cl-shadow);
  }

  .banner-row {
    display: flex;
    align-items: center;
    gap: var(--cl-space-2);
    min-width: 0;
  }

  .banner-text {
    flex: 1;
    min-width: 0;
    font-size: var(--cl-text-sm);
    line-height: 1.35;
    color: var(--cl-text-muted);
  }

  .banner-version {
    color: var(--cl-text);
    font-weight: var(--cl-weight-medium);
  }

  .banner-error {
    color: var(--cl-error);
  }

  .banner-actions {
    display: flex;
    flex: none;
    align-items: center;
    gap: var(--cl-space-2);
  }

  .banner-link {
    padding: 0;
    border: 0;
    background: none;
    color: var(--cl-text-muted);
    font-size: var(--cl-text-xs);
    cursor: pointer;
    text-decoration: underline;
    text-decoration-color: var(--cl-line-strong);
    text-underline-offset: 2px;
  }

  .banner-link:hover {
    color: var(--cl-text);
  }

  .banner-primary,
  .banner-secondary {
    display: inline-flex;
    flex: none;
    align-items: center;
    justify-content: center;
    height: 26px;
    padding: 0 var(--cl-space-3);
    border-radius: var(--cl-radius-sm);
    font-size: var(--cl-text-xs);
    font-weight: var(--cl-weight-medium);
    line-height: 1;
    cursor: pointer;
  }

  .banner-primary {
    border: 0;
    background: var(--cl-gradient);
    color: var(--cl-accent-text);
    box-shadow: var(--cl-glow-sm);
  }

  .banner-secondary {
    border: 1px solid var(--cl-line);
    background: transparent;
    color: var(--cl-text-muted);
  }

  .banner-secondary:hover {
    background: var(--cl-raised);
    color: var(--cl-text);
  }

  .banner-primary:active,
  .banner-secondary:active {
    transform: scale(0.97);
  }

  .banner-notes {
    max-height: 104px;
    overflow: auto;
    padding: var(--cl-space-2);
    border-radius: var(--cl-radius-sm);
    background: var(--cl-bg);
    color: var(--cl-text-muted);
    font-size: var(--cl-text-xs);
    line-height: 1.45;
    white-space: pre-wrap;
    user-select: text;
    -webkit-user-select: text;
  }

  .banner-percent {
    flex: none;
    color: var(--cl-text-faint);
    font-size: var(--cl-text-xs);
    font-variant-numeric: tabular-nums;
  }

  .progress {
    height: 2px;
    overflow: hidden;
    border-radius: var(--cl-radius-pill);
    background: var(--cl-line);
  }

  .progress span {
    display: block;
    height: 100%;
    border-radius: inherit;
    background: var(--cl-gradient-h);
    transition: width var(--cl-dur-base) var(--cl-ease);
  }

  /* ---------- header ---------- */

  .topbar {
    position: relative;
    flex: none;
  }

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

  .gear {
    display: inline-flex;
    flex: none;
    align-items: center;
    justify-content: center;
    width: 26px;
    height: 26px;
    padding: 0;
    border: 1px solid var(--cl-line);
    border-radius: var(--cl-radius-sm);
    background: transparent;
    color: var(--cl-text-muted);
    cursor: pointer;
    transition:
      background var(--cl-dur-fast) var(--cl-ease),
      color var(--cl-dur-fast) var(--cl-ease);
  }

  .gear:hover {
    background: var(--cl-raised);
    color: var(--cl-text);
  }

  .gear.is-open {
    border-color: var(--cl-line-strong);
    color: var(--cl-accent);
  }

  .gear:focus-visible {
    outline: 2px solid var(--cl-line-strong);
    outline-offset: 2px;
  }

  /* ---------- settings ---------- */

  .settings {
    position: absolute;
    top: calc(100% + var(--cl-space-2));
    right: 0;
    left: 0;
    z-index: 20;
    display: flex;
    flex-direction: column;
    gap: var(--cl-space-3);
    padding: var(--cl-space-3);
    background: var(--cl-surface);
    border: 1px solid var(--cl-line-strong);
    border-radius: var(--cl-radius-lg);
    box-shadow: var(--cl-shadow);
  }

  .settings-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--cl-space-2);
  }

  .settings-title {
    font-family: var(--cl-font-display);
    font-size: var(--cl-text-sm);
    font-weight: var(--cl-weight-medium);
    line-height: 1;
  }

  .settings-close {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 24px;
    height: 24px;
    padding: 0;
    border: 0;
    border-radius: var(--cl-radius-sm);
    background: transparent;
    color: var(--cl-text-faint);
    cursor: pointer;
  }

  .settings-close:hover {
    background: var(--cl-raised);
    color: var(--cl-text);
  }

  .setting-row {
    display: flex;
    align-items: center;
    gap: var(--cl-space-3);
  }

  .setting-copy {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .setting-name {
    font-size: var(--cl-text-sm);
    line-height: 1.25;
    color: var(--cl-text);
  }

  .setting-note {
    font-size: var(--cl-text-xs);
    line-height: 1.35;
    color: var(--cl-text-faint);
  }

  .secondary {
    display: inline-flex;
    flex: none;
    align-items: center;
    justify-content: center;
    height: 28px;
    padding: 0 var(--cl-space-3);
    border: 1px solid var(--cl-line);
    border-radius: var(--cl-radius-sm);
    background: transparent;
    color: var(--cl-text-muted);
    font-size: var(--cl-text-xs);
    line-height: 1;
    cursor: pointer;
  }

  .secondary:hover {
    background: var(--cl-raised);
    color: var(--cl-text);
  }

  .secondary:active {
    transform: scale(0.97);
  }

  .secondary:disabled {
    opacity: 0.5;
    cursor: default;
  }

  .settings-foot {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding-top: var(--cl-space-2);
    border-top: 1px solid var(--cl-line);
    color: var(--cl-text-faint);
    font-size: var(--cl-text-xs);
  }

  .settings-version {
    color: var(--cl-text-muted);
    font-family: var(--cl-font-mono);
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

    .progress span {
      transition: none;
    }
  }
</style>
