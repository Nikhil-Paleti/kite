<script lang="ts">
  // Every place kite reads, of every kind.
  import { PageHeader } from 'mica';
  import type { CountsStore } from '../lib/counts.svelte';
  import SourceList from './SourceList.svelte';

  let { counts }: { counts: CountsStore } = $props();
</script>

<div class="page">
  <PageHeader title="Sources" description="Where kite looks for new things, and how often." />
  <SourceList {counts} title="All sources" />
</div>

<style>
  .page {
    max-width: var(--feed-width);
    margin: 0 auto;
    padding: var(--mica-space-4);
  }
  @media (max-width: 760px) {
    .page {
      padding: var(--mica-space-2);
    }
  }
</style>
