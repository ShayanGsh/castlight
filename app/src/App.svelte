<script lang="ts">
  import { onMount } from "svelte";
  import type { UnlistenFn } from "@tauri-apps/api/event";
  import { invoke, listenEvent, openExternal } from "./lib/backend";
  import { parseNotes, type InlineToken } from "./lib/notes";
  import MicPreview from "./lib/mics/MicPreview.svelte";
  import Slider from "./lib/ui/Slider.svelte";
  import Toggle from "./lib/ui/Toggle.svelte";
  import {
    EFFECTS,
    clampInt,
    normalizeEffect,
    normalizeScene,
    peakLevels,
    type EffectName,
    type Levels,
    type Phase,
    type Scene,
    type ZoneEffect,
    type ZoneKey,
  } from "./lib/scene";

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

  type LightingMode = "zones" | "linked";
  type Tab = "brightness" | "effects";

  const ZONES: ZoneSpec[] = [
    { key: "top", label: "Top" },
    { key: "bottom", label: "Bottom" },
  ];

  /** The mic's own wave is a scene mode, not an effect, so it has its own path. */
  const WAVE_GLYPH = "M2 8c1.5-4 3-4 4.5 0s3 4 4.5 0";

  /** Frames arrive about 18 times a second; this gap means they stopped. */
  const LEVEL_STALE_MS = 300;
  /** Where to read how to add support for a model Castlight cannot drive yet. */
  const SUPPORT_URL =
    "https://github.com/ShayanGsh/castlight/blob/main/docs/device-support.md";
  /** Quiet line shown while no mic is around. */
  const PLUG_IN = "Plug in your mic — Castlight will connect automatically.";
  /** The backend's own wording when no supported mic is present. */
  const NOT_FOUND = "no supported microphone found";

  /** Live per-frame levels; `null` means no frame arrived within the stale gap. */
  let live = $state<Levels | null>(null);
  let staleTimer: ReturnType<typeof setTimeout> | null = null;

  let mode = $state<LightingMode>("zones");
  let selectedZone = $state<ZoneKey>("top");
  let zones = $state<Record<ZoneKey, ZoneEffect>>({
    top: normalizeEffect({ effect: "solid", max: 15 }),
    bottom: normalizeEffect({ effect: "solid", max: 0 }),
  });
  let linked = $state<ZoneEffect>(normalizeEffect({ effect: "solid", max: 100 }));
  let phase = $state<Phase>("sync");

  /** The mic's wave is an overlay: the last Castlight scene stays underneath. */
  let wave = $state(false);
  /** Session-only tab choice; always starts on brightness. */
  let tab = $state<Tab>("brightness");

  // A `get_scene` snapshot that arrives after the user touches a control must
  // never repaint the UI; the user's values already went to the backend.
  let touched = false;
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

  /** Version this launch replaced, shown once as a small note. */
  let updatedTo = $state<string | null>(null);
  let updatedDismissed = $state(false);

  let showUpdateBanner = $derived(
    update.state === "available" ||
      update.state === "downloading" ||
      update.state === "ready" ||
      update.state === "error",
  );
  /** Notes are plain Markdown; this is the safe token view of them. */
  let updateNotes = $derived.by(() => {
    const notes = update.notes?.trim() ?? "";
    return parseNotes(notes || "No release notes for this version.");
  });
  let updateProgress = $derived(
    Math.min(100, Math.max(0, Math.round(update.progress ?? 0))),
  );

  let currentScene = $derived.by(buildScene);
  let activeEffect = $derived(mode === "linked" ? linked : zones[selectedZone]);
  let scopeLabel = $derived(
    mode === "zones" ? (selectedZone === "top" ? "Top" : "Bottom") : "Both zones",
  );
  let displayLevels = $derived(
    wave ? { top: 0, bottom: 0 } : (live ?? peakLevels(currentScene)),
  );
  // Without a mic there is still a scene to preview; the status line says why
  // nothing is connected. An unsupported model keeps its own dark outline.
  let previewModel = $derived(model ?? "quadcast2");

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

  function cloneEffect(effect: ZoneEffect): ZoneEffect {
    return { ...effect };
  }

  function cloneZones(
    value: Record<ZoneKey, ZoneEffect>,
  ): Record<ZoneKey, ZoneEffect> {
    return { top: cloneEffect(value.top), bottom: cloneEffect(value.bottom) };
  }

  /** The exact JSON the backend's `Scene` type expects. */
  function buildScene(): Scene {
    if (wave) return { mode: "mic_wave" };
    if (mode === "linked") {
      return { mode: "linked", effect: normalizeEffect(linked), phase };
    }
    return {
      mode: "zones",
      top: normalizeEffect(zones.top),
      bottom: normalizeEffect(zones.bottom),
    };
  }

  /** `set_scene` is cheap and saving is debounced in Rust, so send every step. */
  function apply() {
    touched = true;
    invoke("set_scene", { scene: buildScene() }).catch((error: unknown) =>
      console.warn("set_scene failed", error),
    );
  }

  function adoptScene(scene: Scene) {
    const next = normalizeScene(scene);
    if (next.mode === "mic_wave") {
      wave = true;
      clearStale();
      live = null;
      return;
    }

    wave = false;
    if (next.mode === "linked") {
      mode = "linked";
      linked = cloneEffect(next.effect);
      phase = next.phase;
    } else {
      mode = "zones";
      zones = cloneZones({ top: next.top, bottom: next.bottom });
    }
  }

  function clearStale() {
    if (staleTimer === null) return;
    clearTimeout(staleTimer);
    staleTimer = null;
  }

  function acceptLevels(payload: Levels) {
    live = payload;
    clearStale();
    staleTimer = setTimeout(() => {
      live = null;
      staleTimer = null;
    }, LEVEL_STALE_MS);
  }

  /** Applies a change to whichever effect the current mode shows. */
  function updateActive(patch: Partial<ZoneEffect>) {
    if (wave) return;
    const next = normalizeEffect({ ...activeEffect, ...patch });
    if (mode === "linked") {
      linked = next;
    } else {
      zones[selectedZone] = next;
    }
    apply();
  }

  function chooseEffect(effect: EffectName) {
    // Picking a real effect is also how you leave the mic's own wave.
    wave = false;
    updateActive({ effect });
  }

  /** Brightness on the brightness tab only moves a zone's high value. */
  function setZoneMax(zone: ZoneKey, value: number) {
    if (wave) return;
    const max = Math.max(clampInt(value, 0, 100), zones[zone].min);
    zones[zone] = { ...zones[zone], max };
    apply();
  }

  function setLinkedBrightness(value: number) {
    if (wave) return;
    const max = Math.max(clampInt(value, 0, 100), linked.min);
    linked = { ...linked, max };
    apply();
  }

  function setLow(value: number) {
    updateActive({
      min: Math.min(clampInt(value, 0, 100), activeEffect.max),
    });
  }

  function setSpeed(value: number) {
    updateActive({ speed: clampInt(value, 1, 100) });
  }

  function setPhase(next: Phase) {
    if (mode !== "linked" || phase === next) return;
    phase = next;
    apply();
  }

  function chooseWave() {
    if (wave) return;
    wave = true;
    clearStale();
    live = null;
    apply();
  }

  /** Return from the mic's wave to the scene that was underneath it. */
  function useCastlight() {
    if (!wave) return;
    wave = false;
    apply();
  }

  function toggleLinked() {
    changeMode(mode === "linked" ? "zones" : "linked");
  }

  function changeMode(next: LightingMode) {
    if (next === mode) return;
    touched = true;

    if (next === "linked") {
      linked = cloneEffect(zones[selectedZone]);
      mode = "linked";
    } else {
      zones = cloneZones({ top: linked, bottom: linked });
      mode = "zones";
    }
    apply();
  }

  function openHelp() {
    openExternal(SUPPORT_URL).catch((error: unknown) =>
      console.warn("could not open the help link", error),
    );
  }

  function openNoteLink(url: string) {
    openExternal(url).catch((error: unknown) =>
      console.warn("could not open the release link", error),
    );
  }

  function openReleaseNotes() {
    if (!updatedTo) return;
    openNoteLink(
      `https://github.com/ShayanGsh/castlight/releases/tag/v${encodeURIComponent(updatedTo)}`,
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
    let unlistenLevels: UnlistenFn | undefined;
    let unlistenUpdate: UnlistenFn | undefined;
    let gotStatus = false;

    void (async () => {
      try {
        unlisten = await listenEvent<DeviceStatus>(
          "device-status",
          (status) => {
            gotStatus = true;
            applyStatus(status);
          },
        );
        unlistenLevels = await listenEvent<Levels>("levels", acceptLevels);
        unlistenUpdate = await listenEvent<UpdateStatus>(
          "update-status",
          (status) => applyUpdate(status),
        );
        if (disposed) {
          unlisten();
          unlisten = undefined;
          unlistenLevels();
          unlistenLevels = undefined;
          unlistenUpdate();
          unlistenUpdate = undefined;
          return;
        }

        const state = await invoke<StateDto>("get_state");
        checkUpdates = state.check_updates;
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

        invoke<Scene>("get_scene")
          .then((scene) => {
            if (!disposed && !touched) adoptScene(scene);
          })
          .catch((error: unknown) => console.warn("get_scene failed", error));

        invoke<string>("get_app_version")
          .then((version) => {
            if (!disposed) appVersion = version;
          })
          .catch((error: unknown) =>
            console.warn("get_app_version failed", error),
          );
        invoke<string | null>("get_updated_note")
          .then((version) => {
            if (!disposed && version) updatedTo = version;
          })
          .catch((error: unknown) =>
            console.warn("get_updated_note failed", error),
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
      unlistenLevels?.();
      unlistenUpdate?.();
      clearStale();
    };
  });
</script>

{#snippet inlineNotes(tokens: InlineToken[])}
  {#each tokens as token, index (index)}
    {#if token.type === "bold"}
      <strong class="note-bold">{token.text}</strong>
    {:else if token.type === "code"}
      <code class="note-code">{token.text}</code>
    {:else if token.type === "link"}
      <button
        type="button"
        class="note-link"
        onclick={() => openNoteLink(token.url)}
      >
        {token.text}
      </button>
    {:else}
      {token.text}
    {/if}
  {/each}
{/snippet}

<main class="window">
  {#if updatedTo && !updatedDismissed}
    <section class="banner" aria-live="polite">
      <div class="banner-row">
        <p class="banner-text">
          Updated to <span class="banner-version">{updatedTo}</span>
        </p>
        <div class="banner-actions">
          <button type="button" class="banner-link" onclick={openReleaseNotes}>
            What's new
          </button>
          <button
            type="button"
            class="banner-dismiss"
            aria-label="Dismiss"
            onclick={() => (updatedDismissed = true)}
          >
            <svg
              viewBox="0 0 20 20"
              width="14"
              height="14"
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
      </div>
    </section>
  {/if}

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
          <div class="banner-notes">
            {#each updateNotes as block, index (index)}
              {#if block.type === "list"}
                <ul class="note-list">
                  {#each block.items as item, itemIndex (itemIndex)}
                    <li>{@render inlineNotes(item)}</li>
                  {/each}
                </ul>
              {:else}
                <p class="note-para">{@render inlineNotes(block.tokens)}</p>
              {/if}
            {/each}
          </div>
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

  {#if !unsupported}
    <div class="tabs" role="tablist" aria-label="Lighting controls">
      <button
        type="button"
        role="tab"
        class:on={tab === "brightness"}
        aria-selected={tab === "brightness"}
        onclick={() => (tab = "brightness")}
      >
        Brightness
      </button>
      <button
        type="button"
        role="tab"
        class:on={tab === "effects"}
        aria-selected={tab === "effects"}
        onclick={() => (tab = "effects")}
      >
        Effects
      </button>
    </div>
  {/if}

  <div class="preview" class:is-compact={!unsupported && tab === "effects"}>
    <MicPreview
      model={previewModel}
      {modelName}
      top={displayLevels.top}
      bottom={displayLevels.bottom}
      mode={wave ? "idle" : "custom"}
    />
  </div>

  <div class="controls">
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
    {:else if tab === "brightness"}
      <section class="card">
        {#if mode === "linked"}
          <div class="control">
            <div class="control-head">
              <span class="zname">Both zones</span>
              <span class="big-value">{linked.max}%</span>
            </div>
            <Slider
              value={linked.max}
              label="Both zones brightness"
              disabled={wave}
              onchange={setLinkedBrightness}
            />
          </div>
          {#if wave}
            <p class="hintline">
              The mic is running its own wave. Brightness is not sent.
            </p>
            <button
              type="button"
              class="secondary inline"
              onclick={useCastlight}
            >
              Use Castlight lighting
            </button>
          {:else}
            <p class="hintline">Linked: both zones share one effect.</p>
          {/if}
        {:else}
          <div class="control">
            <div class="control-head">
              <span class="zname">Top</span>
              <span class="big-value">{zones.top.max}%</span>
            </div>
            <Slider
              value={zones.top.max}
              label="Top brightness"
              disabled={wave}
              onchange={(value) => setZoneMax("top", value)}
            />
          </div>
          <div class="divider"></div>
          <div class="control">
            <div class="control-head">
              <span class="zname">Bottom</span>
              <span class="big-value">{zones.bottom.max}%</span>
            </div>
            <Slider
              value={zones.bottom.max}
              label="Bottom brightness"
              disabled={wave}
              onchange={(value) => setZoneMax("bottom", value)}
            />
          </div>
          {#if wave}
            <p class="hintline">
              The mic is running its own wave. Brightness is not sent.
            </p>
            <button
              type="button"
              class="secondary inline"
              onclick={useCastlight}
            >
              Use Castlight lighting
            </button>
          {/if}
        {/if}
      </section>
    {:else}
      <section class="card">
        <div class="row">
          <span class="link-label">Effect for</span>
          {#if mode === "linked"}
            <span class="both-label">Both zones</span>
          {:else}
            <div class="seg compact" role="group" aria-label="Effect zone">
              {#each ZONES as zone (zone.key)}
                <button
                  type="button"
                  class:on={selectedZone === zone.key}
                  aria-pressed={selectedZone === zone.key}
                  onclick={() => (selectedZone = zone.key)}
                >
                  {zone.label}
                </button>
              {/each}
            </div>
          {/if}
        </div>

        <div class="effects" role="group" aria-label="{scopeLabel} effect">
          {#each EFFECTS as option (option.id)}
            <button
              type="button"
              class="chip"
              class:on={!wave && activeEffect.effect === option.id}
              aria-pressed={!wave && activeEffect.effect === option.id}
              onclick={() => chooseEffect(option.id)}
            >
              <svg
                class="glyph"
                viewBox="0 0 16 16"
                width="16"
                height="16"
                fill="none"
                stroke="currentColor"
                stroke-width="1.5"
                stroke-linecap="round"
                stroke-linejoin="round"
                aria-hidden="true"
              >
                <path d={option.glyph} />
              </svg>
              <span>{option.label}</span>
            </button>
          {/each}
        </div>

        <div class="divider"></div>

        <button
          type="button"
          class="chip wide wave-chip"
          class:on={wave}
          aria-pressed={wave}
          onclick={chooseWave}
        >
          <svg
            class="glyph"
            viewBox="0 0 16 16"
            width="16"
            height="16"
            fill="none"
            stroke="currentColor"
            stroke-width="1.5"
            stroke-linecap="round"
            stroke-linejoin="round"
            aria-hidden="true"
          >
            <path d={WAVE_GLYPH} />
          </svg>
          <span>Mic's own wave</span>
        </button>
      </section>

      <section class="card">
        <div class="row">
          <span class="link-label">Same effect on both zones</span>
          <Toggle
            checked={mode === "linked"}
            label="Same effect on both zones"
            ontoggle={toggleLinked}
          />
        </div>
        {#if mode === "linked"}
          <div class="phase-row">
            <span class="phase-label">Phase</span>
            <div class="seg compact" role="group" aria-label="Zone phase">
              <button
                type="button"
                class:on={phase === "sync"}
                aria-pressed={phase === "sync"}
                onclick={() => setPhase("sync")}
              >
                In sync
              </button>
              <button
                type="button"
                class:on={phase === "alternate"}
                aria-pressed={phase === "alternate"}
                onclick={() => setPhase("alternate")}
              >
                Alternate
              </button>
              <button
                type="button"
                class:on={phase === "travel"}
                aria-pressed={phase === "travel"}
                onclick={() => setPhase("travel")}
              >
                Travel
              </button>
            </div>
          </div>
        {/if}
      </section>

      {#if wave}
        <p class="hintline">Mic's own wave. Castlight sends nothing.</p>
      {:else if activeEffect.effect === "solid"}
        <p class="hintline">Solid has brightness only.</p>
      {:else}
        <section class="card">
          <div class="dual">
            <div class="dual-col">
              <div class="dual-head">
                <span>Low</span>
                <span class="value">{activeEffect.min}%</span>
              </div>
              <Slider
                value={activeEffect.min}
                label="{scopeLabel} low brightness"
                onchange={setLow}
              />
            </div>
            <div class="dual-col">
              <div class="dual-head">
                <span>Speed</span>
                <span class="hint">Slow … Fast</span>
              </div>
              <Slider
                value={activeEffect.speed}
                label="{scopeLabel} speed"
                onchange={setSpeed}
              />
            </div>
          </div>
        </section>
      {/if}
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
    /* Laid out at the designed 420x560 and never stretched beyond it: a larger
       viewport (maximized, snapped, devtools) only adds background around it. */
    width: 100%;
    max-width: 420px;
    height: 100%;
    max-height: 560px;
    margin: auto;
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

  .banner-dismiss {
    display: inline-flex;
    flex: none;
    align-items: center;
    justify-content: center;
    width: 22px;
    height: 22px;
    padding: 0;
    border: 0;
    border-radius: var(--cl-radius-sm);
    background: transparent;
    color: var(--cl-text-faint);
    cursor: pointer;
  }

  .banner-dismiss:hover {
    background: var(--cl-raised);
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
    user-select: text;
    -webkit-user-select: text;
    overscroll-behavior: contain;
    scrollbar-width: thin;
    scrollbar-color: var(--cl-line-strong) transparent;
  }

  .note-para {
    margin: 0;
    overflow-wrap: anywhere;
  }

  .note-para + .note-para,
  .note-para + .note-list,
  .note-list + .note-para,
  .note-list + .note-list {
    margin-top: var(--cl-space-2);
  }

  .note-list {
    margin: 0;
    padding-left: 1.1em;
    list-style: disc;
  }

  .note-list li::marker {
    color: var(--cl-text-faint);
  }

  .note-bold {
    color: var(--cl-text);
    font-weight: var(--cl-weight-medium);
  }

  .note-code {
    padding: 0 3px;
    border-radius: 3px;
    background: var(--cl-raised);
    color: var(--cl-text);
    font-family: var(--cl-font-mono);
    font-size: 0.95em;
  }

  .note-link {
    padding: 0;
    border: 0;
    background: none;
    color: var(--cl-accent);
    font: inherit;
    cursor: pointer;
    text-decoration: underline;
    text-decoration-color: var(--cl-line-strong);
    text-underline-offset: 2px;
  }

  .note-link:hover {
    color: var(--cl-text);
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

  /* ---------- tabs, preview and effect controls ---------- */

  /* Brightness gets the larger preview; effects keeps it compact so the
     picker and its sliders fit without the layout jumping around. */
  .preview {
    display: flex;
    flex: 1 1 auto;
    min-height: 96px;
  }

  .preview.is-compact {
    flex: 0 0 104px;
    min-height: 104px;
  }

  .tabs {
    display: flex;
    flex: none;
    gap: 2px;
    padding: 2px;
    background: var(--cl-bg);
    border: 1px solid var(--cl-line);
    border-radius: var(--cl-radius-pill);
  }

  .tabs button {
    flex: 1;
    height: 26px;
    padding: 0 var(--cl-space-2);
    border: 0;
    border-radius: var(--cl-radius-pill);
    background: transparent;
    color: var(--cl-text-muted);
    font-size: var(--cl-text-xs);
    line-height: 1;
    cursor: pointer;
    transition: color var(--cl-dur-fast) var(--cl-ease);
  }

  .tabs button:hover {
    color: var(--cl-text);
  }

  .tabs button.on {
    background: var(--cl-raised);
    color: var(--cl-text);
    box-shadow: var(--cl-glow-sm);
  }

  .controls {
    display: flex;
    flex: 0 1 auto;
    flex-direction: column;
    gap: var(--cl-space-2);
    min-height: 0;
    padding: 2px;
    overflow-y: auto;
    overscroll-behavior: contain;
    scrollbar-width: thin;
    scrollbar-color: var(--cl-line-strong) transparent;
  }

  .card {
    display: flex;
    flex: none;
    flex-direction: column;
    gap: var(--cl-space-2);
    padding: var(--cl-space-3);
    background: var(--cl-surface);
    border: 1px solid var(--cl-line);
    border-radius: var(--cl-radius-lg);
    box-shadow: var(--cl-shadow);
  }

  .row {
    display: flex;
    align-items: center;
    gap: var(--cl-space-2);
    min-width: 0;
  }

  .divider {
    flex: none;
    height: 1px;
    background: var(--cl-line);
  }

  .seg {
    display: flex;
    flex: none;
    gap: 2px;
    padding: 2px;
    background: var(--cl-bg);
    border: 1px solid var(--cl-line);
    border-radius: var(--cl-radius-pill);
  }

  .seg button {
    flex: 1;
    height: 28px;
    padding: 0 var(--cl-space-2);
    border: 0;
    border-radius: var(--cl-radius-pill);
    background: transparent;
    color: var(--cl-text-muted);
    font-size: var(--cl-text-xs);
    line-height: 1;
    white-space: nowrap;
    cursor: pointer;
    /* Selection is not animated: it must land on the clicked segment at once. */
    transition: color var(--cl-dur-fast) var(--cl-ease);
  }

  .seg button:hover {
    color: var(--cl-text);
  }

  .seg button.on {
    background: var(--cl-raised);
    color: var(--cl-text);
    box-shadow: var(--cl-glow-sm);
  }

  .seg.compact {
    flex: none;
  }

  .seg.compact button {
    flex: none;
    height: 24px;
    padding: 0 10px;
  }

  .tabs button:focus-visible,
  .seg button:focus-visible,
  .chip:focus-visible {
    outline: 2px solid var(--cl-line-strong);
    outline-offset: 2px;
  }

  /* A mouse click leaves focus behind; only keyboard focus may draw a ring. */
  .tabs button:focus:not(:focus-visible),
  .seg button:focus:not(:focus-visible),
  .chip:focus:not(:focus-visible) {
    outline: none;
  }

  .zname {
    flex: none;
    font-size: var(--cl-text-sm);
    font-weight: var(--cl-weight-medium);
    line-height: 1.2;
  }

  .link-label {
    flex: 1;
    min-width: 0;
    font-size: 12px;
    line-height: 1.3;
    color: var(--cl-text-muted);
  }

  .both-label {
    margin-left: auto;
    font-size: var(--cl-text-xs);
    color: var(--cl-text-faint);
  }

  .phase-row {
    display: flex;
    align-items: center;
    gap: var(--cl-space-2);
    min-width: 0;
  }

  .phase-label {
    flex: none;
    font-size: var(--cl-text-xs);
    color: var(--cl-text-faint);
  }

  .phase-row .seg {
    margin-left: auto;
  }

  .hintline {
    margin: 0;
    font-size: var(--cl-text-xs);
    line-height: 1.45;
    color: var(--cl-text-faint);
  }

  .big-value {
    font-size: var(--cl-text-lg);
    font-weight: var(--cl-weight-medium);
    color: var(--cl-text);
    font-variant-numeric: tabular-nums;
  }

  .effects {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: 6px;
  }

  .chip {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 1px;
    min-width: 0;
    min-height: 40px;
    padding: 3px 2px;
    background: var(--cl-bg);
    border: 1px solid var(--cl-line);
    border-radius: var(--cl-radius-sm);
    color: var(--cl-text-muted);
    font-size: var(--cl-text-xs);
    line-height: 1.1;
    cursor: pointer;
    /* Only the press and text colour ease; the selected border, fill and glow
       switch immediately, so the old chip never looks selected. */
    transition:
      color var(--cl-dur-fast) var(--cl-ease),
      transform var(--cl-dur-fast) var(--cl-ease);
  }

  .chip span {
    max-width: 100%;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }

  .chip:hover {
    background: var(--cl-raised);
    color: var(--cl-text);
  }

  .chip.on {
    background: var(--cl-raised);
    border-color: var(--cl-accent);
    color: var(--cl-text);
    box-shadow: var(--cl-glow-sm);
  }

  .chip.on .glyph {
    color: var(--cl-accent);
  }

  .chip:active {
    transform: scale(0.97);
  }

  .chip.wide {
    flex-direction: row;
    justify-content: flex-start;
    gap: 7px;
    width: 100%;
    min-height: 30px;
    padding: 0 10px;
  }

  .wave-chip {
    color: var(--cl-text-faint);
  }

  .glyph {
    flex: none;
    width: 16px;
    height: 16px;
  }

  .control {
    display: flex;
    flex-direction: column;
    gap: 1px;
    min-width: 0;
  }

  .control-head,
  .dual-head {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: var(--cl-space-2);
    min-width: 0;
    color: var(--cl-text-muted);
    font-size: var(--cl-text-xs);
    line-height: 1.2;
  }

  .value {
    color: var(--cl-text);
    font-variant-numeric: tabular-nums;
  }

  .hint {
    color: var(--cl-text-faint);
  }

  .dual {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: var(--cl-space-3);
  }

  .dual-col {
    display: flex;
    flex-direction: column;
    gap: 1px;
    min-width: 0;
  }

  .dual-head {
    color: var(--cl-text-faint);
  }

  .secondary.inline {
    align-self: flex-start;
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

    .progress span,
    .tabs button,
    .seg button,
    .chip {
      transition: none;
    }
  }
</style>
