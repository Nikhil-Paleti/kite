<script lang="ts">
  // The phone's list of places, the sidebar's on a computer.
  import { PageHeader } from 'mica';
  import type { CountsStore } from '../lib/counts.svelte';
  import type { Router } from '../lib/router.svelte';
  import Nav from './Nav.svelte';

  let { router, counts }: { router: Router; counts: CountsStore } = $props();
</script>

<div class="page">
  <PageHeader size="lg" class="flush" title="More" />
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
