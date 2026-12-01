<script lang="ts">
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";

  type Mode = "install" | "update" | "uninstall";
  type Phase = "loading" | "idle" | "working" | "done" | "error";

  interface Info {
    mode: Mode;
    version: string;
    installed_version: string | null;
    payload_size: number;
    dev_build: boolean;
    app_running: boolean;
  }

  interface Progress {
    step: string;
    percent: number;
  }

  let info = $state<Info | null>(null);
  let phase = $state<Phase>("loading");
  let progress = $state(0);
  let step = $state("");
  let error = $state("");
  let removeSettings = $state(false);

  const isUninstall = $derived(info?.mode === "uninstall");
  const isUpdate = $derived(info?.mode === "update");
  const title = $derived(
    isUninstall ? "Uninstall Castlight" : isUpdate ? "Update Castlight" : "Install Castlight",
  );

  onMount(() => {
    let cancelled = false;
    let unlisten: (() => void) | undefined;

    (async () => {
      unlisten = await listen<Progress>("progress", (event) => {
        progress = event.payload.percent;
        step = event.payload.step;
      });
      try {
        const result = await invoke<Info>("get_info");
        if (!cancelled) {
          info = result;
          phase = "idle";
        }
      } catch (e) {
        if (!cancelled) {
          error = String(e);
          phase = "error";
        }
      }
    })();

    return () => {
      cancelled = true;
      unlisten?.();
    };
  });

  async function run(action: () => Promise<unknown>) {
    error = "";
    progress = 0;
    step = "";
    phase = "working";
    try {
      await action();
      progress = 100;
      phase = "done";
    } catch (e) {
      error = String(e);
      phase = "error";
    }
  }

  function install() {
    void run(() =>
      invoke("install", {
        opts: { start_with_windows: true, desktop_shortcut: true },
      }),
    );
  }

  function uninstall() {
    void run(() => invoke("uninstall", { remove_settings: removeSettings }));
  }

  function launch() {
    error = "";
    invoke("launch_app").catch((e) => {
      error = String(e);
    });
  }

  function close() {
    void invoke("quit");
  }
</script>

<main class="window">
  <header class="titlebar" data-tauri-drag-region>
    <div class="brand" data-tauri-drag-region>
      <span class="dot"></span>
      Castlight Setup
    </div>
    <button class="close" onclick={close} aria-label="Close">✕</button>
  </header>

  <div class="content">
    {#if phase === "loading"}
      <p class="muted">Loading…</p>
    {:else if !info}
      <p class="error">{error}</p>
      <div class="actions">
        <button class="ghost" onclick={close}>Close</button>
      </div>
    {:else}
      <h1>{title}</h1>
      <p class="version">
        Version {info.version}
        {#if info.installed_version}
          <span class="muted">· installed {info.installed_version}</span>
        {/if}
      </p>

      {#if isUninstall}
        <p class="lede">This removes Castlight, its shortcuts and its startup entry.</p>
        <label class="check">
          <input
            type="checkbox"
            bind:checked={removeSettings}
            disabled={phase === "working"}
          />
          Also remove my settings
        </label>
      {:else}
        <p class="lede">Castlight controls the lights on your HyperX QuadCast 2.</p>
        {#if info.dev_build}
          <p class="warn">
            Development build — no application payload was embedded, so Install is disabled.
          </p>
        {/if}
      {/if}

      {#if phase === "working" || phase === "done"}
        <div
          class="progress"
          role="progressbar"
          aria-label="Progress"
          aria-valuenow={progress}
          aria-valuemin="0"
          aria-valuemax="100"
        >
          <div class="progress-fill" style:width={`${progress}%`}></div>
        </div>
        <p class="step">{phase === "done" ? "Finished." : step}</p>
      {/if}

      {#if error}
        <p class="error">{error}</p>
      {/if}

      <div class="actions">
        {#if isUninstall}
          {#if phase === "done"}
            <button class="primary" onclick={close}>Close</button>
          {:else}
            <button class="primary" onclick={uninstall} disabled={phase === "working"}>
              {phase === "error" ? "Retry" : "Uninstall"}
            </button>
            <button class="ghost" onclick={close} disabled={phase === "working"}>
              Cancel
            </button>
          {/if}
        {:else}
          {#if phase === "done"}
            <button class="primary" onclick={launch}>Launch Castlight</button>
            <button class="ghost" onclick={close}>Close</button>
          {:else}
            <button
              class="primary"
              onclick={install}
              disabled={phase === "working" || info.dev_build}
            >
              {phase === "error" ? "Retry" : isUpdate ? "Update" : "Install"}
            </button>
            <button class="ghost" onclick={close} disabled={phase === "working"}>
              Cancel
            </button>
          {/if}
        {/if}
      </div>
    {/if}
  </div>
</main>

<style>
  .window {
    display: flex;
    flex-direction: column;
    height: 100%;
    background: var(--cl-bg);
    border: 1px solid var(--cl-line);
    border-radius: 12px;
    overflow: hidden;
  }

  .titlebar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    height: 44px;
    padding: 0 10px 0 20px;
    flex: none;
  }

  .brand {
    display: flex;
    align-items: center;
    gap: var(--cl-space-2);
    color: var(--cl-text-muted);
    font-size: var(--cl-text-sm);
    letter-spacing: 0.02em;
  }

  .dot {
    width: 8px;
    height: 8px;
    border-radius: var(--cl-radius-pill);
    background: var(--cl-gradient);
    box-shadow: var(--cl-glow-sm);
  }

  .close {
    width: 28px;
    height: 28px;
    border: 0;
    border-radius: var(--cl-radius-sm);
    background: transparent;
    color: var(--cl-text-muted);
    cursor: pointer;
    transition: background var(--cl-dur-fast) var(--cl-ease), color var(--cl-dur-fast) var(--cl-ease);
  }

  .close:hover {
    background: var(--cl-raised);
    color: var(--cl-text);
  }

  .content {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: var(--cl-space-3);
    padding: var(--cl-space-5) var(--cl-space-6) var(--cl-space-5);
  }

  h1 {
    font-family: var(--cl-font-display);
    font-size: var(--cl-text-xl);
    font-weight: var(--cl-weight-bold);
    letter-spacing: -0.01em;
  }

  .version {
    color: var(--cl-text-muted);
    font-size: var(--cl-text-sm);
  }

  .muted {
    color: var(--cl-text-faint);
  }

  .lede {
    max-width: 40ch;
    color: var(--cl-text-muted);
  }

  .warn {
    color: var(--cl-warn);
    font-size: var(--cl-text-sm);
  }

  .error {
    color: var(--cl-error);
    font-size: var(--cl-text-sm);
    overflow-wrap: anywhere;
  }

  .check {
    display: flex;
    align-items: center;
    gap: var(--cl-space-2);
    color: var(--cl-text);
    font-size: var(--cl-text-sm);
    cursor: pointer;
  }

  .check input {
    width: 15px;
    height: 15px;
    accent-color: var(--cl-accent);
  }

  .progress {
    height: 6px;
    margin-top: var(--cl-space-3);
    border-radius: var(--cl-radius-pill);
    background: var(--cl-line);
    overflow: hidden;
  }

  .progress-fill {
    height: 100%;
    border-radius: inherit;
    background: var(--cl-gradient-h);
    box-shadow: var(--cl-glow-sm);
    transition: width var(--cl-dur-base) var(--cl-ease);
  }

  .step {
    color: var(--cl-text-muted);
    font-size: var(--cl-text-sm);
  }

  .actions {
    display: flex;
    gap: var(--cl-space-2);
    margin-top: auto;
  }

  button.primary,
  button.ghost {
    height: 36px;
    padding: 0 var(--cl-space-4);
    border-radius: var(--cl-radius-md);
    cursor: pointer;
    transition:
      background var(--cl-dur-fast) var(--cl-ease),
      border-color var(--cl-dur-fast) var(--cl-ease),
      opacity var(--cl-dur-fast) var(--cl-ease);
  }

  button.primary {
    border: 0;
    background: var(--cl-gradient);
    color: var(--cl-accent-text);
    font-weight: var(--cl-weight-bold);
    box-shadow: var(--cl-glow-sm);
  }

  button.primary:hover:not(:disabled) {
    box-shadow: var(--cl-glow-md);
  }

  button.ghost {
    border: 1px solid var(--cl-line);
    background: transparent;
    color: var(--cl-text-muted);
  }

  button.ghost:hover:not(:disabled) {
    background: var(--cl-raised);
    border-color: var(--cl-line-strong);
    color: var(--cl-text);
  }

  button:disabled {
    cursor: default;
    opacity: 0.45;
    box-shadow: none;
  }
</style>
