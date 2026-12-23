<script lang="ts">
  // One source: change its name, what it reads, how often and which
  // interests it feeds; switch it on or off, pull it now, see how the last
  // pull went and what it found lately, or delete it.
  import { Badge, Button, EmptyState, Icon, PageHeader, RelativeTime, SkeletonRows, Subhead, Switch, toast } from 'mica';
  import { api, problem } from '../lib/api';
  import type { CountsStore } from '../lib/counts.svelte';
  import type { Router } from '../lib/router.svelte';
  import { href } from '../lib/route';
  import { bodyOf, everyWords, formOf, kindName, pulled, sharedWords, type SourceForm } from '../lib/sources';
  import type { Interest, Item, Source, SourceKind } from '../lib/types';
  import ItemRow from './ItemRow.svelte';
  import LinkDialog from './LinkDialog.svelte';
  import SourceFields from './SourceFields.svelte';

  let { id, counts, router }: { id: number; counts: CountsStore; router: Router } = $props();

  const RECENT = 10;
  let source = $state<Source | null>(null);
  let kind = $state<SourceKind | undefined>(undefined);
  let interests = $state<Interest[]>([]);
  let recent = $state<Item[]>([]);
  let form = $state<SourceForm | null>(null);
  let error = $state<string | null>(null);
  let missing = $state(false);
  let formError = $state<string | null>(null);
  let saving = $state(false);
  let pulling = $state(false);
  let confirming = $state(false);

  const agent = $derived(source?.kind === 'agent');
  const shared = $derived(source?.kind === 'shared');
  // A bookmark that sends the page you're on to kite's share page.
  const bookmarklet = `javascript:(()=>{window.open('${location.origin}/share?url='+encodeURIComponent(location.href)+'&title='+encodeURIComponent(document.title),'_blank')})()`;
  const shortcutUrl = `${location.origin}/share?url=`;
  let adding = $state(false);
  const back = { page: 'sources' } as const;

  async function load(at: number) {
    error = null;
    missing = false;
    try {
      const [list, mine] = await Promise.all([api.sources(), api.interests().catch(() => ({ interests: [] }))]);
      if (at !== id) return;
      const s = list.sources.find((x) => x.id === at);
      if (!s) {
        missing = true;
        return;
      }
      kind = list.kinds.find((k) => k.kind === s.kind);
      interests = mine.interests;
      show(s);
      void items(at);
    } catch (e) {
      if (at === id) error = problem(e);
    }
  }

  async function items(at: number) {
    // Optional: the page works without them.
    api.feed({ view: 'all', source: at, limit: RECENT }).then(
      (found) => at === id && (recent = found),
      () => (recent = []),
    );
  }

  function show(s: Source) {
    source = s;
    form = formOf(s, kind);
    formError = null;
    confirming = false;
  }

  async function save(e: SubmitEvent) {
    e.preventDefault();
    if (!source || !form) return;
    const out = bodyOf(form, false);
    if ('problem' in out) {
      formError = out.problem;
      return;
    }
    saving = true;
    formError = null;
    try {
      show(await api.changeSource(source.id, out.body));
      toast('Source saved');
    } catch (err) {
      formError = problem(err);
    } finally {
      saving = false;
    }
  }

  async function setEnabled(on: boolean) {
    if (!source) return;
    try {
      show(await api.changeSource(source.id, { enabled: on }));
    } catch (e) {
      toast(`Couldn't change it: ${problem(e)}`, { tone: 'problem' });
    }
  }

  async function pull() {
    if (!source) return;
    pulling = true;
    try {
      const after = await api.runSource(source.id);
      show(after);
      void items(after.id);
      void counts.load();
      toast(after.last.ok ? after.last.message : `It failed: ${after.last.message}`, {
        tone: after.last.ok ? 'normal' : 'problem',
      });
    } catch (e) {
      toast(`Couldn't pull it: ${problem(e)}`, { tone: 'problem' });
    } finally {
      pulling = false;
    }
  }

  async function remove() {
    if (!source) return;
    if (!confirming) {
      confirming = true;
      return;
    }
    try {
      await api.removeSource(source.id);
      toast('Source deleted; its items stay');
      router.go(back);
    } catch (e) {
      toast(`Couldn't delete it: ${problem(e)}`, { tone: 'problem' });
    }
  }

  $effect(() => {
    source = null;
    form = null;
    recent = [];
    void load(id);
  });
</script>

<div class="page">
  <Button variant="ghost" size="sm" href={href(back)} onclick={router.link(back)}>
    {#snippet icon()}<Icon name="sidebar" size="sm" />{/snippet}
    Sources
  </Button>

  {#if missing}
    <EmptyState title="No such source" description="It may have been deleted." />
  {:else if error}
    <EmptyState title="Couldn't load this source" description={error}>
      {#snippet action()}<Button onclick={() => void load(id)}>Try again</Button>{/snippet}
    </EmptyState>
  {:else if !source || !form}
    <SkeletonRows count={5} description />
  {:else}
    <PageHeader size="lg" class="flush" title={source.name === source.kind ? kindName(source.kind) : source.name} description={kind?.about}>
      {#snippet actions()}
        {#if shared}
          <Button variant="primary" onclick={() => (adding = true)}>
            {#snippet icon()}<Icon name="plus" size="sm" />{/snippet}
            Add link
          </Button>
        {:else if source && pulled(source.kind)}
          <Button loading={pulling} disabled={!source?.enabled} onclick={() => void pull()}>
            {#snippet icon()}<Icon name="refresh" size="sm" />{/snippet}
            Pull now
          </Button>
        {/if}
        {#if !shared}
          <Switch checked={source?.enabled ?? false} onchange={(on) => void setEnabled(on)}>On</Switch>
        {/if}
      {/snippet}
    </PageHeader>

    <section class="status" aria-label="How it's going">
      <p>
        {kindName(source.kind)}{#if !shared} · {everyWords(source.every_minutes)}{/if}
        {#if source.late}<Badge color="warn" size="sm">Late</Badge>{/if}
      </p>
      <p class:bad={source.last.ok === false}>
        {#if source.last.at === null}
          {shared ? 'Nothing shared yet.' : agent ? 'Nothing delivered yet.' : 'Not pulled yet.'}
        {:else}
          <Icon name={source.last.ok ? 'check' : 'close'} size="sm" />
          {shared ? 'Last link' : agent ? 'Last delivery' : 'Last pull'}: {source.last.message || (source.last.ok ? 'done' : 'failed')} ·
          <RelativeTime value={source.last.at} />
          {#if source.fails > 1}({source.fails} failures in a row){/if}
        {/if}
      </p>
      {#if shared}
        <p>Links you add here or share to kite land in this source. Sharing doesn't save them.</p>
      {:else if source.enabled && !agent}
        <p>Next pull <RelativeTime value={source.next_at} /></p>
      {:else if agent}
        <p>An agent sends this source's items over MCP with add_items, using source {source.id}.</p>
      {/if}
    </section>

    {#if shared}
      <section class="anywhere" aria-label="Share from anywhere">
        <Subhead title="Share from anywhere" />
        <p>
          <strong>On a computer:</strong> drag
          <a class="bookmarklet" href={bookmarklet} onclick={(e) => e.preventDefault()}>Add to kite</a>
          to your bookmarks bar. Press it on any page to send that page here.
        </p>
        <p>
          <strong>On Android:</strong> add kite to your Home Screen from Chrome's menu, and kite shows in the share
          sheet.
        </p>
        <p>
          <strong>On iPhone:</strong> make a shortcut that shows in the share sheet, takes URLs, and opens
          <code>{shortcutUrl}</code> followed by the Shortcut Input. To add without opening kite, see the iPhone
          steps in kite's docs/sharing.md.
        </p>
      </section>
    {/if}

    <form onsubmit={save}>
      <SourceFields bind:form {kind} {interests} />
      {#if formError}<p class="error" role="alert">{formError}</p>{/if}
      <div class="buttons">
        <Button variant="danger" onclick={() => void remove()}>
          {confirming ? 'Delete it (items stay)' : 'Delete'}
        </Button>
        <span class="gap"></span>
        <Button onclick={() => source && show(source)}>Undo changes</Button>
        <Button variant="primary" type="submit" loading={saving}>Save</Button>
      </div>
    </form>

    <Subhead title="Found lately" count={recent.length || undefined} />
    {#if recent.length === 0}
      <p class="hint">Nothing yet.</p>
    {:else}
      <div class="list">
        {#each recent as item (item.id)}
          <ItemRow {item} />
        {/each}
      </div>
    {/if}
  {/if}
</div>

<LinkDialog
  bind:open={adding}
  onadded={(out) => {
    toast(sharedWords(out));
    void load(id);
    void counts.load();
  }}
/>

<style>
  .page {
    max-width: var(--feed-width);
    margin: 0 auto;
    padding: var(--mica-space-4);
    display: flex;
    flex-direction: column;
    gap: var(--mica-space-4);
    align-items: stretch;
  }
  .page > :global(:first-child) {
    align-self: flex-start;
  }
  .status p,
  .hint {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--mica-space-1);
    margin: 0;
    color: var(--mica-on-surface-variant);
    font: var(--mica-type-body-medium);
  }
  .bad {
    color: var(--mica-error) !important;
  }
  .error {
    margin: var(--mica-space-2) 0 0;
    color: var(--mica-error);
  }
  .buttons {
    display: flex;
    gap: var(--mica-space-2);
    margin-top: var(--mica-space-4);
  }
  .gap {
    flex: 1;
  }
  /* mica's lists sit 16px in from the page's sides. */
  .list {
    padding: 0 var(--mica-space-4);
  }
  .anywhere p {
    margin: 0 0 var(--mica-space-2);
    color: var(--mica-on-surface-variant);
    font: var(--mica-type-body-medium);
  }
  .anywhere code {
    word-break: break-all;
  }
  .bookmarklet {
    display: inline-block;
    padding: 0 var(--mica-space-2);
    border: 1px solid var(--mica-outline-variant);
    border-radius: var(--mica-shape-extra-small);
    color: var(--mica-on-surface);
    font-weight: 600;
    text-decoration: none;
    cursor: grab;
  }
  @media (max-width: 760px) {
    .page {
      padding: var(--mica-space-2) var(--mica-space-3);
    }
  }
</style>
