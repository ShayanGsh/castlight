<script lang="ts" module>
  // Each instance needs its own gradient/mask ids, or two mics on one page
  // would share defs.
  let instances = 0;

  // Flat-top honeycomb: 7-unit cells, holes ~74% of the cell, thin walls.
  const HEX_R = 2.6;
  const CELL_W = 7;
  const COL = CELL_W * 0.75; // 5.25: centre spacing between neighbouring columns
  const ROW = CELL_W * (Math.sqrt(3) / 2); // 6.06: row spacing
  const TILE_W = COL * 2;
  const TILE_H = ROW * 2;
  const HEX_HALF_H = HEX_R * (Math.sqrt(3) / 2);

  const round = (value: number) => Math.round(value * 100) / 100;

  const hexAt = (cx: number, cy: number) => {
    const r = HEX_R;
    const h = HEX_HALF_H;
    return (
      `M${round(cx + r)} ${round(cy)}` +
      `L${round(cx + r / 2)} ${round(cy + h)}` +
      `L${round(cx - r / 2)} ${round(cy + h)}` +
      `L${round(cx - r)} ${round(cy)}` +
      `L${round(cx - r / 2)} ${round(cy - h)}` +
      `L${round(cx + r / 2)} ${round(cy - h)}Z`
    );
  };

  // Two columns of cells plus the half-cells on the tile seams, so the mesh
  // repeats without gaps.
  const HONEYCOMB = (
    [
      [0, 0],
      [0, 1],
      [0, 2],
      [1, 0.5],
      [1, 1.5],
      [2, 0],
      [2, 1],
      [2, 2],
    ] as Array<[number, number]>
  )
    .map(([col, row]) => hexAt(col * COL, row * ROW))
    .join("");
</script>

<script lang="ts">
  type Finish = "black" | "frost";
  type Mode = "custom" | "idle";

  interface Props {
    top?: number;
    bottom?: number;
    mode?: Mode;
    finish?: Finish;
    /** What assistive technology calls the drawing; overridden for unknowns. */
    label?: string;
  }

  let {
    top = 0,
    bottom = 0,
    mode = "custom",
    finish = "black",
    label = "HyperX QuadCast 2 microphone",
  }: Props = $props();

  const uid = `q2-${++instances}`;

  /** Straight cylinder: flat top (r6), rounded feet. */
  const BODY =
    "M51 10H149A6 6 0 0 1 155 16V304A6 6 0 0 1 149 310H51A6 6 0 0 1 45 304V16A6 6 0 0 1 51 10Z";
  /** Frosted cap band, y 10-17. */
  const RIM = "M51 10H149A6 6 0 0 1 155 16V17H45V16A6 6 0 0 1 51 10Z";

  /** Light lives here and nowhere else: the grille only. */
  const GRILLE = { x: 45, y: 17, w: 110, h: 143 };
  const SPLIT = 88;
  const FADE = 10;
  const SEAM_TOP = SPLIT - FADE / 2;
  const SEAM_BOTTOM = SPLIT + FADE / 2;

  /**
   * Shock-mount rings: ellipses around the body, split into the half that
   * passes behind the cylinder (upper arc) and the half in front (lower arc).
   */
  const RING_TOP_BACK = "M8 165A92 10 0 0 1 192 165";
  const RING_TOP_FRONT = "M8 165A92 10 0 0 0 192 165";
  const RING_BOTTOM_BACK = "M8 218A92 10 0 0 1 192 218";
  const RING_BOTTOM_FRONT = "M8 218A92 10 0 0 0 192 218";

  const clamp = (value: number) => Math.min(100, Math.max(0, value));
  let topLevel = $derived(clamp(top) / 100);
  let bottomLevel = $derived(clamp(bottom) / 100);
  // The bloom is softer than the fill and eases on its own.
  let topBloom = $derived(0.9 * topLevel);
  let bottomBloom = $derived(0.9 * bottomLevel);
</script>

<svg
  class="quadcast2"
  class:finish-frost={finish === "frost"}
  viewBox="0 0 200 385"
  role="img"
  aria-label={label}
>
  <defs>
    <!-- Cylindrical shading: highlight on the left third, darker right edge. -->
    <linearGradient id={`${uid}-body`} x1="0" y1="0" x2="1" y2="0">
      <stop offset="0" style="stop-color: var(--body-edge)" />
      <stop offset="0.1" style="stop-color: var(--body-2)" />
      <stop offset="0.3" style="stop-color: var(--body-hi)" />
      <stop offset="0.56" style="stop-color: var(--body-1)" />
      <stop offset="0.82" style="stop-color: var(--body-3)" />
      <stop offset="1" style="stop-color: var(--body-edge)" />
    </linearGradient>
    <linearGradient id={`${uid}-rim`} x1="0" y1="0" x2="1" y2="0">
      <stop offset="0" style="stop-color: var(--body-edge)" />
      <stop offset="0.28" style="stop-color: var(--rim-1)" />
      <stop offset="0.6" style="stop-color: var(--rim-2)" />
      <stop offset="1" style="stop-color: var(--body-edge)" />
    </linearGradient>
    <linearGradient id={`${uid}-stem`} x1="0" y1="0" x2="1" y2="0">
      <stop offset="0" style="stop-color: var(--stem-edge)" />
      <stop offset="0.3" style="stop-color: var(--stem-1)" />
      <stop offset="0.75" style="stop-color: var(--stem-2)" />
      <stop offset="1" style="stop-color: var(--stem-edge)" />
    </linearGradient>
    <linearGradient id={`${uid}-base`} x1="0" y1="0" x2="1" y2="0">
      <stop offset="0" style="stop-color: var(--base-edge)" />
      <stop offset="0.28" style="stop-color: var(--base-1)" />
      <stop offset="0.66" style="stop-color: var(--base-2)" />
      <stop offset="1" style="stop-color: var(--base-edge)" />
    </linearGradient>
    <radialGradient id={`${uid}-knob`} cx="0.38" cy="0.3" r="0.8">
      <stop offset="0" style="stop-color: var(--knob-1)" />
      <stop offset="0.68" style="stop-color: var(--knob-2)" />
      <stop offset="1" style="stop-color: var(--knob-3)" />
    </radialGradient>

    <!-- LED colour: bright at the core, hotter in the middle of the grille. -->
    <radialGradient id={`${uid}-led`} cx="0.5" cy="0.5" r="0.6">
      <stop offset="0" style="stop-color: var(--led-hot)" />
      <stop offset="0.55" style="stop-color: var(--led)" />
      <stop offset="1" style="stop-color: var(--led)" />
    </radialGradient>
    <linearGradient
      id={`${uid}-rim-light`}
      gradientUnits="userSpaceOnUse"
      x1="0"
      y1="10"
      x2="0"
      y2="17"
    >
      <stop offset="0" style="stop-color: var(--led)" stop-opacity="0.25" />
      <stop offset="1" style="stop-color: var(--led-hot)" stop-opacity="0.85" />
    </linearGradient>
    <linearGradient id={`${uid}-wave`} x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" style="stop-color: var(--led-hot)" stop-opacity="0" />
      <stop offset="0.45" style="stop-color: var(--led-hot)" stop-opacity="0.95" />
      <stop offset="0.6" style="stop-color: var(--led)" stop-opacity="0.55" />
      <stop offset="1" style="stop-color: var(--led)" stop-opacity="0" />
    </linearGradient>

    <!-- Soft seam where the two zones meet, so they blend like diffused LEDs. -->
    <linearGradient
      id={`${uid}-top-fade`}
      gradientUnits="userSpaceOnUse"
      x1="0"
      y1={SEAM_TOP}
      x2="0"
      y2={SEAM_BOTTOM}
    >
      <stop offset="0" stop-color="#fff" />
      <stop offset="1" stop-color="#000" />
    </linearGradient>
    <linearGradient
      id={`${uid}-bottom-fade`}
      gradientUnits="userSpaceOnUse"
      x1="0"
      y1={SEAM_TOP}
      x2="0"
      y2={SEAM_BOTTOM}
    >
      <stop offset="0" stop-color="#000" />
      <stop offset="1" stop-color="#fff" />
    </linearGradient>
    <mask
      id={`${uid}-top-zone`}
      maskUnits="userSpaceOnUse"
      x={GRILLE.x}
      y={GRILLE.y}
      width={GRILLE.w}
      height={GRILLE.h}
    >
      <rect x={GRILLE.x} y={GRILLE.y} width={GRILLE.w} height={GRILLE.h} fill={`url(#${uid}-top-fade)`} />
    </mask>
    <mask
      id={`${uid}-bottom-zone`}
      maskUnits="userSpaceOnUse"
      x={GRILLE.x}
      y={GRILLE.y}
      width={GRILLE.w}
      height={GRILLE.h}
    >
      <rect
        x={GRILLE.x}
        y={GRILLE.y}
        width={GRILLE.w}
        height={GRILLE.h}
        fill={`url(#${uid}-bottom-fade)`}
      />
    </mask>

    <!-- Honeycomb: white where light shows through, black where the walls are. -->
    <pattern
      id={`${uid}-holes`}
      x={GRILLE.x + 0.25}
      y={GRILLE.y}
      width={TILE_W}
      height={TILE_H}
      patternUnits="userSpaceOnUse"
    >
      <path d={HONEYCOMB} fill="#fff" />
    </pattern>
    <pattern
      id={`${uid}-walls`}
      x={GRILLE.x + 0.25}
      y={GRILLE.y}
      width={TILE_W}
      height={TILE_H}
      patternUnits="userSpaceOnUse"
    >
      <path d={HONEYCOMB} fill="#000" />
    </pattern>
    <mask
      id={`${uid}-holes-mask`}
      maskUnits="userSpaceOnUse"
      x={GRILLE.x}
      y={GRILLE.y}
      width={GRILLE.w}
      height={GRILLE.h}
    >
      <rect x={GRILLE.x} y={GRILLE.y} width={GRILLE.w} height={GRILLE.h} fill="#000" />
      <rect
        x={GRILLE.x}
        y={GRILLE.y}
        width={GRILLE.w}
        height={GRILLE.h}
        fill={`url(#${uid}-holes)`}
      />
    </mask>
    <mask
      id={`${uid}-walls-mask`}
      maskUnits="userSpaceOnUse"
      x={GRILLE.x}
      y={GRILLE.y}
      width={GRILLE.w}
      height={GRILLE.h}
    >
      <rect x={GRILLE.x} y={GRILLE.y} width={GRILLE.w} height={GRILLE.h} fill="#fff" />
      <rect
        x={GRILLE.x}
        y={GRILLE.y}
        width={GRILLE.w}
        height={GRILLE.h}
        fill={`url(#${uid}-walls)`}
      />
    </mask>

    <clipPath id={`${uid}-grille`}>
      <rect x={GRILLE.x} y={GRILLE.y} width={GRILLE.w} height={GRILLE.h} />
    </clipPath>
    <!-- The bloom may only spill out around the grille, never past the mount. -->
    <clipPath id={`${uid}-bloom-clip`}>
      <rect x="30" y="2" width="140" height="166" />
    </clipPath>

    <filter id={`${uid}-bloom`} x="-80%" y="-60%" width="260%" height="220%">
      <feGaussianBlur stdDeviation="12" />
    </filter>
  </defs>

  <!-- Outer bloom: a soft halo around the grille, under the body and mount.
       Each zone's blur is a static layer of its own, and the wrapper opacity
       follows the level event exactly so the preview never drifts behind. -->
  <g class="bloom" clip-path={`url(#${uid}-bloom-clip)`} aria-hidden="true">
    {#if mode === "custom"}
      <g class="bloom-layer" style:opacity={topBloom}>
        <g class="bloom-blur" filter={`url(#${uid}-bloom)`}>
          <rect
            x={GRILLE.x}
            y={GRILLE.y}
            width={GRILLE.w}
            height={SEAM_BOTTOM - GRILLE.y}
            fill="var(--led-bloom)"
          />
        </g>
      </g>
      <g class="bloom-layer" style:opacity={bottomBloom}>
        <g class="bloom-blur" filter={`url(#${uid}-bloom)`}>
          <rect
            x={GRILLE.x}
            y={SEAM_TOP}
            width={GRILLE.w}
            height={GRILLE.y + GRILLE.h - SEAM_TOP}
            fill="var(--led-bloom)"
          />
        </g>
      </g>
    {:else}
      <g class="wave-top">
        <g class="bloom-blur" filter={`url(#${uid}-bloom)`}>
          <ellipse
            cx="100"
            cy="52"
            rx="55"
            ry="42"
            fill="var(--led-bloom)"
            opacity="0.45"
          />
        </g>
      </g>
      <g class="wave-bottom">
        <g class="bloom-blur" filter={`url(#${uid}-bloom)`}>
          <ellipse
            cx="100"
            cy="122"
            rx="55"
            ry="42"
            fill="var(--led-bloom)"
            opacity="0.45"
          />
        </g>
      </g>
    {/if}
  </g>

  <!-- Shock mount, back halves: the top arc of each ring passes behind the
       cylinder and shows only where it is clear of the body. -->
  <g class="mount-back" fill="none" stroke="var(--ring-back)" stroke-width="6">
    <path d={RING_TOP_BACK} />
    <path d={RING_BOTTOM_BACK} />
  </g>

  <!-- Elastic suspension: two thin crossed bands per side, between the rings
       and outside the body. -->
  <g
    class="mount-band"
    fill="none"
    stroke="var(--strut)"
    stroke-width="2.4"
    stroke-linecap="round"
  >
    <path d="M14 169 42 214" />
    <path d="M42 169 14 214" />
    <path d="M186 169 158 214" />
    <path d="M158 169 186 214" />
  </g>

  <!-- Cylinder body: grille on top, matte lower body. -->
  <path
    d={BODY}
    fill={`url(#${uid}-body)`}
    stroke="var(--edge)"
    stroke-width="1.2"
    stroke-linejoin="round"
  />
  <path d={RIM} fill={`url(#${uid}-rim)`} />
  <path
    d={RIM}
    fill={`url(#${uid}-rim-light)`}
    style:opacity={topLevel * 0.5}
  />

  <!-- Grille: dark holes, the zone light inside them, mesh walls on top. -->
  <g clip-path={`url(#${uid}-grille)`}>
    <rect x={GRILLE.x} y={GRILLE.y} width={GRILLE.w} height={GRILLE.h} fill="var(--hole)" />

    {#if mode === "custom"}
      <g mask={`url(#${uid}-top-zone)`}>
        <rect
          x={GRILLE.x}
          y={GRILLE.y}
          width={GRILLE.w}
          height={GRILLE.h}
          fill={`url(#${uid}-led)`}
          mask={`url(#${uid}-holes-mask)`}
          style:opacity={topLevel}
        />
      </g>
      <g mask={`url(#${uid}-bottom-zone)`}>
        <rect
          x={GRILLE.x}
          y={GRILLE.y}
          width={GRILLE.w}
          height={GRILLE.h}
          fill={`url(#${uid}-led)`}
          mask={`url(#${uid}-holes-mask)`}
          style:opacity={bottomLevel}
        />
      </g>
    {:else}
      <!-- The built-in wave runs through both zones: one band in the top
           half and one in the bottom half, easing in opposite directions. -->
      <g class="wave-top">
        <rect
          x={GRILLE.x}
          y={GRILLE.y - 20}
          width={GRILLE.w}
          height="100"
          fill={`url(#${uid}-wave)`}
          mask={`url(#${uid}-holes-mask)`}
        />
      </g>
      <g class="wave-bottom">
        <rect
          x={GRILLE.x}
          y={GRILLE.y + 63}
          width={GRILLE.w}
          height="100"
          fill={`url(#${uid}-wave)`}
          mask={`url(#${uid}-holes-mask)`}
        />
      </g>
    {/if}

    <rect
      x={GRILLE.x}
      y={GRILLE.y}
      width={GRILLE.w}
      height={GRILLE.h}
      fill={`url(#${uid}-body)`}
      mask={`url(#${uid}-walls-mask)`}
    />
    <path d="M46 17H154" stroke="var(--edge)" stroke-width="0.8" opacity="0.35" />
  </g>

  <!-- Shock mount, front halves: the bottom arc of each ring runs over the
       body, so the ring reads as wrapping around the cylinder. -->
  <g class="mount-front" fill="none" stroke="var(--ring)" stroke-width="6">
    <path d={RING_TOP_FRONT} />
    <path d={RING_BOTTOM_FRONT} />
  </g>
  <g
    class="mount-front"
    fill="none"
    stroke="var(--ring-hi)"
    stroke-width="1.8"
    opacity="0.5"
    transform="translate(0 -1.7)"
  >
    <path d={RING_TOP_FRONT} />
    <path d={RING_BOTTOM_FRONT} />
  </g>

  <!-- Clips where each ring crosses the body's left and right edges. -->
  <g class="mount-clip" stroke="var(--ring-clip)" stroke-width="5.5" stroke-linecap="round">
    <line x1="45" y1="158" x2="45" y2="172" />
    <line x1="155" y1="158" x2="155" y2="172" />
    <line x1="45" y1="211" x2="45" y2="225" />
    <line x1="155" y1="211" x2="155" y2="225" />
  </g>

  <!-- Gain knob, centred on the lower body. -->
  <circle cx="100" cy="262" r="14" fill={`url(#${uid}-knob)`} stroke="var(--edge)" stroke-width="1.1" />
  <circle cx="100" cy="262" r="9" fill="none" stroke="var(--knob-mark)" stroke-width="0.9" opacity="0.7" />
  <path d="M100 249.5V253.5" stroke="var(--knob-mark)" stroke-width="2" stroke-linecap="round" />

  <!-- Stem and base. -->
  <rect x="91" y="310" width="18" height="50" rx="1.5" fill={`url(#${uid}-stem)`} />
  <rect x="97" y="318" width="6" height="34" rx="1" fill="var(--slot)" />
  <ellipse cx="100" cy="368" rx="75" ry="11" fill="var(--base-edge)" />
  <ellipse cx="100" cy="365.5" rx="66" ry="8.5" fill={`url(#${uid}-base)`} />
</svg>

<style>
  .quadcast2 {
    display: block;
    width: 100%;
    height: 100%;
    overflow: visible;

    /* Black finish: charcoal greys. */
    --body-1: #2a2d33;
    --body-2: #24272c;
    --body-3: #1d1f24;
    --body-hi: #363a41;
    --body-edge: #15171b;
    --rim-1: #34383f;
    --rim-2: #3d424a;
    --hole: #141518;
    --bar: #2f333a;
    --bar-top: #4a4f58;
    --ring: var(--bar);
    --ring-hi: var(--bar-top);
    --ring-back: #1b1e23;
    --ring-clip: #15171b;
    --strut: #282c32;
    --stem-1: #2c3037;
    --stem-2: #1f2228;
    --stem-edge: #15171b;
    --slot: #131518;
    --base-1: #2c3037;
    --base-2: #24272d;
    --base-edge: #1a1d22;
    --knob-1: #3a3e45;
    --knob-2: #262a30;
    --knob-3: #16181d;
    --knob-mark: #5a6069;
    --edge: #101216;
    --led: #ff2a1a;
    --led-hot: #ff6a4a;
    --led-bloom: #ff4330;
  }

  /* Frost finish: white/light greys, ice-blue LEDs. */
  .finish-frost {
    --body-1: #e9ebef;
    --body-2: #dfe2e7;
    --body-3: #d5d9df;
    --body-hi: #f7f8fa;
    --body-edge: #b6bbc3;
    --rim-1: #f2f3f6;
    --rim-2: #fbfcfd;
    --hole: #a3a9b3;
    --bar: #f4f5f7;
    --bar-top: #ffffff;
    --ring: var(--bar);
    --ring-hi: var(--bar-top);
    --ring-back: #c9cdd4;
    --ring-clip: #a3a9b3;
    --strut: #e2e5ea;
    --stem-1: #e9ebef;
    --stem-2: #d5d9df;
    --stem-edge: #b6bbc3;
    --slot: #bcc1c9;
    --base-1: #e9ebef;
    --base-2: #d5d9df;
    --base-edge: #b6bbc3;
    --knob-1: #ffffff;
    --knob-2: #eceef2;
    --knob-3: #cfd3da;
    --knob-mark: #8f959f;
    --edge: #b0b5be;
    --led: #9fdcff;
    --led-hot: #d9f3ff;
    --led-bloom: #7ccfff;
  }

  /* Zone levels arrive every frame, so every glow layer follows its prop
     immediately. A transition here would lag behind the mic. The layers are
     not promoted with will-change: that kept a compositor layer alive for the
     whole run for a few opacity writes a second. */

  /* Idle mode: the mic's built-in wave runs through the top and bottom
     zones at once, the two bands easing in opposite directions. */
  .wave-top {
    animation: wave-top 3s ease-in-out infinite;
  }

  .wave-bottom {
    animation: wave-bottom 3s ease-in-out infinite;
  }

  @keyframes wave-top {
    0%,
    100% {
      transform: translateY(-20px);
    }
    50% {
      transform: translateY(20px);
    }
  }

  @keyframes wave-bottom {
    0%,
    100% {
      transform: translateY(20px);
    }
    50% {
      transform: translateY(-20px);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .wave-top,
    .wave-bottom {
      animation: none;
    }
  }
</style>
