<script lang="ts">
  // Every source on one page: what kite pulls and agents fill, how often,
  // how each last went and when the next pull is.
  import { PageHeader } from 'mica';
  import type { CountsStore } from '../lib/counts.svelte';
  import { href } from '../lib/route';
  import type { Router } from '../lib/router.svelte';
  import SourceList from './SourceList.svelte';

  let { counts, router }: { counts: CountsStore; router: Router } = $props();
</script>

<div class="page">
  <PageHeader
    title="Sources"
    description="Where kite finds items. Each source feeds the interests you pick, on its own schedule."
  />
  <SourceList
    {counts}
    title="Your sources"
    href={(s) => href({ page: 'source', id: s.id })}
    onopen={(s, e) => router.link({ page: 'source', id: s.id })(e)}
  />
</div>

<style>
  .page {
    max-width: var(--feed-width);
    margin: 0 auto;
    padding: var(--mica-space-4);
  }
  @media (max-width: 760px) {
    .page {
      padding: var(--mica-space-2) 0;
    }
  }
</style>
