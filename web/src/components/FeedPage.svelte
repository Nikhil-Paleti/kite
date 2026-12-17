<script lang="ts">
  // A feed: Today, one interest, a source, or what you saved. Pages of 30,
  // older ones on "Show more".
  import { Button, EmptyState, Icon, PageHeader, SkeletonRows, toast } from 'mica';
  import { api, problem } from '../lib/api';
  import { applyMark, belongs, undoOf, type Mark } from '../lib/marks';
  import type { CountsStore } from '../lib/counts.svelte';
  import type { Route } from '../lib/route';
  import type { Item } from '../lib/types';
  import ItemActions from './ItemActions.svelte';
  import ItemRow from './ItemRow.svelte';
  import WatchTermsDialog from './WatchTermsDialog.svelte';

  type Feed = Extract<Route, { page: 'feed' }>;
  let { route, counts }: { route: Feed; counts: CountsStore } = $props();

  const PAGE = 30;
  let watching = $state(false);
  const TITLES: Record<string, [string, string]> = {
    today: ['Today', 'The best of the last day, across your interests.'],
    saved: ['Saved', 'What you kept for later.'],
    all: ['All', 'Everything kite filed, newest first.'],
    hn: ['Hacker News', 'From the front page and your searches.'],
    research: ['Research', 'Papers from arXiv and Hugging Face.'],
    youtube: ['YouTube', 'Videos from your channels and searches.'],
  };

  let items = $state<Item[]>([]);
  let loading = $state(true);
  let more = $state(false);
  let error = $state<string | null>(null);

  const heading = $derived.by((): [string, string] => {
    if (route.view === 'interest') return [counts.interestName(route.interest) ?? 'Interest', 'Newest first.'];
    return TITLES[route.view] ?? ['kite', ''];
  });

  async function load(append: boolean) {
    const r = route;
    loading = true;
    error = null;
    try {
      const before = append ? items.at(-1)?.id : undefined;
      // Today comes ranked by score, not by id, so it is one page.
      const page = await api.feed({
        view: r.view,
        interest: r.view === 'interest' ? r.interest : undefined,
        before,
        limit: PAGE,
      });
      if (r !== route) return;
      items = append ? [...items, ...page] : page;
      more = r.view !== 'today' && page.length === PAGE;
    } catch (e) {
      if (r === route) error = problem(e);
    } finally {
      if (r === route) loading = false;
    }
  }

  /** Shows the mark at once, sends it, and puts the item back if kite says no. */
  async function act(item: Item, mark: Mark, words?: string) {
    const before = item;
    const at = items.findIndex((i) => i.id === item.id);
    const after = applyMark(item, mark);
    if (belongs(route.view, after)) items[at] = after;
    else items.splice(at, 1);
    try {
      const kept = await api.mark(item.id, mark);
      const now = items.findIndex((i) => i.id === item.id);
      if (now >= 0) items[now] = kept;
      void counts.load();
      if (words) toast(words, { action: { label: 'Undo', run: () => void undo(before, mark, at) } });
    } catch (e) {
      put(before, at);
      toast(`Couldn't change that: ${problem(e)}`, { tone: 'problem' });
    }
  }

  async function undo(before: Item, mark: Mark, at: number) {
    try {
      const kept = await api.mark(before.id, undoOf(before, mark));
      put(kept, at);
      void counts.load();
    } catch (e) {
      toast(`Couldn't undo that: ${problem(e)}`, { tone: 'problem' });
    }
  }

  /** Puts an item back where it was, or replaces it if it's still there. */
  function put(item: Item, at: number) {
    const now = items.findIndex((i) => i.id === item.id);
    if (now >= 0) items[now] = item;
    else if (belongs(route.view, item)) items.splice(Math.min(at, items.length), 0, item);
  }

  $effect(() => {
    void route;
    items = [];
    void load(false);
  });
</script>

{#if route.view === 'interest' && route.interest}
  <WatchTermsDialog
    bind:open={watching}
    interest={route.interest}
    name={heading[0]}
    onsaved={(terms) => toast(terms.length ? `Watching ${terms.length} terms` : 'No watch terms now')}
  />
{/if}

<div class="page">
  <PageHeader title={heading[0]} description={heading[1]}>
    {#snippet actions()}
      {#if route.view === 'interest' && route.interest}
        <Button variant="ghost" onclick={() => (watching = true)}>
          {#snippet icon()}<Icon name="tag" />{/snippet}
          Watch terms
        </Button>
      {/if}
      <Button variant="ghost" label="Refresh" onclick={() => void load(false)}>
        {#snippet icon()}<Icon name="refresh" />{/snippet}
      </Button>
    {/snippet}
  </PageHeader>

  {#if error}
    <EmptyState title="Couldn't load this feed" description={error}>
      {#snippet action()}<Button onclick={() => void load(false)}>Try again</Button>{/snippet}
    </EmptyState>
  {:else if loading && items.length === 0}
    <SkeletonRows count={6} leading="media" description />
  {:else if items.length === 0}
    <EmptyState
      title="Nothing here yet"
      description={route.view === 'today'
        ? 'Items show up here once kite has read your sources and scored them.'
        : 'New items show up here as kite reads your sources.'}
    >
      {#snippet icon()}<Icon name="inbox" size="lg" />{/snippet}
    </EmptyState>
  {:else}
    <div class="list">
      {#each items as item (item.id)}
        <ItemRow {item} onopen={() => !item.read && void act(item, { read: true })}>
          {#snippet actions()}
            <ItemActions {item} onmark={(mark, words) => void act(item, mark, words)} />
          {/snippet}
        </ItemRow>
      {/each}
    </div>
    {#if more}
      <div class="more">
        <Button loading={loading} onclick={() => void load(true)}>Show more</Button>
      </div>
    {/if}
  {/if}
</div>

<style>
  .page {
    max-width: var(--feed-width);
    margin: 0 auto;
    padding: var(--mica-space-4);
  }
  .list {
    background: var(--mica-surface);
    border: 1px solid var(--mica-line);
    border-radius: var(--mica-radius-lg);
    overflow: hidden;
  }
  .more {
    display: flex;
    justify-content: center;
    padding: var(--mica-space-4);
  }
  @media (max-width: 760px) {
    .page {
      padding: var(--mica-space-2) 0;
    }
    .list {
      border-radius: 0;
      border-inline: 0;
    }
  }
</style>
