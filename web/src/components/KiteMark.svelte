<script lang="ts">
  // kite's mark (the Feed logo) on its blue tile.
  import { AppMark } from 'mica';

  let { size = 'md' }: { size?: 'sm' | 'md' | 'lg' | number } = $props();
</script>

<AppMark name="kite" {size} color="#0090ff" decorative>
  {#snippet mark()}
    <svg viewBox="0 0 32 32" fill="currentColor" aria-hidden="true">
      <path d="M16 2l9.35 8.5H6.65ZM10.81 21.5h10.38L16 30Z" />
      <path d="M5.31 12.5h21.38l-4.27 7H9.58Z" fill-opacity="0.72" />
    </svg>
  {/snippet}
</AppMark>
