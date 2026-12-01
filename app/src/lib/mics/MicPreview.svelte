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
</script>

<div class="mic-preview">
  {#if known}
    <div class="mic-stage">
      <QuadCast2 {top} {bottom} {mode} {finish} />
    </div>
  {:else}
    <div class="mic-stage mic-unknown">
      <QuadCast2 top={0} bottom={0} mode="custom" {finish} />
    </div>
    <p class="mic-note">{modelName ?? "No mic connected"}</p>
  {/if}
</div>

<style>
  .mic-preview {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--cl-space-2, 8px);
    height: 100%;
    width: 100%;
  }

  .mic-stage {
    position: relative;
    display: flex;
    flex: 1 1 auto;
    align-items: center;
    justify-content: center;
    min-height: 0;
    width: 100%;
  }

  /* Fill the stage and letterbox, so the drawing never crops or pushes layout. */
  .mic-stage :global(svg) {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
  }

  /* An unknown model keeps the familiar outline, just dark and quiet. */
  .mic-unknown {
    opacity: 0.4;
  }

  .mic-note {
    flex: none;
    margin: 0;
    color: var(--cl-text-faint, #646b78);
    font-size: var(--cl-text-xs, 11px);
    line-height: 1;
  }
</style>
