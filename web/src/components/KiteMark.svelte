<script lang="ts">
  // kite's mark, in its own colors with no tile, as mica's AppMark bare.
  // The same drawing as public/tab.svg.
  import { AppMark } from 'mica';

  let { size = 'md' }: { size?: 'sm' | 'md' | 'lg' | number } = $props();
</script>

<AppMark name="kite" {size} bare decorative>
  {#snippet mark()}
    <svg viewBox="0 0 96 96" aria-hidden="true">
      <path fill="#ff4f8b" d="M63.71 22.16A1.6 1.6 0 0 1 61.5 22.67L46.5 13.3A3.4 3.4 0 0 1 47.81 7.05L68.43 4.04A3.4 3.4 0 0 1 71.81 9.2Z" />
      <path fill="#fb9800" d="M76.55 12.17A3.4 3.4 0 0 1 82.68 12.94L89.01 32.79A3.4 3.4 0 0 1 83.97 36.71L68.97 27.33A1.6 1.6 0 0 1 68.46 25.13Z" />
      <path fill="#8250f5" d="M38.56 62.4A3 3 0 0 1 33.02 60.73L34.13 18.21A3.4 3.4 0 0 1 39.33 15.42L58.54 27.42A1.6 1.6 0 0 1 59.05 29.62Z" />
      <path fill="#00a7c4" d="M63.79 32.59A1.6 1.6 0 0 1 66 32.08L85.21 44.09A3.4 3.4 0 0 1 84.97 49.98L47.24 69.62A3 3 0 0 1 43.31 65.37Z" />
      <path fill="none" stroke="#8250f5" stroke-width="6.4" stroke-linecap="round" stroke-linejoin="round" d="M31.09 79.74C26.59 91.24 17.09 78.74 10.09 89.24" />
    </svg>
  {/snippet}
</AppMark>
