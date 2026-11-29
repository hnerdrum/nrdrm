<script lang="ts">
  type Props = {
    effort?: number | null;
  };

  let { effort = $bindable(null) }: Props = $props();

  const values = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10];

  const band = $derived.by(() => {
    if (effort == null) {
      return "Tap how hard it felt.";
    }
    if (effort <= 4) {
      return "Easy";
    }
    if (effort <= 6) {
      return "Moderate";
    }
    return "Hard";
  });

  /** Tapping the chosen effort again clears it. */
  function choose(value: number) {
    effort = effort === value ? null : value;
  }
</script>

<fieldset class="m-0 grid min-w-0 gap-2 border-0 p-0">
  <legend class="flex w-full justify-between p-0 text-muted">
    <span>Effort</span>
    <span aria-live="polite">{band}</span>
  </legend>
  <div class="grid grid-cols-10 gap-1 rounded-full border border-edge bg-field p-1">
    {#each values as value (value)}
      <button
        type="button"
        aria-pressed={effort === value}
        aria-label="Effort {value}"
        class="flex min-h-11 cursor-pointer items-center justify-center rounded-full border-0 font-mono tabular-nums transition-colors duration-300 {effort ===
        value
          ? 'bg-accent font-semibold text-on-accent'
          : 'bg-transparent text-muted hover:text-fg'}"
        onclick={() => choose(value)}
      >
        {value}
      </button>
    {/each}
  </div>
</fieldset>
