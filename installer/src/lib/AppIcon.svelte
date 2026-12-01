<script lang="ts" module>
  // Two icons on one window must not share gradient/filter ids.
  let instances = 0;
</script>

<script lang="ts">
  interface Props {
    /** How lit the top band is, 0-1. */
    level?: number;
    /** Edge length in CSS pixels. */
    size?: number;
    /** Gentle breathing glow for the unlit welcome state. */
    idle?: boolean;
    /** One-shot bloom when the install finishes. */
    bloom?: boolean;
  }

  let { level = 0, size = 88, idle = false, bloom = false }: Props = $props();

  const uid = `castlight-icon-${++instances}`;

  /** The lit upper half of the capsule, from design/icon.svg. */
  const BAND = "M 362 462 L 362 362 A 150 150 0 0 1 662 362 L 662 462 Z";

  let lit = $derived(Math.min(1, Math.max(0, level)));
</script>

<div class="icon" class:idle class:bloom style:width={`${size}px`} style:height={`${size}px`}>
  <div class="halo" style:opacity={lit * 0.55}></div>

  <svg viewBox="0 0 1024 1024" role="img" aria-label="Castlight">
    <defs>
      <radialGradient id={`${uid}-bg`} cx="0.5" cy="0.38" r="0.85">
        <stop offset="0" style="stop-color: var(--cl-surface)" />
        <stop offset="1" style="stop-color: var(--cl-bg)" />
      </radialGradient>

      <linearGradient id={`${uid}-lit`} x1="0" y1="0" x2="0" y2="1">
        <stop offset="0" style="stop-color: var(--cl-glow-1)" />
        <stop offset="0.55" style="stop-color: var(--cl-glow-2)" />
        <stop offset="1" style="stop-color: var(--cl-glow-3)" />
      </linearGradient>

      <linearGradient id={`${uid}-dim`} x1="0" y1="0" x2="0" y2="1">
        <stop offset="0" style="stop-color: var(--cl-line)" />
        <stop offset="1" style="stop-color: var(--cl-raised)" />
      </linearGradient>

      <filter id={`${uid}-blur`} x="-60%" y="-60%" width="220%" height="220%">
        <feGaussianBlur stdDeviation="36" />
      </filter>
    </defs>

    <rect width="1024" height="1024" rx="220" fill={`url(#${uid}-bg)`} />

    {#if idle}
      <path class="breathe" d={BAND} fill={`url(#${uid}-lit)`} filter={`url(#${uid}-blur)`} />
    {/if}

    <!-- Soft warm halo from the lit half. -->
    <path
      d={BAND}
      fill={`url(#${uid}-lit)`}
      filter={`url(#${uid}-blur)`}
      style:opacity={lit * 0.55}
    />

    <!-- Mic stand: short stem plus base. -->
    <rect x="456" y="700" width="112" height="76" rx="32" fill="var(--cl-line)" />
    <rect x="372" y="760" width="280" height="64" rx="32" fill="var(--cl-line)" />

    <!-- Capsule: dark lower half. -->
    <rect x="362" y="212" width="300" height="500" rx="150" fill={`url(#${uid}-dim)`} />

    <!-- Capsule: lit upper band. -->
    <path d={BAND} fill={`url(#${uid}-lit)`} style:opacity={lit} />
  </svg>
</div>

<style>
  .icon {
    position: relative;
    flex: none;
    border: 1px solid var(--cl-line);
    border-radius: 21.5%;
    transition: box-shadow var(--cl-dur-glow) var(--cl-ease);
  }

  .icon.bloom {
    box-shadow: var(--cl-glow-lg);
    animation: cl-bloom var(--cl-dur-glow) var(--cl-ease);
  }

  .halo {
    position: absolute;
    inset: 8% 16% 48%;
    z-index: 0;
    border-radius: 50%;
    background: var(--cl-glow-2);
    filter: blur(16px);
    opacity: 0;
    pointer-events: none;
    transition: opacity var(--cl-dur-glow) var(--cl-ease);
  }

  svg {
    position: relative;
    z-index: 1;
    display: block;
    width: 100%;
    height: 100%;
  }

  .breathe {
    animation: cl-breathe 4.6s var(--cl-ease) infinite alternate;
  }

  @keyframes cl-breathe {
    from {
      opacity: 0.08;
    }
    to {
      opacity: 0.22;
    }
  }

  @keyframes cl-bloom {
    0% {
      transform: scale(1);
      box-shadow: 0 0 0 rgb(255 122 61 / 0), 0 0 0 rgb(255 179 71 / 0);
    }
    45% {
      transform: scale(1.04);
      box-shadow: var(--cl-glow-lg);
    }
    100% {
      transform: scale(1);
      box-shadow: var(--cl-glow-lg);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .breathe {
      animation: none;
      opacity: 0.12;
    }

    .icon.bloom {
      animation: none;
    }
  }
</style>
