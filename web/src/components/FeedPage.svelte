<script lang="ts">
  // A feed: Today, one interest, a source, or what you saved. Pages of 30,
  // older ones on "Show more". Today ranks what was analyzed, then folds
  // away what's new and not analyzed yet. All filters by source, interest
  // and whether an item was analyzed.
  import { Button, EmptyState, Icon, ListGroup, PageHeader, Select, SkeletonRows, toast } from 'mica';
  import { api, problem } from '../lib/api';
  import { applyMark, belongs, undoOf, type Mark } from '../lib/marks';
  import type { CountsStore } from '../lib/counts.svelte';
  import type { Route } from '../lib/route';
  import type { Item, Source, Waiting } from '../lib/types';
  import ItemActions from './ItemActions.svelte';
  import ItemRow from './ItemRow.svelte';

  type Feed = Extract<Route, { page: 'feed' }>;
  let { route, counts }: { route: Feed; counts: CountsStore } = $props();

  const PAGE = 30;
  const TITLES: Record<string, [string, string]> = {
    today: ['Today', 'The best of the last day, across your interests, ranked by analysis.'],
    saved: ['Saved', 'What you kept for later.'],
    all: ['All', 'Everything kite found, newest first.'],
  };

  // All's filters. 0 and '' mean any.
  let source = $state(0);
  let interest = $state('');
  let analyzed = $state<'any' | 'yes' | 'no'>('any');
  let sources = $state<Source[]>([]);
  const sourceOptions = $derived([
    { value: 0, label: 'Every source' },
    ...sources.map((s) => ({ value: s.id, label: s.name })),
  ]);
  const interestOptions = $derived([
    { value: '', label: 'Every interest' },
    ...(counts.current?.interests ?? []).map((i) => ({ value: i.id, label: i.name })),
  ]);
  const ANALYZED = [
    { value: 'any' as const, label: 'Analyzed or not' },
    { value: 'yes' as const, label: 'Analyzed' },
    { value: 'no' as const, label: 'Not analyzed yet' },
  ];

  let items = $state<Item[]>([]);
  let waiting = $state<Waiting | null>(null);
  let folded = $state(true);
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
      if (r.view === 'today') {
        // Today comes ranked by score, not by id, so it is one page.
        const today = await api.today(PAGE);
        if (r !== route) return;
        items = today.items;
        waiting = today.waiting;
        // With nothing ranked, or nothing to rank them, the new items are the feed.
        folded = today.items.length > 0 && today.waiting.why !== 'none';
        more = false;
        return;
      }
      waiting = null;
      const before = append ? items.at(-1)?.id : undefined;
      const all = r.view === 'all';
      const page = await api.feed({
        view: r.view,
        interest: r.view === 'interest' ? r.interest : all && interest ? interest : undefined,
        source: all && source ? source : undefined,
        analyzed: all && analyzed !== 'any' ? analyzed === 'yes' : undefined,
        before,
        limit: PAGE,
      });
      if (r !== route) return;
      items = append ? [...items, ...page] : page;
      more = page.length === PAGE;
    } catch (e) {
      if (r === route) error = problem(e);
    } finally {
      if (r === route) loading = false;
    }
  }

  /** The list an item shows in: the ranked feed or what waits. */
  function listOf(item: Item): Item[] {
    return waiting?.items.some((i) => i.id === item.id) ? waiting.items : items;
  }

  /** Shows the mark at once, sends it, and puts the item back if kite says no. */
  async function act(item: Item, mark: Mark, words?: string) {
    const list = listOf(item);
    const before = item;
    const at = list.findIndex((i) => i.id === item.id);
    const after = applyMark(item, mark);
    if (belongs(route.view, after)) list[at] = after;
    else list.splice(at, 1);
    try {
      const kept = await api.mark(item.id, mark);
      const now = list.findIndex((i) => i.id === item.id);
      if (now >= 0) list[now] = kept;
      void counts.load();
      if (words) toast(words, { action: { label: 'Undo', run: () => void undo(list, before, mark, at) } });
    } catch (e) {
      put(list, before, at);
      toast(`Couldn't change that: ${problem(e)}`, { tone: 'problem' });
    }
  }

  async function undo(list: Item[], before: Item, mark: Mark, at: number) {
    try {
      const kept = await api.mark(before.id, undoOf(before, mark));
      put(list, kept, at);
      void counts.load();
    } catch (e) {
      toast(`Couldn't undo that: ${problem(e)}`, { tone: 'problem' });
    }
  }

  /** Puts an item back where it was, or replaces it if it's still there. */
  function put(list: Item[], item: Item, at: number) {
    const now = list.findIndex((i) => i.id === item.id);
    if (now >= 0) list[now] = item;
    else if (belongs(route.view, item)) list.splice(Math.min(at, list.length), 0, item);
  }

  /** Sends a ranked item back to wait for the next analysis. */
  async function again(item: Item) {
    try {
      const kept = await api.analyzeAgain(item.id);
      items = items.filter((i) => i.id !== item.id);
      if (waiting) {
        waiting.items = [kept, ...waiting.items];
        waiting.count += 1;
      }
      toast('It waits for the next analysis');
    } catch (e) {
      toast(`Couldn't send it back: ${problem(e)}`, { tone: 'problem' });
    }
  }

  /** Why the new items wait, in a line. */
  const note = $derived.by(() => {
    if (!waiting) return '';
    if (waiting.why === 'none')
      return 'Nothing analyzes yet, so these show newest first. Set up an API under Settings, Analysis, or let an agent analyze over MCP.';
    if (waiting.why === 'limit')
      return `Today's analysis limit of ${waiting.daily_items} items is used up; these wait for tomorrow.`;
    return 'The next analysis takes these.';
  });

  $effect(() => {
    void route;
    void source;
    void interest;
    void analyzed;
    items = [];
    void load(false);
  });

  $effect(() => {
    if (route.view !== 'all' || sources.length) return;
    api.sources().then(
      (list) => (sources = list.sources),
      () => {
        // The filter still works without names; leave it at every source.
      },
    );
  });
</script>

<div class="page">
  <PageHeader size="lg" title={heading[0]} description={heading[1]}>
    {#snippet actions()}
      <Button variant="ghost" label="Refresh" onclick={() => void load(false)}>
        {#snippet icon()}<Icon name="refresh" />{/snippet}
      </Button>
    {/snippet}
  </PageHeader>

  {#if route.view === 'all'}
    <div class="filters">
      <Select label="Source" options={sourceOptions} bind:value={source} />
      <Select label="Interest" options={interestOptions} bind:value={interest} />
      <Select label="Analyzed" options={ANALYZED} bind:value={analyzed} />
    </div>
  {/if}

  {#if error}
    <EmptyState title="Couldn't load this feed" description={error}>
      {#snippet action()}<Button onclick={() => void load(false)}>Try again</Button>{/snippet}
    </EmptyState>
  {:else if loading && items.length === 0}
    <SkeletonRows count={6} leading="media" description />
  {:else if items.length === 0 && !waiting?.count}
    <EmptyState
      title="Nothing here yet"
      description={route.view === 'today'
        ? 'Items show up here once kite has read your sources and analyzed them.'
        : route.view === 'all' && (source || interest || analyzed !== 'any')
          ? 'Nothing matches these filters.'
          : 'New items show up here as kite reads your sources.'}
    >
      {#snippet icon()}<Icon name="inbox" size="lg" />{/snippet}
    </EmptyState>
  {:else}
    <div class="list">
      {#each items as item (item.id)}
        <ItemRow {item} onopen={() => !item.read && void act(item, { read: true })}>
          {#snippet actions()}
            <ItemActions
              {item}
              onmark={(mark, words) => void act(item, mark, words)}
              onagain={route.view === 'today' ? () => void again(item) : undefined}
            />
          {/snippet}
        </ItemRow>
      {/each}
    </div>
    {#if waiting && waiting.count > 0}
      <ListGroup title="New, not analyzed yet" count={waiting.count} bind:collapsed={folded}>
        <p class="note">{note}</p>
        <div class="list">
          {#each waiting.items as item (item.id)}
            <ItemRow {item} onopen={() => !item.read && void act(item, { read: true })}>
              {#snippet actions()}
                <ItemActions {item} onmark={(mark, words) => void act(item, mark, words)} />
              {/snippet}
            </ItemRow>
          {/each}
        </div>
        {#if waiting.count > waiting.items.length}
          <p class="note">The newest {waiting.items.length} of {waiting.count}. All has the rest.</p>
        {/if}
      </ListGroup>
    {/if}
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
  /* mica's lists sit 16px in from the page's sides. */
  .list {
    padding: 0 var(--mica-space-4);
  }
  .filters {
    display: flex;
    flex-wrap: wrap;
    gap: var(--mica-space-2);
    margin-bottom: var(--mica-space-3);
  }
  .note {
    margin: var(--mica-space-2) 0;
    color: var(--mica-on-surface-variant);
    font: var(--mica-type-body-medium);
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
  }
</style>
