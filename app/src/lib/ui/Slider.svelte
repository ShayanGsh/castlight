<script lang="ts">
  interface Props {
    /** Current level, 0–100. */
    value: number;
    /** Accessible name, e.g. "Top brightness". */
    label: string;
    /** Called on every change, including arrow-key steps. */
    onchange: (value: number) => void;
    /** Dim the control for a zone that is switched off. */
    off?: boolean;
    /** Prevent interaction, e.g. while the mic runs its own wave. */
    disabled?: boolean;
  }

  let { value, label, onchange, off = false, disabled = false }: Props = $props();

  let level = $derived(Math.min(100, Math.max(0, value)) / 100);
</script>

<div class="slider" class:off={off || disabled} style="--v: {level}">
  <div class="track" aria-hidden="true"></div>
  <div class="track-fill" aria-hidden="true"></div>
  <input
    class="range"
    type="range"
    min="0"
    max="100"
    step="1"
    {value}
    aria-label={label}
    {disabled}
    oninput={(event) => onchange(Number(event.currentTarget.value))}
  />
  <div class="thumb" aria-hidden="true">
    <span class="thumb-glow"></span>
    <span class="thumb-dot"></span>
  </div>
</div>

<style>
  .slider {
    position: relative;
    display: flex;
    align-items: center;
    height: 28px;
    width: 100%;
    /* The thumb is 18 px wide; the travel is the rest of the track. */
    --thumb: 18px;
  }

  .track {
    position: absolute;
    top: 50%;
    left: 0;
    right: 0;
    height: 6px;
    transform: translateY(-50%);
    border-radius: var(--cl-radius-pill);
    background: var(--cl-line);
  }

  .track-fill {
    position: absolute;
    top: 50%;
    left: 0;
    width: calc(var(--v) * 100%);
    height: 6px;
    transform: translateY(-50%);
    border-radius: var(--cl-radius-pill);
    background: var(--cl-gradient-h);
    transition: background var(--cl-dur-base) var(--cl-ease);
  }

  .range {
    position: relative;
    z-index: 2;
    width: 100%;
    height: 28px;
    margin: 0;
    background: transparent;
    border: 0;
    padding: 0;
    -webkit-appearance: none;
    appearance: none;
    cursor: grab;
  }

  .range:active {
    cursor: grabbing;
  }

  .range:disabled {
    cursor: default;
  }

  .range::-webkit-slider-runnable-track {
    height: 6px;
    background: transparent;
  }

  .range::-webkit-slider-thumb {
    -webkit-appearance: none;
    width: var(--thumb);
    height: var(--thumb);
    margin-top: -6px;
    border: 0;
    border-radius: 50%;
    background: transparent;
  }

  .range::-moz-range-track {
    height: 6px;
    background: transparent;
  }

  .range::-moz-range-thumb {
    width: var(--thumb);
    height: var(--thumb);
    border: 0;
    border-radius: 50%;
    background: transparent;
  }

  .range:focus {
    outline: none;
  }

  /* Focus lives on the drawn thumb, since the native one is invisible. */
  .range:focus-visible ~ .thumb .thumb-dot {
    outline: 2px solid var(--cl-line-strong);
    outline-offset: 2px;
    box-shadow: var(--cl-glow-sm);
  }

  .thumb {
    position: absolute;
    top: 50%;
    left: calc(var(--v) * (100% - var(--thumb)));
    z-index: 3;
    width: var(--thumb);
    height: var(--thumb);
    transform: translateY(-50%);
    pointer-events: none;
  }

  .thumb-glow {
    position: absolute;
    inset: -9px;
    border-radius: 50%;
    background: var(--cl-glow-2);
    filter: blur(7px);
    opacity: calc(var(--v) * 0.85);
    transform: scale(calc(0.55 + var(--v) * 0.75));
    /* Keep the blur static and ease only opacity: animating the transform of a
       filtered layer makes Chromium raster it cheaply and re-raster on settle. */
    will-change: opacity;
    transition: opacity var(--cl-dur-glow) var(--cl-ease);
  }

  .thumb-dot {
    position: absolute;
    inset: 0;
    border-radius: 50%;
    background: var(--cl-text);
  }

  .off .track-fill {
    background: var(--cl-line);
  }

  .off .thumb-glow {
    opacity: 0;
  }

  .off .thumb-dot {
    background: var(--cl-text-faint);
  }
</style>
