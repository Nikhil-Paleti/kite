<script lang="ts">
  // Every source on one page: what kite pulls and agents fill, how often,
  // how each last went and when the next pull is.
  import { Button, Icon, PageHeader, toast } from 'mica';
  import type { CountsStore } from '../lib/counts.svelte';
  import { href } from '../lib/route';
  import { sharedWords } from '../lib/sources';
  import type { Router } from '../lib/router.svelte';
  import LinkDialog from './LinkDialog.svelte';
  import SourceList from './SourceList.svelte';

  let { counts, router }: { counts: CountsStore; router: Router } = $props();

  let adding = $state(false);
  // Adding a link can make the Shared source; the list loads again then.
  let version = $state(0);
</script>

<div class="page">
  <PageHeader size="lg"
    title="Sources"
    description="Where kite finds items. Each source feeds the interests you pick, on its own schedule."
  >
    {#snippet actions()}
      <Button onclick={() => (adding = true)}>
        {#snippet icon()}<Icon name="plus" size="sm" />{/snippet}
        Add link
      </Button>
    {/snippet}
  </PageHeader>
  {#key version}
    <SourceList
      {counts}
      title="Your sources"
      href={(s) => href({ page: 'source', id: s.id })}
      onopen={(s, e) => router.link({ page: 'source', id: s.id })(e)}
    />
  {/key}
</div>

<LinkDialog
  bind:open={adding}
  onadded={(out) => {
    toast(sharedWords(out));
    version += 1;
    void counts.load();
  }}
/>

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
