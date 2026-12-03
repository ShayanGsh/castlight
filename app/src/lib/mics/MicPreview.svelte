<script lang="ts">
  import QuadCast2 from "./QuadCast2.svelte";

  type Finish = "black" | "frost";
  type Mode = "custom" | "idle";

  interface Props {
    /** Stable model id from the backend, e.g. `quadcast2`. */
    model: string | null;
    /** Display name for a model whose drawing does not exist yet. */
    modelName?: string | null;
    top?: number;
    bottom?: number;
    mode?: Mode;
    finish?: Finish;
  }

  let {
    model,
    modelName = null,
    top = 0,
    bottom = 0,
    mode = "custom",
    finish = "black",
  }: Props = $props();

  let known = $derived(model === "quadcast2");

  const clamp = (value: number) => Math.min(100, Math.max(0, value));
  /** A faint wash inside the tile; strongest at 100%, gone at 0%. */
  let topWash = $derived((clamp(top) / 100) * 0.14);
  let bottomWash = $derived((clamp(bottom) / 100) * 0.14);
</script>

<div class="hero">
  <span class="wash top" style="opacity: {topWash}" aria-hidden="true"></span>
  <span class="wash bottom" style="opacity: {bottomWash}" aria-hidden="true"></span>

  {#if known}
    <div class="stage">
      <QuadCast2 {top} {bottom} {mode} {finish} />
    </div>
  {:else}
    <div class="stage is-unknown">
      <QuadCast2
        top={0}
        bottom={0}
        mode="custom"
        {finish}
        label={modelName ? `${modelName} microphone` : "No microphone connected"}
      />
    </div>
    <p class="note">{modelName ?? "No mic connected"}</p>
  {/if}
</div>

<style>
  .hero {
    position: relative;
    display: flex;
    flex: 1 1 auto;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    min-height: 0;
    overflow: hidden;
    background: var(--cl-surface);
    border: 1px solid var(--cl-line);
    border-radius: var(--cl-radius-xl);
  }

  /* The tile picks up the light of its zones without drawing attention. */
  .wash {
    position: absolute;
    left: 50%;
    width: 62%;
    height: 38%;
    margin-left: -31%;
    border-radius: var(--cl-radius-pill);
    background: var(--cl-glow-2);
    filter: blur(34px);
    pointer-events: none;
    /* Levels arrive every frame; easing this would drift behind the mic.
       No permanent will-change: the blur already has its own layer, and
       promoting it forever only costs memory. */
  }

  .wash.top {
    top: 0;
  }

  .wash.bottom {
    bottom: 0;
  }

  .stage {
    position: absolute;
    inset: var(--cl-space-3);
    display: flex;
    align-items: center;
    justify-content: center;
  }

  /* Fill the stage and letterbox, so the drawing never crops or pushes layout. */
  .stage :global(svg) {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
  }

  /* An unknown model keeps the familiar outline, just dark and quiet. */
  .is-unknown {
    inset: var(--cl-space-3) var(--cl-space-3) calc(var(--cl-space-3) + 20px);
    opacity: 0.4;
  }

  .note {
    position: absolute;
    bottom: var(--cl-space-3);
    left: 0;
    right: 0;
    z-index: 1;
    margin: 0;
    color: var(--cl-text-faint);
    font-size: var(--cl-text-xs);
    line-height: 1;
    text-align: center;
    pointer-events: none;
  }
</style>
