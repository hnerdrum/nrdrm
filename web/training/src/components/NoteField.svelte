<script lang="ts">
  type Props = {
    id: string;
    label: string;
    placeholder?: string;
    maxlength?: number;
    rows?: number;
    value?: string;
  };

  let {
    id,
    label,
    placeholder,
    maxlength = 500,
    rows = 3,
    value = $bindable(""),
  }: Props = $props();
</script>

<label class="grid gap-2" for={id}>
  <span class="text-muted">{label}</span>
  <textarea
    {id}
    {placeholder}
    {maxlength}
    {rows}
    bind:value
    class="w-full resize-y rounded-2xl border border-edge bg-field px-4 py-3 text-fg transition-[border-color] hover:border-muted focus-visible:border-accent focus-visible:outline-offset-1"
  ></textarea>
</label>
