<script lang="ts">
  // Your interests, as a list you rank. Drag a row by its handle (or press
  // Space on the handle, then ↑ or ↓) to move it: the top one counts most
  // when Today is ordered. Switch one off and items for it aren't analyzed,
  // it leaves Today, and no ideas are made for it. A name opens its feed.
  import { tick } from 'svelte';
  import { Button, DragHandle, EmptyState, Icon, ListGroup, ListRow, PageHeader, SkeletonRows, Switch, toast } from 'mica';
  import { api, problem } from '../lib/api';
  import type { CountsStore } from '../lib/counts.svelte';
  import { href, type Route } from '../lib/route';
  import type { Router } from '../lib/router.svelte';
  import { moved } from '../lib/rank';
  import type { Interest } from '../lib/types';
  import InterestDialog from './InterestDialog.svelte';

  let { counts, router }: { counts: CountsStore; router: Router } = $props();

  let list = $state<Interest[] | null>(null);
  let error = $state<string | null>(null);
  let editing = $state<Interest | null>(null);
  let dialog = $state(false);
  let box: HTMLElement | undefined = $state();
  /** A row being dragged with the pointer: how far it moved and where it would land. */
  let drag = $state<{ id: string; y: number; dy: number; index: number } | null>(null);
  /** A row picked up from the keyboard, and the order before it was. */
  let held = $state<{ id: string; before: Interest[] } | null>(null);

  const rowId = (id: string) => `interest-${id}`;
  const feed = (i: Interest): Route => ({ page: 'feed', view: 'interest', interest: i.id });

  async function load() {
    error = null;
    try {
      list = (await api.interests()).interests;
    } catch (e) {
      error = problem(e);
    }
  }
  void load();

  /** Saves the order shown; puts the old one back if kite says no. */
  async function rank(next: Interest[], before: Interest[]) {
    list = next;
    try {
      list = (await api.rankInterests(next.map((i) => i.id))).interests;
      void counts.load();
    } catch (e) {
      list = before;
      toast(`Couldn't save the order: ${problem(e)}`, { tone: 'problem' });
    }
  }

  function replace(i: Interest) {
    if (!list) return;
    const at = list.findIndex((x) => x.id === i.id);
    if (at >= 0) list[at] = i;
    else list.push(i);
    void counts.load();
  }

  async function flip(i: Interest, on: boolean) {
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

  /** Where the pointer would drop the row, counting the other rows. */
  function dropIndex(id: string, y: number): number {
    const rows = [...(box?.querySelectorAll<HTMLElement>('li.interest-row') ?? [])].filter((r) => r.id !== rowId(id));
    let n = 0;
    for (const r of rows) {
      const b = r.getBoundingClientRect();
      if (y > b.top + b.height / 2) n++;
    }
    return n;
  }

  function grab(e: PointerEvent, i: Interest) {
    if (e.button !== 0 || !list) return;
    e.preventDefault();
    (e.currentTarget as HTMLElement).setPointerCapture?.(e.pointerId);
    drag = { id: i.id, y: e.clientY, dy: 0, index: list.indexOf(i) };
  }

  function follow(e: PointerEvent) {
    if (!drag) return;
    drag.dy = e.clientY - drag.y;
    drag.index = dropIndex(drag.id, e.clientY);
  }

  function drop() {
    const d = drag;
    drag = null;
    if (!d || !list) return;
    const next = moved(list, d.id, d.index);
    if (next !== list) void rank(next, list);
  }

  async function focusHandle(id: string) {
    await tick();
    box?.querySelector<HTMLElement>(`#${CSS.escape(rowId(id))} .mica-drag-handle`)?.focus();
  }

  function step(i: Interest, direction: string) {
    if (!list) return;
    const at = list.findIndex((x) => x.id === i.id);
    const to = direction === 'up' ? at - 1 : direction === 'down' ? at + 1 : at;
    const next = moved(list, i.id, to);
    if (next === list) return;
    list = next;
    void focusHandle(i.id);
  }

  function release() {
    const h = held;
    held = null;
    if (!h || !list) return;
    if (list.some((x, n) => x.id !== h.before[n]?.id)) void rank(list, h.before);
  }

  function revert() {
    const h = held;
    held = null;
    if (h) {
      list = h.before;
      void focusHandle(h.id);
    }
  }

  const onCount = $derived(list?.filter((i) => i.on).length ?? 0);
</script>

<div class="page">
  <PageHeader size="lg"
    title="Interests"
    description="Drag them into order. The top one counts most in Today. Analysis reads each one's why to judge what fits."
  >
    {#snippet actions()}
      <Button variant="primary" onclick={() => edit(null)} disabled={!list}>
        {#snippet icon()}<Icon name="plus" />{/snippet}
        Add interest
      </Button>
    {/snippet}
  </PageHeader>

  {#if error}
    <EmptyState title="Couldn't load interests" description={error}>
      {#snippet action()}<Button onclick={() => void load()}>Try again</Button>{/snippet}
    </EmptyState>
  {:else if !list}
    <SkeletonRows count={4} description />
  {:else if list.length === 0}
    <EmptyState title="No interests yet" description="Add the things you follow, and why each matters to you.">
      {#snippet icon()}<Icon name="target" size="lg" />{/snippet}
      {#snippet action()}<Button variant="primary" onclick={() => edit(null)}>Add interest</Button>{/snippet}
    </EmptyState>
  {:else}
    <div class="list" bind:this={box}>
      <ListGroup title="Ranked" count={list.length} collapsible={false}>
        {#snippet actions()}<span class="on">{onCount} on</span>{/snippet}
        {#each list as i, n (i.id)}
          <ListRow
            id={rowId(i.id)}
            class={['interest-row', drag?.id === i.id && 'dragging']}
            href={href(feed(i))}
            onclick={router.link(feed(i))}
            muted={!i.on}
            selected={drag?.id === i.id || held?.id === i.id}
            current={false}
            style={drag?.id === i.id ? `transform: translateY(${drag.dy}px); z-index: 1` : undefined}
          >
            {#snippet leading()}<span class="rank" aria-label="Rank {n + 1}">{n + 1}</span>{/snippet}
            {i.name}
            {#snippet description()}
              {#if i.why}<span class="why">{i.why}</span>{:else}<span class="no-why">Add why it matters</span>{/if}
            {/snippet}
            {#snippet end()}
              <Switch size="sm" checked={i.on} aria-label="{i.name} on" onchange={(on) => void flip(i, on)} />
              <Button variant="ghost" size="sm" label="Change {i.name}" onclick={() => edit(i)}>
                {#snippet icon()}<Icon name="edit" size="sm" />{/snippet}
              </Button>
              <DragHandle
                label="Move {i.name}"
                onpointerdown={(e) => grab(e, i)}
                onpointermove={follow}
                onpointerup={drop}
                onpointercancel={() => (drag = null)}
                ongrab={() => (held = list && { id: i.id, before: list })}
                onstep={(d) => step(i, d)}
                onrelease={release}
                onrevert={revert}
              />
            {/snippet}
          </ListRow>
        {/each}
      </ListGroup>
    </div>
  {/if}
</div>

<InterestDialog
  bind:open={dialog}
  interest={editing}
  onsaved={replace}
  onremoved={(id) => {
    if (list) list = list.filter((x) => x.id !== id);
    void counts.load();
  }}
/>

<style>
  .page {
    max-width: var(--feed-width);
    margin: 0 auto;
    padding: var(--mica-space-4);
  }
  /* mica's lists sit 16px in from the page's sides. */
  .list {
    padding: var(--mica-space-2) var(--mica-space-4) 0;
  }
  @media (max-width: 760px) {
    .page {
      padding: var(--mica-space-2) 0;
    }
  }
  .on {
    color: var(--mica-on-surface-variant);
    font-size: var(--mica-font-size-sm);
  }
  .rank {
    display: inline-block;
    min-width: 1.5em;
    color: var(--mica-on-surface-variant);
    font-variant-numeric: tabular-nums;
    text-align: right;
  }
  .why {
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  .no-why {
    color: var(--mica-warning-text, var(--mica-on-surface-variant));
  }
  /* The row in your hand sits above the others, solid, so they show
     through only where it isn't. */
  .list :global(.interest-row.dragging) {
    position: relative;
    background: var(--mica-surface-container);
    box-shadow: var(--mica-elevation-2);
  }
  /* The row follows the pointer; nothing else should move under it. */
  .list :global(.interest-row .mica-drag-handle) {
    touch-action: none;
  }
</style>
