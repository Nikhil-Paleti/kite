<script lang="ts">
  // Every interest you keep in kite, as a grid of blocks. A block that's on is lit; press it to switch it off and it goes
  // grey. kite fetches, scores and makes ideas only for the ones on.
  import { Button, Card, EmptyState, Icon, PageHeader, SkeletonRows, toast } from 'mica';
  import { api, problem } from '../lib/api';
  import type { CountsStore } from '../lib/counts.svelte';
  import type { Interest, InterestsStatus } from '../lib/types';
  import InterestDialog from './InterestDialog.svelte';

  let { counts }: { counts: CountsStore } = $props();

  let data = $state<InterestsStatus | null>(null);
  let error = $state<string | null>(null);
  let editing = $state<Interest | null>(null);
  let dialog = $state(false);

  async function load() {
    error = null;
    try {
      data = await api.interests();
    } catch (e) {
      error = problem(e);
    }
  }
  void load();

  function replace(i: Interest) {
    if (!data) return;
    const at = data.interests.findIndex((x) => x.id === i.id);
    if (at >= 0) data.interests[at] = i;
    else data.interests.push(i);
    void counts.load();
  }

  async function flip(i: Interest) {
    const on = !i.on;
    i.on = on;
    try {
      replace(await api.changeInterest(i.id, { on }));
    } catch (e) {
      i.on = !on;
      toast(`Couldn't switch ${i.name}: ${problem(e)}`, { tone: 'problem' });
    }
  }

  function edit(i: Interest | null) {
    editing = i;
    dialog = true;
  }

  const onCount = $derived(data?.interests.filter((i) => i.on).length ?? 0);
</script>

<div class="page">
  <PageHeader
    class="flush"
    title="Interests"
    description="kite reads, scores and makes ideas only for the interests that are on. Press one to switch it."
  >
    {#snippet actions()}
      <Button variant="primary" onclick={() => edit(null)} disabled={!data}>
        {#snippet icon()}<Icon name="plus" />{/snippet}
        Add interest
      </Button>
    {/snippet}
  </PageHeader>

  {#if error}
    <EmptyState title="Couldn't load interests" description={error}>
      {#snippet action()}<Button onclick={() => void load()}>Try again</Button>{/snippet}
    </EmptyState>
  {:else if !data}
    <SkeletonRows count={4} />
  {:else if data.interests.length === 0}
    <EmptyState
      title="No interests yet"
      description="Add the things you follow, and why each matters to you."
    >
      {#snippet icon()}<Icon name="target" size="lg" />{/snippet}
      {#snippet action()}<Button variant="primary" onclick={() => edit(null)}>Add interest</Button>{/snippet}
    </EmptyState>
  {:else}
    <p class="summary">
      {onCount} of {data.interests.length} on
    </p>
    <ul class="grid">
      {#each data.interests as i (i.id)}
        <Card
          element="li"
          size="sm"
          selected={i.on}
          class={i.on ? undefined : 'off'}
          label="{i.name}: {i.on ? 'on' : 'off'}. Press to switch it {i.on ? 'off' : 'on'}."
          onclick={() => void flip(i)}
        >
          <div class="top" class:dim={!i.on}>
            <span class="name">{i.name}</span>
            <Button variant="ghost" size="sm" label="Change {i.name}" onclick={() => edit(i)}>
              {#snippet icon()}<Icon name="edit" size="sm" />{/snippet}
            </Button>
          </div>
          {#if i.why}<span class="from" class:dim={!i.on}>{i.why}</span>{/if}
        </Card>
      {/each}
    </ul>
  {/if}
</div>

<InterestDialog
  bind:open={dialog}
  interest={editing}
  onsaved={replace}
  onremoved={(id) => {
    if (data) data.interests = data.interests.filter((x) => x.id !== id);
    void counts.load();
  }}
/>

<style>
  .page {
    max-width: var(--feed-width);
    margin: 0 auto;
    padding: var(--mica-space-4);
  }
  .summary {
    display: flex;
    flex-wrap: wrap;
    gap: var(--mica-space-1);
    margin: 0 0 var(--mica-space-3);
    padding-top: var(--mica-space-2);
    color: var(--mica-text-3);
    font-size: var(--mica-font-size-sm);
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(168px, 1fr));
    gap: var(--mica-space-3);
    margin: 0;
    padding: 0;
  }
  .top {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: var(--mica-space-2);
    min-height: 28px;
  }
  .name {
    font-weight: 600;
    overflow-wrap: anywhere;
  }
  .from {
    color: var(--mica-text-2);
    font-size: var(--mica-font-size-sm);
  }
  /* Off: grey, flat and quiet. mica's Card has no off state of its own. */
  .grid :global(.mica-card.off) {
    background: var(--mica-bg-subtle);
    box-shadow: none;
  }
  .dim,
  .dim .name {
    color: var(--mica-text-3);
  }
</style>
