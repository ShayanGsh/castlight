<script lang="ts">
  import type { Snippet } from "svelte";

  type Variant = "primary" | "secondary" | "calm";

  interface Props {
    variant?: Variant;
    disabled?: boolean;
    onclick?: (event: MouseEvent) => void;
    children: Snippet;
  }

  let { variant = "primary", disabled = false, onclick, children }: Props = $props();
</script>

<button type="button" class="btn {variant}" {disabled} {onclick}>
  {@render children()}
</button>

<style>
  .btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: var(--cl-space-2);
    min-width: 120px;
    height: 36px;
    padding: 0 var(--cl-space-4);
    border: 1px solid transparent;
    border-radius: var(--cl-radius-md);
    font-family: var(--cl-font);
    font-size: var(--cl-text-sm);
    font-weight: var(--cl-weight-medium);
    line-height: 1;
    cursor: pointer;
    -webkit-tap-highlight-color: transparent;
    transition:
      transform var(--cl-dur-fast) var(--cl-ease),
      box-shadow var(--cl-dur-fast) var(--cl-ease),
      background-color var(--cl-dur-fast) var(--cl-ease),
      border-color var(--cl-dur-fast) var(--cl-ease),
      opacity var(--cl-dur-fast) var(--cl-ease);
  }

  .btn:active:not(:disabled) {
    transform: scale(0.97);
  }

  .btn:focus-visible {
    outline: 2px solid var(--cl-line-strong);
    outline-offset: 2px;
  }

  .btn:disabled {
    opacity: 0.45;
    cursor: default;
    box-shadow: none;
  }

  .primary {
    background: var(--cl-gradient);
    color: var(--cl-accent-text);
    font-weight: var(--cl-weight-bold);
    box-shadow: var(--cl-glow-sm);
  }

  .primary:hover:not(:disabled) {
    box-shadow: var(--cl-glow-md);
  }

  .secondary {
    background: transparent;
    color: var(--cl-text);
    border-color: var(--cl-line);
  }

  .secondary:hover:not(:disabled) {
    background: var(--cl-raised);
    border-color: var(--cl-line-strong);
  }

  /* Uninstall is real but not the loudest thing on its screen. */
  .calm {
    background: var(--cl-raised);
    color: var(--cl-text);
    border-color: var(--cl-line-strong);
    font-weight: var(--cl-weight-bold);
  }

  .calm:hover:not(:disabled) {
    background: var(--cl-line);
    border-color: var(--cl-text-faint);
  }
</style>
