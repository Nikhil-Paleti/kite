<script lang="ts">
  // The phone's list of places: the feeds, Ideas and Interests, then sources. On a computer the
  // sidebar does this.
  import { PageHeader } from 'mica';
  import type { CountsStore } from '../lib/counts.svelte';
  import type { Router } from '../lib/router.svelte';
  import Nav from './Nav.svelte';

  let { router, counts }: { router: Router; counts: CountsStore } = $props();
</script>

<div class="page">
  <PageHeader class="flush" title="Browse" />
  <nav class="places" aria-label="Places">
    <Nav {router} {counts} />
  </nav>
</div>

<style>
  .page {
    padding: var(--mica-space-2) var(--mica-space-4);
  }
  .places {
    display: flex;
    flex-direction: column;
    gap: var(--mica-space-4);
  }
</style>
