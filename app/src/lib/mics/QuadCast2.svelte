<script lang="ts" module>
  // Each instance needs its own gradient/mask ids, or two mics on one page
  // would share defs.
  let instances = 0;
</script>

<script lang="ts">
  type Finish = "black" | "frost";
  type Mode = "custom" | "idle";

  interface Props {
    top?: number;
    bottom?: number;
    mode?: Mode;
    finish?: Finish;
  }

  let { top = 0, bottom = 0, mode = "custom", finish = "black" }: Props = $props();

  const uid = `q2-${++instances}`;

  /** The capsule outline: rounded top, slightly rounded bottom edge. */
  const CAPSULE = "M60 64A40 40 0 0 1 140 64V311Q140 320 131 320H69Q60 320 60 311Z";

  // Grille spans the upper 62% of the body; the zones meet at 55% of it.
  const GRILLE = { x: 60, y: 24, w: 80, h: 184 };
  const SPLIT_TOP = GRILLE.y + GRILLE.h * 0.55 - 21; // fade starts just above the seam
  const SPLIT_BOTTOM = GRILLE.y + GRILLE.h * 0.55 + 21;

  const clamp = (value: number) => Math.min(100, Math.max(0, value));
  let topLevel = $derived(clamp(top) / 100);
  let bottomLevel = $derived(clamp(bottom) / 100);
  // The bloom is softer than the fill and eases on its own; at 100% it is
  // strong, at 15% barely there.
  let topBloom = $derived(0.72 * topLevel);
  let bottomBloom = $derived(0.72 * bottomLevel);
</script>

<svg
  class="quadcast2"
  class:finish-frost={finish === "frost"}
  viewBox="0 0 200 460"
  role="img"
  aria-label="HyperX QuadCast 2 microphone"
>
  <defs>
    <!-- Cylindrical body shading, darker at the edges than down the middle. -->
    <linearGradient id={`${uid}-body`} x1="0" y1="0" x2="1" y2="0">
      <stop offset="0" style="stop-color: var(--body-edge)" />
      <stop offset="0.14" style="stop-color: var(--body-2)" />
      <stop offset="0.42" style="stop-color: var(--body-1)" />
      <stop offset="0.74" style="stop-color: var(--body-2)" />
      <stop offset="1" style="stop-color: var(--body-edge)" />
    </linearGradient>
    <linearGradient id={`${uid}-collar`} x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" style="stop-color: var(--collar-1)" />
      <stop offset="0.55" style="stop-color: var(--collar-2)" />
      <stop offset="1" style="stop-color: var(--collar-3)" />
    </linearGradient>
    <linearGradient id={`${uid}-stem`} x1="0" y1="0" x2="1" y2="0">
      <stop offset="0" style="stop-color: var(--body-edge)" />
      <stop offset="0.35" style="stop-color: var(--body-1)" />
      <stop offset="0.7" style="stop-color: var(--body-2)" />
      <stop offset="1" style="stop-color: var(--body-edge)" />
    </linearGradient>
    <linearGradient id={`${uid}-base`} x1="0" y1="0" x2="1" y2="0">
      <stop offset="0" style="stop-color: var(--base-edge)" />
      <stop offset="0.3" style="stop-color: var(--base-1)" />
      <stop offset="0.62" style="stop-color: var(--base-2)" />
      <stop offset="1" style="stop-color: var(--base-edge)" />
    </linearGradient>
    <radialGradient id={`${uid}-knob`} cx="0.38" cy="0.32" r="0.78">
      <stop offset="0" style="stop-color: var(--knob-1)" />
      <stop offset="0.7" style="stop-color: var(--knob-2)" />
      <stop offset="1" style="stop-color: var(--knob-3)" />
    </radialGradient>
    <linearGradient id={`${uid}-sensor`} x1="0" y1="0" x2="1" y2="0">
      <stop offset="0" style="stop-color: var(--sensor-2)" />
      <stop offset="0.5" style="stop-color: var(--sensor-1)" />
      <stop offset="1" style="stop-color: var(--sensor-2)" />
    </linearGradient>

    <!-- LED colour: fixed per finish, a bright core with warmer edges. -->
    <linearGradient id={`${uid}-led`} x1="0" y1="0" x2="1" y2="0">
      <stop offset="0" style="stop-color: var(--led-edge)" />
      <stop offset="0.3" style="stop-color: var(--led-core)" />
      <stop offset="0.7" style="stop-color: var(--led-core)" />
      <stop offset="1" style="stop-color: var(--led-edge)" />
    </linearGradient>
    <linearGradient id={`${uid}-wave`} x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" style="stop-color: var(--led-core)" stop-opacity="0" />
      <stop offset="0.45" style="stop-color: var(--led-core)" stop-opacity="0.95" />
      <stop offset="0.6" style="stop-color: var(--led-edge)" stop-opacity="0.55" />
      <stop offset="1" style="stop-color: var(--led-core)" stop-opacity="0" />
    </linearGradient>

    <!-- Soft seam where the two zones meet, so they blend like diffused LEDs. -->
    <linearGradient
      id={`${uid}-top-fade`}
      gradientUnits="userSpaceOnUse"
      x1="0"
      y1={SPLIT_TOP}
      x2="0"
      y2={SPLIT_BOTTOM}
    >
      <stop offset="0" stop-color="#fff" />
      <stop offset="1" stop-color="#000" />
    </linearGradient>
    <linearGradient
      id={`${uid}-bottom-fade`}
      gradientUnits="userSpaceOnUse"
      x1="0"
      y1={SPLIT_TOP}
      x2="0"
      y2={SPLIT_BOTTOM}
    >
      <stop offset="0" stop-color="#000" />
      <stop offset="1" stop-color="#fff" />
    </linearGradient>
    <mask id={`${uid}-top-mask`} maskUnits="userSpaceOnUse" x={GRILLE.x} y={GRILLE.y} width={GRILLE.w} height={GRILLE.h}>
      <rect x={GRILLE.x} y={GRILLE.y} width={GRILLE.w} height={GRILLE.h} fill={`url(#${uid}-top-fade)`} />
    </mask>
    <mask
      id={`${uid}-bottom-mask`}
      maskUnits="userSpaceOnUse"
      x={GRILLE.x}
      y={GRILLE.y}
      width={GRILLE.w}
      height={GRILLE.h}
    >
      <rect x={GRILLE.x} y={GRILLE.y} width={GRILLE.w} height={GRILLE.h} fill={`url(#${uid}-bottom-fade)`} />
    </mask>

    <!-- Fine staggered perforation. Black dots are holes cut out of the mask. -->
    <pattern id={`${uid}-holes`} width="6" height="10.4" patternUnits="userSpaceOnUse">
      <circle cx="3" cy="2.6" r="1.25" fill="#000" />
      <circle cx="0" cy="7.8" r="1.25" fill="#000" />
      <circle cx="6" cy="7.8" r="1.25" fill="#000" />
    </pattern>
    <mask id={`${uid}-mesh-mask`} maskUnits="userSpaceOnUse" x={GRILLE.x} y={GRILLE.y} width={GRILLE.w} height={GRILLE.h}>
      <rect x={GRILLE.x} y={GRILLE.y} width={GRILLE.w} height={GRILLE.h} fill="#fff" />
      <rect x={GRILLE.x} y={GRILLE.y} width={GRILLE.w} height={GRILLE.h} fill={`url(#${uid}-holes)`} />
    </mask>

    <clipPath id={`${uid}-grille`}>
      <path d={CAPSULE} />
    </clipPath>

    <filter id={`${uid}-bloom`} x="-90%" y="-70%" width="280%" height="240%">
      <feGaussianBlur stdDeviation="15" />
    </filter>
  </defs>

  <!-- Outer bloom: the zone light spilling out of the capsule. -->
  <g class="bloom" aria-hidden="true">
    {#if mode === "custom"}
      <ellipse
        cx="100"
        cy="74"
        rx="56"
        ry="62"
        fill="var(--led-bloom)"
        filter={`url(#${uid}-bloom)`}
        style:opacity={topBloom}
      />
      <ellipse
        cx="100"
        cy="168"
        rx="52"
        ry="52"
        fill="var(--led-bloom)"
        filter={`url(#${uid}-bloom)`}
        style:opacity={bottomBloom}
      />
    {:else}
      <g class="wave-move">
        <ellipse
          cx="100"
          cy="52"
          rx="52"
          ry="48"
          fill="var(--led-bloom)"
          filter={`url(#${uid}-bloom)`}
          opacity="0.4"
        />
      </g>
    {/if}
  </g>

  <!-- Shock mount arms, behind the capsule. -->
  <g class="mount" fill="none" stroke="var(--mount)" stroke-width="7" stroke-linecap="round">
    <path d="M63 296 L26 246" />
    <path d="M63 299 L26 346" />
    <path d="M137 296 L174 246" />
    <path d="M137 299 L174 346" />
  </g>
  <g class="mount" fill="none" stroke="var(--mount-cord)" stroke-width="3.4" stroke-linecap="round">
    <path d="M26 246 C19 280 19 312 26 346" />
    <path d="M174 246 C181 280 181 312 174 346" />
    <path d="M26 346 C27 378 38 404 54 422" />
    <path d="M174 346 C173 378 162 404 146 422" />
  </g>

  <!-- Stem and base, slightly seen from above. -->
  <path d="M89 316V420Q89 430 100 430Q111 430 111 420V316Z" fill={`url(#${uid}-stem)`} />
  <path d="M92.5 326V414" stroke="var(--sheen)" stroke-width="1.4" opacity="0.5" />
  <ellipse cx="100" cy="433" rx="76" ry="20" fill="var(--base-edge)" />
  <ellipse cx="100" cy="429" rx="69" ry="14.5" fill={`url(#${uid}-base)`} />
  <ellipse
    cx="100"
    cy="426.5"
    rx="58"
    ry="9"
    fill="none"
    stroke="var(--edge)"
    stroke-width="0.9"
    opacity="0.55"
  />

  <!-- Capsule body -->
  <path d={CAPSULE} fill={`url(#${uid}-body)`} stroke="var(--edge)" stroke-width="1.3" />
  <path
    d="M65 84A37 37 0 0 1 94 27"
    fill="none"
    stroke="var(--sheen)"
    stroke-width="1.7"
    stroke-linecap="round"
    opacity="0.65"
  />

  <!-- Grille: dark mesh, the zone glow behind it, and the holes on top. -->
  <g clip-path={`url(#${uid}-grille)`}>
    <rect x={GRILLE.x} y={GRILLE.y} width={GRILLE.w} height={GRILLE.h} fill="var(--mesh-under)" />

    {#if mode === "custom"}
      <rect
        x={GRILLE.x}
        y={GRILLE.y}
        width={GRILLE.w}
        height={GRILLE.h}
        fill={`url(#${uid}-led)`}
        mask={`url(#${uid}-top-mask)`}
        style:opacity={topLevel}
      />
      <rect
        x={GRILLE.x}
        y={GRILLE.y}
        width={GRILLE.w}
        height={GRILLE.h}
        fill={`url(#${uid}-led)`}
        mask={`url(#${uid}-bottom-mask)`}
        style:opacity={bottomLevel}
      />
    {:else}
      <g class="wave-move">
        <rect x={GRILLE.x} y={GRILLE.y} width={GRILLE.w} height="64" fill={`url(#${uid}-wave)`} />
      </g>
    {/if}

    <rect
      x={GRILLE.x}
      y={GRILLE.y}
      width={GRILLE.w}
      height={GRILLE.h}
      fill="var(--mesh-over)"
      mask={`url(#${uid}-mesh-mask)`}
      opacity="0.56"
    />
  </g>

  <!-- Solid collar band between grille and lower body. -->
  <path
    d="M60 206H140V224Q140 234 130 234H70Q60 234 60 224Z"
    fill={`url(#${uid}-collar)`}
    stroke="var(--edge)"
    stroke-width="1"
  />
  <path d="M62 207.5H138" stroke="var(--sheen)" stroke-width="1" opacity="0.45" />

  <!-- Gain knob, centred on the lower body. -->
  <circle cx="100" cy="272" r="18" fill={`url(#${uid}-knob)`} stroke="var(--edge)" stroke-width="1.2" />
  <circle cx="100" cy="272" r="13.2" fill="none" stroke="var(--sheen)" stroke-width="1" opacity="0.65" />
  <path
    d="M100 259.5V266"
    stroke="var(--knob-mark)"
    stroke-width="2.2"
    stroke-linecap="round"
  />

  <!-- Shock mount ring gripping the lower body. -->
  <rect
    x="56"
    y="292"
    width="88"
    height="15"
    rx="7.5"
    fill={`url(#${uid}-collar)`}
    stroke="var(--edge)"
    stroke-width="1.1"
  />
  <circle cx="61.5" cy="299.5" r="2" fill="var(--mount-cord)" />
  <circle cx="138.5" cy="299.5" r="2" fill="var(--mount-cord)" />

  <!-- Flat tap-to-mute sensor on top of the dome. -->
  <ellipse
    cx="100"
    cy="31"
    rx="25"
    ry="6.6"
    fill={`url(#${uid}-sensor)`}
    stroke="var(--edge)"
    stroke-width="0.9"
  />
  <ellipse cx="100" cy="30.2" rx="15" ry="3" fill="none" stroke="var(--sheen)" stroke-width="0.8" opacity="0.6" />
</svg>

<style>
  .quadcast2 {
    display: block;
    width: 100%;
    height: 100%;
    overflow: visible;

    /* Black finish: charcoal greys from the design tokens. */
    --body-1: var(--cl-line-strong, #3a3f4b);
    --body-2: var(--cl-line, #2a2e38);
    --body-edge: #14171d;
    --collar-1: var(--cl-line, #2a2e38);
    --collar-2: var(--cl-raised, #1d2129);
    --collar-3: #101318;
    --base-1: var(--cl-raised, #1d2129);
    --base-2: var(--cl-line, #2a2e38);
    --base-edge: var(--cl-line-strong, #3a3f4b);
    --knob-1: var(--cl-line-strong, #3a3f4b);
    --knob-2: var(--cl-raised, #1d2129);
    --knob-3: #0f1217;
    --knob-mark: var(--cl-line-strong, #3a3f4b);
    --sensor-1: var(--cl-line-strong, #3a3f4b);
    --sensor-2: var(--cl-raised, #1d2129);
    --mesh-under: var(--cl-line, #2a2e38);
    --mesh-over: #101318;
    --edge: var(--cl-line-strong, #3a3f4b);
    --mount: var(--cl-line, #2a2e38);
    --mount-cord: var(--cl-line-strong, #3a3f4b);
    --sheen: rgb(255 255 255 / 0.16);
    --led-core: #ff2a1a;
    --led-edge: #ff5a36;
    --led-bloom: #ff4330;
  }

  /* Frost finish: light grey body, ice-blue LEDs. */
  .finish-frost {
    --body-1: var(--cl-text, #eceef3);
    --body-2: color-mix(in srgb, var(--cl-text, #eceef3) 78%, var(--cl-text-faint, #646b78));
    --body-edge: color-mix(in srgb, var(--cl-text-faint, #646b78) 72%, #fff);
    --collar-1: color-mix(in srgb, var(--cl-text, #eceef3) 72%, var(--cl-text-faint, #646b78));
    --collar-2: var(--cl-text, #eceef3);
    --collar-3: color-mix(in srgb, var(--cl-text, #eceef3) 62%, var(--cl-text-faint, #646b78));
    --base-1: var(--cl-text, #eceef3);
    --base-2: color-mix(in srgb, var(--cl-text, #eceef3) 80%, var(--cl-text-faint, #646b78));
    --base-edge: var(--cl-text-faint, #646b78);
    --knob-1: #fff;
    --knob-2: var(--cl-text, #eceef3);
    --knob-3: color-mix(in srgb, var(--cl-text, #eceef3) 60%, var(--cl-text-faint, #646b78));
    --knob-mark: var(--cl-text-faint, #646b78);
    --sensor-1: #fff;
    --sensor-2: color-mix(in srgb, var(--cl-text, #eceef3) 76%, var(--cl-text-faint, #646b78));
    --mesh-under: color-mix(in srgb, var(--cl-text, #eceef3) 82%, var(--cl-text-faint, #646b78));
    --mesh-over: color-mix(in srgb, var(--cl-text-faint, #646b78) 58%, #fff);
    --edge: color-mix(in srgb, var(--cl-text-faint, #646b78) 68%, #fff);
    --mount: color-mix(in srgb, var(--cl-text, #eceef3) 66%, var(--cl-text-faint, #646b78));
    --mount-cord: color-mix(in srgb, var(--cl-text-faint, #646b78) 70%, #fff);
    --sheen: rgb(255 255 255 / 0.75);
    --led-core: #9fdcff;
    --led-edge: #d9f3ff;
    --led-bloom: #9fdcff;
  }

  /* Only the bloom eases; the zone fills follow the props immediately. */
  .bloom ellipse {
    transition: opacity var(--cl-dur-glow, 600ms) var(--cl-ease, cubic-bezier(0.2, 0.8, 0.2, 1));
  }

  /* Idle mode: the mic's built-in wave sweeps up and down the grille. */
  .wave-move {
    animation: wave-sweep 3s ease-in-out infinite;
  }

  @keyframes wave-sweep {
    0% {
      transform: translateY(0);
    }
    50% {
      transform: translateY(120px);
    }
    100% {
      transform: translateY(0);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .wave-move {
      animation: none;
      transform: translateY(58px);
      opacity: 0.4;
    }
  }
</style>
