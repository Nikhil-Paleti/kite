<script lang="ts">
  // The places kite reads: how each last went, when it reads again, and
  // ways to read one now, pause it, change it or add another.
  import { Button, EmptyState, Icon, PageHeader, RelativeTime, SkeletonRows, Switch, toast } from 'mica';
  import { api, problem } from '../lib/api';
  import type { CountsStore } from '../lib/counts.svelte';
  import { kindName } from '../lib/sources';
  import type { Source, SourcesList } from '../lib/types';
  import SourceDialog from './SourceDialog.svelte';

  let { counts }: { counts: CountsStore } = $props();

  let data = $state<SourcesList | null>(null);
  let error = $state<string | null>(null);
  let editing = $state<Source | null>(null);
  let dialog = $state(false);
  let reading = $state<number | null>(null);

  async function load() {
    error = null;
    try {
      data = await api.sources();
    } catch (e) {
      error = problem(e);
    }
  }
  void load();

  function interestName(id: string | null): string {
    if (!id) return 'every interest';
    return counts.interestName(id) ?? id;
  }

  function replace(s: Source) {
    if (!data) return;
    const at = data.sources.findIndex((x) => x.id === s.id);
    if (at >= 0) data.sources[at] = s;
    else data.sources.push(s);
  }

  async function readNow(s: Source) {
    reading = s.id;
    try {
      const after = await api.runSource(s.id);
      replace(after);
      toast(after.last.ok ? `${s.name}: ${after.last.message}` : `${s.name} failed: ${after.last.message}`, {
        tone: after.last.ok ? 'normal' : 'problem',
      });
      void counts.load();
    } catch (e) {
      toast(`Couldn't read it: ${problem(e)}`, { tone: 'problem' });
    } finally {
      reading = null;
    }
  }

  async function setEnabled(s: Source, on: boolean) {
    try {
      replace(await api.changeSource(s.id, { enabled: on }));
    } catch (e) {
      toast(`Couldn't change it: ${problem(e)}`, { tone: 'problem' });
      await load();
    }
  }

  function edit(s: Source | null) {
    editing = s;
    dialog = true;
  }
</script>

<div class="page">
  <PageHeader title="Sources" description="Where kite looks for new things, and how often.">
    {#snippet actions()}
      <Button variant="primary" onclick={() => edit(null)} disabled={!data}>
        {#snippet icon()}<Icon name="plus" />{/snippet}
        Add source
      </Button>
    {/snippet}
  </PageHeader>

  {#if error}
    <EmptyState title="Couldn't load sources" description={error}>
      {#snippet action()}<Button onclick={() => void load()}>Try again</Button>{/snippet}
    </EmptyState>
  {:else if !data}
    <SkeletonRows count={4} description end />
  {:else if data.sources.length === 0}
    <EmptyState title="No sources yet" description="Add a feed, Hacker News, Hugging Face papers or a YouTube search.">
      {#snippet icon()}<Icon name="layers" size="lg" />{/snippet}
      {#snippet action()}<Button variant="primary" onclick={() => edit(null)}>Add source</Button>{/snippet}
    </EmptyState>
  {:else}
    <ul class="list">
      {#each data.sources as s (s.id)}
        <li class="source" class:off={!s.enabled}>
          <div class="main">
            <button type="button" class="name" onclick={() => edit(s)}>{s.name === s.kind ? kindName(s.kind) : s.name}</button>
            <p class="meta">
              {kindName(s.kind)} · for {interestName(s.interest_id)} · every {s.every_minutes} min
            </p>
            <p class="status" class:bad={s.last.ok === false}>
              {#if s.last.at === null}
                Not read yet
              {:else}
                <Icon name={s.last.ok ? 'check' : 'close'} size="sm" />
                <RelativeTime value={s.last.at} />: {s.last.message || (s.last.ok ? 'read' : 'failed')}
                {#if s.fails > 1}({s.fails} failures in a row){/if}
              {/if}
            </p>
          </div>
          <div class="end">
            <Button
              variant="ghost"
              size="sm"
              label="Read now"
              loading={reading === s.id}
              disabled={!s.enabled}
              onclick={() => void readNow(s)}
            >
              {#snippet icon()}<Icon name="refresh" size="sm" />{/snippet}
            </Button>
            <Switch size="sm" checked={s.enabled} aria-label="Read {s.name}" onchange={(on) => void setEnabled(s, on)} />
          </div>
        </li>
      {/each}
    </ul>
    {#if data.kinds.some((k) => k.kind === 'youtube_search')}
      <p class="note">YouTube searches today: {data.youtube_calls_today}.</p>
    {/if}
  {/if}
</div>

{#if data}
  <SourceDialog
    bind:open={dialog}
    source={editing}
    kinds={data.kinds}
    interests={counts.current?.interests ?? []}
    onsaved={(s) => {
      replace(s);
      toast(editing ? 'Source saved' : 'Source added; kite reads it shortly');
    }}
    onremoved={(id) => {
      if (data) data.sources = data.sources.filter((x) => x.id !== id);
      toast('Source deleted; its items stay');
    }}
  />
{/if}

<style>
  .page {
    max-width: var(--feed-width);
    margin: 0 auto;
    padding: var(--mica-space-4);
  }
  .list {
    list-style: none;
    margin: 0;
    padding: 0;
    background: var(--mica-surface);
    border: 1px solid var(--mica-line);
    border-radius: var(--mica-radius-lg);
  }
  .source {
    display: flex;
    gap: var(--mica-space-3);
    align-items: center;
    padding: var(--mica-space-3) var(--mica-space-4);
  }
  .source + .source {
    border-top: 1px solid var(--mica-line);
  }
  .off .main {
    opacity: 0.6;
  }
  .main {
    flex: 1;
    min-width: 0;
  }
  .name {
    font-weight: 600;
    color: var(--mica-text);
    text-align: start;
  }
  .name:hover {
    text-decoration: underline;
  }
  .meta,
  .status,
  .note {
    margin: 0;
    color: var(--mica-text-3);
    font-size: var(--mica-font-size-sm);
  }
  .status {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--mica-space-1);
  }
  .bad {
    color: var(--mica-danger-text);
  }
  .end {
    display: flex;
    align-items: center;
    gap: var(--mica-space-2);
  }
  .note {
    padding: var(--mica-space-3) var(--mica-space-1);
  }
  @media (max-width: 760px) {
    .page {
      padding: var(--mica-space-2);
    }
  }
</style>
