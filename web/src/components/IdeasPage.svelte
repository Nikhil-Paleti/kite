<script lang="ts">
  // Ideas kite (or your scheduled agent) made from a week of each interest:
  // send one to slate as a task, or set it aside.
  import { Button, EmptyState, Icon, LinkChip, PageHeader, RelativeTime, SegmentedControl, SkeletonRows, toast } from 'mica';
  import { api, HttpError, problem } from '../lib/api';
  import type { CountsStore } from '../lib/counts.svelte';
  import type { Idea, IdeaState } from '../lib/types';

  let { counts }: { counts: CountsStore } = $props();

  const STATES = [
    { value: 'open' as const, label: 'Open' },
    { value: 'sent' as const, label: 'Sent' },
    { value: 'dismissed' as const, label: 'Set aside' },
  ];

  let which = $state<IdeaState>('open');
  let ideas = $state<Idea[]>([]);
  let loading = $state(true);
  let error = $state<string | null>(null);
  let busy = $state<number | null>(null);
  let making = $state(false);

  async function load() {
    const w = which;
    loading = true;
    error = null;
    try {
      const got = await api.ideas(w);
      if (w === which) ideas = got;
    } catch (e) {
      if (w === which) error = problem(e);
    } finally {
      if (w === which) loading = false;
    }
  }

  $effect(() => {
    void which;
    ideas = [];
    void load();
  });

  async function send(idea: Idea) {
    busy = idea.id;
    try {
      const sent = await api.sendIdea(idea.id);
      ideas = ideas.filter((i) => i.id !== idea.id);
      toast(sent.task ? `Sent to slate as ${sent.task}` : 'Sent to slate');
      void counts.load();
    } catch (e) {
      toast(`Couldn't send it: ${problem(e)}`, { tone: 'problem' });
    } finally {
      busy = null;
    }
  }

  async function setAside(idea: Idea, on: boolean) {
    busy = idea.id;
    try {
      await api.dismissIdea(idea.id, on);
      ideas = ideas.filter((i) => i.id !== idea.id);
      void counts.load();
      toast(on ? 'Set aside' : 'Back in Open', {
        action: { label: 'Undo', run: () => void api.dismissIdea(idea.id, !on).then(load, () => {}) },
      });
    } catch (e) {
      toast(`Couldn't change it: ${problem(e)}`, { tone: 'problem' });
    } finally {
      busy = null;
    }
  }

  async function makeNow() {
    making = true;
    try {
      const { last_run } = await api.makeIdeas();
      if (last_run && !last_run.ok) toast(`Couldn't make ideas: ${last_run.message}`, { tone: 'problem' });
      else toast(last_run?.message || 'Ideas made');
      which = 'open';
      await load();
      void counts.load();
    } catch (e) {
      // 400: kite doesn't make ideas itself in this scoring mode.
      toast(e instanceof HttpError && e.status === 400 ? e.message : `Couldn't make ideas: ${problem(e)}`, {
        tone: 'problem',
      });
    } finally {
      making = false;
    }
  }
</script>

<div class="page">
  <PageHeader title="Ideas" description="Things to try, made each week from what you follow.">
    {#snippet actions()}
      <Button loading={making} onclick={() => void makeNow()}>Make ideas now</Button>
    {/snippet}
    {#snippet below()}
      <SegmentedControl label="Show" options={STATES} bind:value={which} size="sm" />
    {/snippet}
  </PageHeader>

  {#if error}
    <EmptyState title="Couldn't load ideas" description={error}>
      {#snippet action()}<Button onclick={() => void load()}>Try again</Button>{/snippet}
    </EmptyState>
  {:else if loading && ideas.length === 0}
    <SkeletonRows count={3} description />
  {:else if ideas.length === 0}
    <EmptyState
      title={which === 'open' ? 'No open ideas' : which === 'sent' ? 'Nothing sent yet' : 'Nothing set aside'}
      description={which === 'open'
        ? 'Ideas show up here each week, made by your scheduled agent or by kite through your API.'
        : undefined}
    >
      {#snippet icon()}<Icon name="lightbulb" size="lg" />{/snippet}
    </EmptyState>
  {:else}
    <div class="list">
      {#each ideas as idea (idea.id)}
        <article class="idea">
          <p class="meta">
            <span>{idea.interest.name ?? idea.interest.id}</span>
            <span aria-hidden="true">·</span>
            <RelativeTime value={idea.created_at} />
            <span aria-hidden="true">·</span>
            <span>by {idea.made_by}</span>
            {#if idea.task}<span aria-hidden="true">·</span><span>sent as {idea.task}</span>{/if}
          </p>
          <h2>{idea.title}</h2>
          <p class="body">{idea.body}</p>
          {#if idea.items.length}
            <div class="items">
              {#each idea.items as item (item.id)}
                <LinkChip href={item.link} label={item.title} />
              {/each}
            </div>
          {/if}
          {#if which !== 'sent'}
            <div class="actions">
              {#if which === 'open'}
                <Button variant="primary" size="sm" loading={busy === idea.id} onclick={() => void send(idea)}>
                  Send to slate
                </Button>
                <Button size="sm" disabled={busy === idea.id} onclick={() => void setAside(idea, true)}>Set aside</Button>
              {:else}
                <Button size="sm" disabled={busy === idea.id} onclick={() => void setAside(idea, false)}>Bring back</Button>
              {/if}
            </div>
          {/if}
        </article>
      {/each}
    </div>
  {/if}
</div>

<style>
  .page {
    max-width: var(--feed-width);
    margin: 0 auto;
    padding: var(--mica-space-4);
  }
  .list {
    display: flex;
    flex-direction: column;
    gap: var(--mica-space-3);
  }
  .idea {
    display: flex;
    flex-direction: column;
    gap: var(--mica-space-2);
    padding: var(--mica-space-4);
    background: var(--mica-surface);
    border: 1px solid var(--mica-line);
    border-radius: var(--mica-radius-lg);
  }
  h2 {
    margin: 0;
    font-size: var(--mica-font-size-xl);
  }
  .meta {
    display: flex;
    flex-wrap: wrap;
    gap: var(--mica-space-1);
    margin: 0;
    color: var(--mica-text-3);
    font-size: var(--mica-font-size-sm);
  }
  .body {
    margin: 0;
    white-space: pre-wrap;
    color: var(--mica-text-2);
  }
  .items {
    display: flex;
    flex-wrap: wrap;
    gap: var(--mica-space-1);
  }
  .actions {
    display: flex;
    gap: var(--mica-space-2);
  }
  @media (max-width: 760px) {
    .page {
      padding: var(--mica-space-2);
    }
  }
</style>
