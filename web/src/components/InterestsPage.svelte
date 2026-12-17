<script lang="ts">
  // Every interest kite knows, from slate and added here, as a grid of
  // blocks. A block that's on is lit; press it to switch it off and it goes
  // grey. kite fetches, scores and makes ideas only for the ones on.
  import { Button, Card, EmptyState, Icon, PageHeader, RelativeTime, SkeletonRows, toast } from 'mica';
  import { api, problem } from '../lib/api';
  import type { CountsStore } from '../lib/counts.svelte';
  import type { Interest, InterestsStatus } from '../lib/types';
  import InterestDialog from './InterestDialog.svelte';

  let { counts }: { counts: CountsStore } = $props();

  let data = $state<InterestsStatus | null>(null);
  let error = $state<string | null>(null);
  let syncing = $state(false);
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

  async function sync() {
    syncing = true;
    try {
      data = await api.syncInterests();
      void counts.load();
      const s = data.sync;
      if (s && !s.ok) toast(`slate: ${s.message}`, { tone: 'problem' });
    } catch (e) {
      toast(`Couldn't sync: ${problem(e)}`, { tone: 'problem' });
    } finally {
      syncing = false;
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
      <Button loading={syncing} onclick={() => void sync()}>
        {#snippet icon()}<Icon name="refresh" />{/snippet}
        Sync from slate
      </Button>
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
      description="Sync from slate to bring yours in, or add one here."
    >
      {#snippet icon()}<Icon name="target" size="lg" />{/snippet}
      {#snippet action()}<Button variant="primary" onclick={() => edit(null)}>Add interest</Button>{/snippet}
    </EmptyState>
  {:else}
    <p class="summary">
      {onCount} of {data.interests.length} on
      {#if data.sync}
        <span aria-hidden="true">·</span>
        {data.sync.ok ? 'synced from slate' : 'slate sync failed'}
        <RelativeTime value={data.sync.at} />
      {/if}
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
            {#if i.from === 'kite'}
              <Button variant="ghost" size="sm" label="Change {i.name}" onclick={() => edit(i)}>
                {#snippet icon()}<Icon name="edit" size="sm" />{/snippet}
              </Button>
            {/if}
          </div>
          {#if i.why}<p class="why" class:dim={!i.on}>{i.why}</p>{/if}
          <span class="from" class:dim={!i.on}>
            {i.from === 'slate' ? 'From slate' : 'Added in kite'}{#if i.from === 'slate' && i.state !== 'active'}
              · {i.state}{/if}
          </span>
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
  /* Why it matters, from slate or typed in kite: two lines at most. */
  .why {
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    overflow: hidden;
    margin: 0 0 var(--mica-space-1);
    color: var(--mica-text-2);
    font-size: var(--mica-font-size-sm);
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
