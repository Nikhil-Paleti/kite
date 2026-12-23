<script lang="ts">
  // Sources kite pulls, and agents fill: how often, how each last went, when
  // the next pull is, and ways to pull one now, pause it, change it or add
  // another.
  import { Badge, Button, EmptyState, Icon, RelativeTime, SkeletonRows, Subhead, Switch, toast } from 'mica';
  import { api, problem } from '../lib/api';
  import type { CountsStore } from '../lib/counts.svelte';
  import { addable, everyWords, kindName, pulled } from '../lib/sources';
  import type { Interest, Source, SourcesList } from '../lib/types';
  import SourceDialog from './SourceDialog.svelte';

  let {
    counts,
    title = 'Sources',
    only,
    kinds: allowed,
    empty = 'Add a feed, Hacker News, Hugging Face papers, a YouTube search or an agent.',
    href,
    onopen,
  }: {
    counts: CountsStore;
    title?: string;
    /** Which sources to list; all of them when left out. */
    only?: (s: Source) => boolean;
    /** The kinds Add offers; all of them when left out. */
    kinds?: string[];
    /** What to say when there are none. */
    empty?: string;
    /** A source's own page, and how to go there. */
    href: (s: Source) => string;
    onopen: (s: Source, e: MouseEvent) => void;
  } = $props();



  let data = $state<SourcesList | null>(null);
  let error = $state<string | null>(null);
  let dialog = $state(false);
  let interests = $state<Interest[]>([]);
  let reading = $state<number | null>(null);

  const shown = $derived(data ? (only ? data.sources.filter(only) : data.sources) : []);
  const kinds = $derived(
    data
      ? data.kinds.filter((k) => addable(k.kind) && (!allowed || allowed.includes(k.kind)))
      : [],
  );

  async function load() {
    error = null;
    try {
      data = await api.sources();
    } catch (e) {
      error = problem(e);
    }
    // The form can do without them; it says so.
    api.interests().then(
      (list) => (interests = list.interests),
      () => (interests = []),
    );
  }
  void load();

  function feeds(s: Source): string {
    if (s.all_interests) return 'every interest';
    if (!s.interests.length) return 'no interest';
    return s.interests.map((id) => counts.interestName(id) ?? id).join(', ');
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
      toast(`Couldn't pull it: ${problem(e)}`, { tone: 'problem' });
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

</script>

<section class="sources">
  <Subhead class="sources-head" {title}>
    {#snippet actions()}
      <Button size="sm" onclick={() => (dialog = true)} disabled={!data}>
        {#snippet icon()}<Icon name="plus" size="sm" />{/snippet}
        Add source
      </Button>
    {/snippet}
  </Subhead>

  {#if error}
    <EmptyState title="Couldn't load sources" description={error}>
      {#snippet action()}<Button onclick={() => void load()}>Try again</Button>{/snippet}
    </EmptyState>
  {:else if !data}
    <SkeletonRows count={4} description end />
  {:else if shown.length === 0}
    <EmptyState variant="inline" title="No sources here yet" description={empty} />
  {:else}
    <ul class="list">
      {#each shown as s (s.id)}
        <li class="source" class:off={!s.enabled}>
          <div class="main">
            <a class="name" href={href(s)} onclick={(e) => onopen(s, e)}>{s.name === s.kind ? kindName(s.kind) : s.name}</a>
            <p class="meta">
              {kindName(s.kind)} · for {feeds(s)}{#if s.kind !== 'shared'} · {everyWords(s.every_minutes)}{/if}
            </p>
            <p class="status" class:bad={s.last.ok === false}>
              {#if s.last.at === null}
                Not read yet
              {:else}
                <Icon name={s.last.ok ? 'check' : 'close'} size="sm" />
                {s.last.message || (s.last.ok ? 'read' : 'failed')} · <RelativeTime value={s.last.at} />
                {#if s.fails > 1}({s.fails} failures in a row){/if}
              {/if}
              {#if s.late}<Badge color="warn" size="sm">Late</Badge>{/if}
            </p>
            {#if s.kind === 'shared'}
              <p class="meta">Links you share land here.</p>
            {:else if s.enabled && pulled(s.kind)}
              <p class="meta">Next pull <RelativeTime value={s.next_at} /></p>
            {:else if s.enabled}
              <p class="meta">An agent sends its items over MCP.</p>
            {/if}
          </div>
          <div class="end">
            {#if pulled(s.kind)}
              <Button
                variant="ghost"
                size="sm"
                label="Pull now"
                loading={reading === s.id}
                disabled={!s.enabled}
                onclick={() => void readNow(s)}
              >
                {#snippet icon()}<Icon name="refresh" size="sm" />{/snippet}
              </Button>
            {/if}
            {#if s.kind !== 'shared'}
              <Switch size="sm" checked={s.enabled} aria-label="Read {s.name}" onchange={(on) => void setEnabled(s, on)} />
            {/if}
          </div>
        </li>
      {/each}
    </ul>
    {#if shown.some((k) => k.kind === 'youtube_search')}
      <p class="note">YouTube searches today: {data.youtube_calls_today}.</p>
    {/if}
  {/if}
</section>

{#if data}
  <SourceDialog
    bind:open={dialog}
    {kinds}
    {interests}
    onsaved={(s) => {
      replace(s);
      toast(s.kind === 'agent' ? 'Source added; an agent can send items to it now' : 'Source added; kite pulls it shortly');
    }}
  />
{/if}

<style>
  /* On a phone the page has no side margin, so the header keeps the rows'. */
  @media (max-width: 760px) {
    :global(.sources-head) {
      padding-inline: var(--mica-space-4);
    }
  }
  .list {
    list-style: none;
    margin: 0;
    padding: 0;
    border-block: 1px solid var(--mica-outline-variant);
  }
  .source {
    display: flex;
    gap: var(--mica-space-3);
    align-items: center;
    padding: var(--mica-space-3) var(--mica-space-4);
  }
  .source + .source {
    border-top: 1px solid var(--mica-outline-variant);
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
    color: var(--mica-on-surface);
    text-align: start;
  }
  .name {
    text-decoration: none;
  }
  .name:hover {
    text-decoration: underline;
  }
  .meta,
  .status,
  .note {
    margin: 0;
    color: var(--mica-on-surface-variant);
    font-size: var(--mica-font-size-sm);
  }
  .status {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--mica-space-1);
  }
  .bad {
    color: var(--mica-error);
  }
  .end {
    display: flex;
    align-items: center;
    gap: var(--mica-space-2);
  }
  .note {
    padding: var(--mica-space-3) var(--mica-space-1);
  }
</style>
