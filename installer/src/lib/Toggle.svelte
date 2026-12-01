<script lang="ts">
  interface Props {
    checked: boolean;
    /** Accessible name, e.g. "Start with Windows". */
    label: string;
    /** Called when the user switches it on or off. */
    ontoggle: () => void;
  }

  let { checked, label, ontoggle }: Props = $props();

  // Space and Enter fire click on a native button; arrows are handled here so
  // the switch works the way people expect a switch to.
  function onkeydown(event: KeyboardEvent) {
    if (event.key === "ArrowLeft" && checked) {
      event.preventDefault();
      ontoggle();
    } else if (event.key === "ArrowRight" && !checked) {
      event.preventDefault();
      ontoggle();
    }
  }
</script>

<button
  type="button"
  class="toggle"
  role="switch"
  aria-checked={checked}
  aria-label={label}
  onclick={ontoggle}
  {onkeydown}
>
  <span class="knob" aria-hidden="true"></span>
</button>

<style>
  .toggle {
    position: relative;
    flex: none;
    width: 40px;
    height: 24px;
    padding: 0;
    border: 0;
    border-radius: var(--cl-radius-pill);
    background: var(--cl-line);
    cursor: pointer;
    -webkit-tap-highlight-color: transparent;
    transition: box-shadow var(--cl-dur-glow) var(--cl-ease);
  }

  .toggle::before {
    content: "";
    position: absolute;
    inset: 0;
    border-radius: inherit;
    background: var(--cl-gradient-h);
    opacity: 0;
    transition: opacity var(--cl-dur-base) var(--cl-ease);
  }

  .knob {
    position: absolute;
    top: 3px;
    left: 3px;
    z-index: 1;
    width: 18px;
    height: 18px;
    border-radius: 50%;
    background: var(--cl-text);
    transition: transform var(--cl-dur-base) var(--cl-ease-spring);
  }

  .toggle[aria-checked="true"] {
    box-shadow: var(--cl-glow-sm);
  }

  .toggle[aria-checked="true"]::before {
    opacity: 1;
  }

  .toggle[aria-checked="true"] .knob {
    transform: translateX(16px);
  }

  .toggle:focus-visible {
    outline: 2px solid var(--cl-line-strong);
    outline-offset: 2px;
    box-shadow: var(--cl-glow-sm);
  }

  @media (prefers-reduced-motion: reduce) {
    .toggle,
    .toggle::before,
    .knob {
      transition: none;
    }
  }
</style>
