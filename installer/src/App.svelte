<script lang="ts">
  import { onMount } from "svelte";
  import { fly } from "svelte/transition";

  import * as api from "./lib/api";
  import AppIcon from "./lib/AppIcon.svelte";
  import Button from "./lib/Button.svelte";
  import Toggle from "./lib/Toggle.svelte";
  import { ease, reducedMotion, tokenMs } from "./lib/motion";

  type View =
    | "loading"
    | "welcome"
    | "installing"
    | "installing-uninstall"
    | "done"
    | "removed"
    | "error"
    | "confirm-uninstall";

  let info = $state<api.Info | null>(null);
  let view = $state<View>("loading");
  let progress = $state(0);
  let shown = $state(0);
  let step = $state("");
  let errorMessage = $state("");

  let optionsOpen = $state(false);
  let startWithWindows = $state(true);
  let desktopShortcut = $state(false);
  let removeSettings = $state(false);

  const isWorking = $derived(view === "installing" || view === "installing-uninstall");
  const kind = $derived(info?.install_kind ?? "fresh");
  const isDowngrade = $derived(info !== null && kind === "downgrade");
  const wasUpdate = $derived(kind === "update");

  const title = $derived.by(() => {
    if (!info) return "";
    if (info.dev_build) return "Developer build: nothing to install";
    switch (info.install_kind) {
      case "fresh":
        return "Install Castlight";
      case "reinstall":
        return "Reinstall Castlight";
      case "downgrade":
        return "A newer version is installed";
      default:
        return "Update Castlight";
    }
  });

  const primaryLabel = $derived.by(() => {
    switch (kind) {
      case "fresh":
        return "Install";
      case "reinstall":
        return "Reinstall";
      default:
        return "Update";
    }
  });

  const versionLine = $derived.by(() => {
    if (!info) return "";
    if (info.dev_build) return "This setup was built without an application payload.";
    switch (info.install_kind) {
      case "fresh":
        return `Version ${info.version}`;
      case "reinstall":
        return `Version ${info.version} is already installed`;
      case "downgrade":
        return `Castlight ${info.installed_version} is installed. This setup has ${info.version}.`;
      default:
        return `${info.installed_version} → ${info.version}`;
    }
  });

  const stepText = $derived(step ? friendlyStep(step) : "Preparing files");
  const percent = $derived(Math.round(shown));

  const STEP_TEXT: Record<string, string> = {
    "Closing Castlight": "Closing Castlight",
    "Removing the old version": "Removing the old version",
    "Writing Castlight": "Copying files",
    "Writing the uninstaller": "Creating the uninstaller",
    "Updating shortcuts": "Creating shortcuts",
    "Updating the registry": "Registering Castlight",
    "Updating startup": "Updating startup",
    "Removing files": "Removing files",
    "Removing settings": "Removing settings",
    "Cleaning up": "Cleaning up",
    Done: "Finishing up",
  };

  function friendlyStep(value: string): string {
    return STEP_TEXT[value] ?? value;
  }

  /** Keep only the first line of a command error: never a stack trace. */
  function shortError(error: unknown): string {
    const raw =
      error instanceof Error
        ? error.message
        : typeof error === "string"
          ? error
          : String(error);
    const line = raw.split(/\r?\n/)[0].replace(/^Error:\s*/i, "").trim();
    if (!line) return "The setup could not finish.";
    return line.length > 180 ? `${line.slice(0, 177)}…` : line;
  }

  function pause(ms: number): Promise<void> {
    return new Promise((resolve) => window.setTimeout(resolve, ms));
  }

  async function load() {
    try {
      info = await api.getInfo();
      // An update or reinstall must show the choices that are in effect now;
      // a fresh install keeps the defaults above.
      if (info.installed_version) {
        startWithWindows = info.start_with_windows;
        desktopShortcut = info.desktop_shortcut;
      }
      view = info.mode === "uninstall" ? "confirm-uninstall" : "welcome";

      const auto = await api.autoRun();
      if (!auto || info.dev_build) return;
      await pause(200);
      if (auto === "install") void startInstall();
      else void startUninstall();
    } catch (error) {
      info = null;
      errorMessage = shortError(error);
      view = "error";
    }
  }

  onMount(() => {
    let unlisten: (() => void) | undefined;
    let disposed = false;

    void (async () => {
      try {
        unlisten = await api.subscribeProgress((event) => {
          progress = event.percent;
          step = event.step;
        });
      } catch {
        // The install commands still work; only live progress is missing.
      }
      if (disposed) return;
      await load();
    })();

    return () => {
      disposed = true;
      unlisten?.();
    };
  });

  // The icon fill and the thin line ease toward each event instead of
  // jumping from 5% to 30%.
  $effect(() => {
    const target = Math.max(0, Math.min(100, progress));
    if (reducedMotion()) {
      shown = target;
      return;
    }

    let frame = 0;
    let last = performance.now();
    const tick = (now: number) => {
      const delta = Math.min(64, now - last);
      last = now;
      const difference = target - shown;
      if (Math.abs(difference) < 0.15) {
        shown = target;
        return;
      }
      shown += difference * (1 - Math.exp(-delta / 85));
      frame = requestAnimationFrame(tick);
    };
    frame = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(frame);
  });

  function resetProgress() {
    progress = 0;
    shown = 0;
    step = "";
  }

  async function startInstall() {
    if (!info || info.dev_build || view === "installing") return;
    errorMessage = "";
    resetProgress();
    optionsOpen = false;
    view = "installing";
    try {
      await api.install({
        start_with_windows: startWithWindows,
        desktop_shortcut: desktopShortcut,
      });
      progress = 100;
      step = "Done";
      view = "done";
    } catch (error) {
      errorMessage = shortError(error);
      view = "error";
    }
  }

  async function startUninstall() {
    if (!info || info.mode !== "uninstall" || view === "installing-uninstall") return;
    errorMessage = "";
    resetProgress();
    view = "installing-uninstall";
    try {
      await api.uninstall(removeSettings);
      progress = 100;
      step = "Done";
      view = "removed";
    } catch (error) {
      errorMessage = shortError(error);
      view = "error";
    }
  }

  function retry() {
    errorMessage = "";
    resetProgress();
    if (!info) {
      view = "loading";
      void load();
      return;
    }
    view = info.mode === "uninstall" ? "confirm-uninstall" : "welcome";
  }

  async function launch() {
    try {
      await api.launchApp();
    } catch (error) {
      errorMessage = shortError(error);
      view = "error";
    }
  }

  function close() {
    if (isWorking) return;
    void api.quit();
  }

  const enter = () => ({ y: 8, duration: tokenMs("--cl-dur-slow"), easing: ease });
  const exit = () => ({ y: -8, duration: tokenMs("--cl-dur-slow"), easing: ease });
</script>

<main class="window">
  <header class="titlebar" data-tauri-drag-region>
    <div class="brand" data-tauri-drag-region>
      <AppIcon size={18} level={1} />
      <span>Castlight Setup</span>
    </div>
    <button
      class="close"
      type="button"
      aria-label="Close"
      title="Close"
      disabled={isWorking}
      onclick={close}
    >
      <svg width="14" height="14" viewBox="0 0 20 20" fill="none" aria-hidden="true">
        <path
          d="m5 5 10 10M15 5 5 15"
          stroke="currentColor"
          stroke-width="1.75"
          stroke-linecap="round"
        />
      </svg>
    </button>
  </header>

  <div class="stage">
    {#if view === "loading"}
      <section class="screen" in:fly={enter()} out:fly={exit()}>
        <p class="muted">Loading…</p>
      </section>
    {:else if view === "welcome"}
      <section class="screen welcome" in:fly={enter()} out:fly={exit()}>
        <div class="hero-icon">
          <AppIcon size={84} level={0} idle />
        </div>
        <h1 class="hero">{title}</h1>
        <p class="sub">{versionLine}</p>
        {#if isDowngrade}
          <p class="note">Installing an older version can lose newer settings.</p>
        {/if}
        {#if info?.app_running && !info.dev_build}
          <p class="note">Castlight is running and will be restarted.</p>
        {/if}

        {#if isDowngrade}
          <div class="row downgrade-actions">
            <Button onclick={close}>Keep my version</Button>
            <Button variant="secondary" onclick={() => void startInstall()}>
              Install {info?.version} anyway
            </Button>
          </div>
        {:else}
          <div class="install-action">
            <Button disabled={info?.dev_build ?? true} onclick={() => void startInstall()}>
              {primaryLabel}
            </Button>
          </div>
        {/if}

        {#if !info?.dev_build && !isDowngrade}
          <button
            class="link-btn"
            type="button"
            aria-expanded={optionsOpen}
            aria-controls="setup-options"
            onclick={() => (optionsOpen = !optionsOpen)}
          >
            Options
            <svg width="12" height="12" viewBox="0 0 20 20" fill="none" aria-hidden="true">
              <path
                d="m5.5 8 4.5 4.5L14.5 8"
                stroke="currentColor"
                stroke-width="1.75"
                stroke-linecap="round"
                stroke-linejoin="round"
              />
            </svg>
          </button>

          <div
            class="options"
            class:open={optionsOpen}
            id="setup-options"
            aria-hidden={!optionsOpen}
            inert={!optionsOpen}
          >
            <div class="options-inner">
              <div class="opt-row">
                <span>Start with Windows</span>
                <Toggle
                  checked={startWithWindows}
                  label="Start with Windows"
                  ontoggle={() => (startWithWindows = !startWithWindows)}
                />
              </div>
              <div class="opt-row">
                <span>Desktop shortcut</span>
                <Toggle
                  checked={desktopShortcut}
                  label="Desktop shortcut"
                  ontoggle={() => (desktopShortcut = !desktopShortcut)}
                />
              </div>
            </div>
          </div>
        {/if}
      </section>
    {:else if isWorking}
      <section class="screen working" in:fly={enter()} out:fly={exit()}>
        <div class="hero-icon">
          <AppIcon
            size={84}
            level={view === "installing-uninstall" ? 1 - shown / 100 : shown / 100}
          />
        </div>
        <div class="progress-block">
          <div
            class="progress"
            role="progressbar"
            aria-label={view === "installing-uninstall" ? "Uninstall progress" : "Install progress"}
            aria-valuenow={percent}
            aria-valuemin="0"
            aria-valuemax="100"
          >
            <div class="progress-fill" style:width={`${shown}%`}></div>
          </div>
          <div class="progress-labels">
            <span>{stepText}</span>
            <span class="percent">{percent}%</span>
          </div>
        </div>
      </section>
    {:else if view === "done"}
      <section class="screen done" in:fly={enter()} out:fly={exit()}>
        <div class="hero-icon">
          <AppIcon size={88} level={1} bloom />
        </div>
        <h1 class="hero">{wasUpdate ? "Castlight is updated" : "Castlight is ready"}</h1>
        <p class="sub">Version {info?.version}</p>
        <div class="row">
          <Button onclick={() => void launch()}>Launch Castlight</Button>
          <Button variant="secondary" onclick={close}>Close</Button>
        </div>
      </section>
    {:else if view === "removed"}
      <section class="screen done" in:fly={enter()} out:fly={exit()}>
        <div class="hero-icon">
          <AppIcon size={84} level={0} />
        </div>
        <h1 class="hero">Castlight has been removed</h1>
        <div class="row">
          <Button onclick={close}>Close</Button>
        </div>
      </section>
    {:else if view === "confirm-uninstall"}
      <section class="screen confirm" in:fly={enter()} out:fly={exit()}>
        <div class="hero-icon">
          <AppIcon size={74} level={0} />
        </div>
        <h1 class="title">Uninstall Castlight?</h1>
        <div class="opt-row remove-row">
          <span>Also remove my settings</span>
          <Toggle
            checked={removeSettings}
            label="Also remove my settings"
            ontoggle={() => (removeSettings = !removeSettings)}
          />
        </div>
        <div class="row">
          <Button variant="calm" onclick={() => void startUninstall()}>Uninstall</Button>
          <Button variant="secondary" onclick={close}>Cancel</Button>
        </div>
      </section>
    {:else if view === "error"}
      <section class="screen" in:fly={enter()} out:fly={exit()}>
        <div class="error-card" role="alert">
          <h1 class="card-title">Something went wrong</h1>
          <p class="error-text">{errorMessage}</p>
          <div class="row">
            <Button onclick={retry}>Try again</Button>
            <Button variant="secondary" onclick={close}>Close</Button>
          </div>
        </div>
      </section>
    {/if}
  </div>
</main>

<style>
  .window {
    display: flex;
    flex-direction: column;
    height: 100%;
    overflow: hidden;
    background: var(--cl-bg);
  }

  /* ---------- title bar ---------- */

  .titlebar {
    display: flex;
    flex: none;
    align-items: center;
    justify-content: space-between;
    height: 40px;
    padding: 0 8px 0 16px;
  }

  .brand {
    display: flex;
    align-items: center;
    gap: var(--cl-space-2);
    color: var(--cl-text-muted);
    font-size: var(--cl-text-sm);
    letter-spacing: 0.01em;
  }

  .close {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 28px;
    height: 28px;
    padding: 0;
    border: 0;
    border-radius: var(--cl-radius-sm);
    background: transparent;
    color: var(--cl-text-muted);
    cursor: pointer;
    transition:
      background-color var(--cl-dur-fast) var(--cl-ease),
      color var(--cl-dur-fast) var(--cl-ease),
      opacity var(--cl-dur-fast) var(--cl-ease);
  }

  .close:hover:not(:disabled) {
    background: var(--cl-raised);
    color: var(--cl-text);
  }

  .close:focus-visible {
    outline: 2px solid var(--cl-line-strong);
    outline-offset: 2px;
  }

  .close:disabled {
    opacity: 0.35;
    cursor: default;
  }

  /* ---------- screens ---------- */

  .stage {
    position: relative;
    flex: 1;
    min-height: 0;
  }

  .screen {
    position: absolute;
    inset: 0;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    padding: 0 var(--cl-space-6);
    text-align: center;
  }

  .screen.welcome {
    justify-content: center;
    padding-bottom: 6px;
  }

  .hero-icon {
    display: flex;
    flex: none;
    justify-content: center;
  }

  .hero {
    font-family: var(--cl-font-display);
    font-size: var(--cl-text-2xl);
    font-weight: var(--cl-weight-bold);
    line-height: 1.1;
    letter-spacing: -0.01em;
    color: var(--cl-text);
    text-wrap: balance;
  }

  .title {
    font-family: var(--cl-font-display);
    font-size: var(--cl-text-xl);
    font-weight: var(--cl-weight-bold);
    line-height: 1.15;
    color: var(--cl-text);
  }

  .welcome .hero {
    margin-top: 8px;
    max-width: 420px;
  }

  .sub {
    margin-top: 5px;
    color: var(--cl-text-muted);
    font-size: var(--cl-text-sm);
  }

  .note {
    margin-top: 3px;
    color: var(--cl-text-faint);
    font-size: var(--cl-text-xs);
  }

  .install-action {
    margin-top: 14px;
  }

  .install-action :global(.btn) {
    min-width: 152px;
  }

  .link-btn {
    display: inline-flex;
    align-items: center;
    gap: var(--cl-space-1);
    margin-top: 2px;
    padding: var(--cl-space-1) var(--cl-space-2);
    border: 0;
    border-radius: var(--cl-radius-sm);
    background: none;
    font-family: var(--cl-font);
    font-size: var(--cl-text-xs);
    color: var(--cl-text-muted);
    cursor: pointer;
    transition:
      color var(--cl-dur-fast) var(--cl-ease),
      background-color var(--cl-dur-fast) var(--cl-ease);
  }

  .link-btn:hover {
    color: var(--cl-text);
    background: var(--cl-raised);
  }

  .link-btn:focus-visible {
    outline: 2px solid var(--cl-line-strong);
    outline-offset: 2px;
  }

  .link-btn svg {
    transition: transform var(--cl-dur-base) var(--cl-ease);
  }

  .link-btn[aria-expanded="true"] svg {
    transform: rotate(180deg);
  }

  .options {
    display: grid;
    grid-template-rows: 0fr;
    width: 288px;
    margin-top: 4px;
    opacity: 0;
    transition:
      grid-template-rows var(--cl-dur-slow) var(--cl-ease),
      opacity var(--cl-dur-slow) var(--cl-ease);
  }

  .options.open {
    grid-template-rows: 1fr;
    opacity: 1;
  }

  .options-inner {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-height: 0;
    overflow: hidden;
  }

  .opt-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--cl-space-4);
    padding: 0 var(--cl-space-1);
    font-size: var(--cl-text-sm);
    color: var(--cl-text-muted);
    text-align: left;
  }

  .options-inner .opt-row {
    height: 26px;
  }

  /* ---------- progress ---------- */

  .working .hero-icon {
    margin-bottom: 24px;
  }

  .progress-block {
    width: 240px;
  }

  .progress {
    height: 4px;
    overflow: hidden;
    border-radius: var(--cl-radius-pill);
    background: var(--cl-line);
  }

  .progress-fill {
    height: 100%;
    border-radius: inherit;
    background: var(--cl-gradient-h);
  }

  .progress-labels {
    display: flex;
    justify-content: space-between;
    gap: var(--cl-space-2);
    margin-top: var(--cl-space-2);
    font-size: var(--cl-text-xs);
    color: var(--cl-text-muted);
  }

  .percent {
    font-family: var(--cl-font-mono);
    font-variant-numeric: tabular-nums;
    color: var(--cl-text-faint);
  }

  /* ---------- done ---------- */

  .done .hero-icon {
    margin-bottom: 14px;
  }

  .row {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: var(--cl-space-2);
    margin-top: 18px;
  }

  /* The downgrade screen puts "keep" first and the actual install second. */
  .downgrade-actions {
    max-width: 420px;
    margin-top: 14px;
  }

  /* ---------- uninstall ---------- */

  .confirm .hero-icon {
    margin-bottom: 16px;
  }

  .remove-row {
    width: 288px;
    height: 40px;
    margin-top: 14px;
    padding: 0 var(--cl-space-3);
    border: 1px solid var(--cl-line);
    border-radius: var(--cl-radius-md);
    background: var(--cl-surface);
  }

  /* ---------- error ---------- */

  .error-card {
    display: flex;
    flex-direction: column;
    align-items: center;
    width: min(386px, 100%);
    padding: 22px;
    border: 1px solid var(--cl-line);
    border-radius: var(--cl-radius-lg);
    background: var(--cl-surface);
    box-shadow: var(--cl-shadow);
  }

  .card-title {
    font-family: var(--cl-font-display);
    font-size: var(--cl-text-lg);
    font-weight: var(--cl-weight-bold);
    color: var(--cl-text);
  }

  .error-text {
    max-width: 34ch;
    margin-top: var(--cl-space-2);
    color: var(--cl-text-muted);
    font-size: var(--cl-text-sm);
    line-height: 1.45;
    overflow-wrap: anywhere;
  }

  .error-card .row {
    margin-top: var(--cl-space-4);
  }

  .muted {
    color: var(--cl-text-muted);
    font-size: var(--cl-text-sm);
  }

  @media (prefers-reduced-motion: reduce) {
    .link-btn svg,
    .options {
      transition: none;
    }
  }
</style>
