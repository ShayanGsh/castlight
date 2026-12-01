<script lang="ts">
  const zones = ["Top", "Bottom"];
</script>

<main class="flex min-h-screen flex-col gap-8 bg-neutral-950 px-6 py-8 text-neutral-100">
  <h1 class="text-2xl font-semibold tracking-tight">Castlight</h1>

  <div class="flex flex-col gap-6">
    {#each zones as zone (zone)}
      <label class="flex flex-col gap-2">
        <span class="text-sm font-medium text-neutral-400">{zone}</span>
        <input
          type="range"
          min="0"
          max="100"
          value="0"
          disabled
          class="accent-neutral-100 disabled:opacity-50"
        />
      </label>
    {/each}
  </div>
</main>
