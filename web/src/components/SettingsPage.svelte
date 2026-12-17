<script lang="ts">
  // Settings, a page at a time: kite's own, slate, scoring and ideas, then
  // one page per kind of source with its settings and its sources. Changes
  // on any page are saved together, all or nothing.
  import { Accordion, Button, EmptyState, Icon, NavItem, NavSection, PageHeader, RelativeTime, SkeletonRows, Subhead, toast } from 'mica';
  import { MediaQuery } from 'svelte/reactivity';
  import { api, problem } from '../lib/api';
  import type { CountsStore } from '../lib/counts.svelte';
  import type { Router } from '../lib/router.svelte';
  import { href } from '../lib/route';
  import { isAdvanced, patchOf, type Draft } from '../lib/settings';
  import { GENERAL, SOURCE_PAGES, pageById, sectionsOf, unplaced, type SettingsPage } from '../lib/settingsPages';
  import type { InterestsStatus, JobRun, ScoringStatus, Setting } from '../lib/types';
  import SettingField from './SettingField.svelte';
  import SourceList from './SourceList.svelte';

  let { counts, router, section }: { counts: CountsStore; router: Router; section?: string } = $props();

  const phone = new MediaQuery('(max-width: 760px)');
  // On a phone, /settings is the list of pages; on a computer it's kite's page.
  const page = $derived(pageById(section) ?? (phone.current ? undefined : GENERAL[0]));

  let settings = $state<Setting[] | null>(null);
  let error = $state<string | null>(null);
  let text = $state<Record<string, string>>({});
  let flags = $state<Record<string, boolean>>({});
  let resets = $state<Record<string, true>>({});
  let saving = $state(false);
  let scoring = $state<ScoringStatus | null>(null);
  let sync = $state<InterestsStatus | null>(null);
  let busy = $state<'score' | 'sync' | null>(null);

  function fill(list: Setting[]) {
    settings = list;
    const t: Record<string, string> = {};
    const f: Record<string, boolean> = {};
    for (const s of list) {
      if (s.kind === 'bool') f[s.key] = s.value;
      else if (s.kind === 'secret') t[s.key] = '';
      else t[s.key] = String(s.value);
    }
    text = t;
    flags = f;
    resets = {};
  }

  async function load() {
    error = null;
    try {
      fill(await api.settings());
    } catch (e) {
      error = problem(e);
    }
    void status();
  }
  void load();

  async function status() {
    // Either can fail on its own (no slate yet); the settings still show.
    api.scoring().then((s) => (scoring = s), () => (scoring = null));
    api.interests().then((s) => (sync = s), () => (sync = null));
  }

  const draft = $derived.by((): Draft => {
    const d: Draft = { ...text, ...flags };
    for (const s of settings ?? []) {
      // A reset stands until you type something else over it.
      if (!resets[s.key]) continue;
      const now = s.kind === 'bool' ? flags[s.key] : text[s.key];
      const first = s.kind === 'bool' ? s.default : s.kind === 'secret' ? '' : String(s.default);
      if (now === first) d[s.key] = null;
    }
    return d;
  });
  const patch = $derived(settings ? patchOf(settings, draft) : { body: {} });
  const dirty = $derived('body' in patch ? Object.keys(patch.body).length : 0);

  async function save() {
    if (!settings) return;
    if ('problem' in patch) {
      toast(patch.problem, { tone: 'problem' });
      return;
    }
    if (!dirty) return;
    const n = dirty;
    saving = true;
    try {
      fill(await api.changeSettings(patch.body));
      toast(n === 1 ? 'Setting saved' : `${n} settings saved`);
      void status();
      void counts.load();
    } catch (e) {
      toast(`Couldn't save: ${problem(e)}`, { tone: 'problem' });
    } finally {
      saving = false;
    }
  }

  function reset(s: Setting) {
    resets[s.key] = true;
    if (s.kind === 'bool') flags[s.key] = s.default;
    else if (s.kind === 'secret') text[s.key] = '';
    else text[s.key] = String(s.default);
  }

  function undo() {
    if (settings) fill(settings);
  }

  async function scoreNow() {
    busy = 'score';
    try {
      const after = await api.scoreNow();
      say('Scoring', after.last_run);
      scoring = await api.scoring();
      void counts.load();
    } catch (e) {
      toast(`Couldn't score: ${problem(e)}`, { tone: 'problem' });
    } finally {
      busy = null;
    }
  }

  async function syncNow() {
    busy = 'sync';
    try {
      sync = await api.syncInterests();
      say('slate sync', sync.sync);
      void counts.load();
    } catch (e) {
      toast(`Couldn't sync: ${problem(e)}`, { tone: 'problem' });
    } finally {
      busy = null;
    }
  }

  function say(what: string, run: JobRun | null) {
    if (!run) return;
    toast(run.ok ? `${what}: ${run.message || 'done'}` : `${what} failed: ${run.message}`, {
      tone: run.ok ? 'normal' : 'problem',
    });
  }

  const MODES: Record<string, string> = {
    off: 'Off: items show unscored',
    mcp: 'A scheduled Claude run scores items over MCP',
    endpoint: 'kite scores items through the API you set below',
  };

  // The APIs' addresses, which few people change, fold away under Advanced.
  const advanced = $derived(
    page && settings ? sectionsOf(page, settings).flatMap((g) => g.settings.filter((x) => isAdvanced(x.key))) : [],
  );
</script>

{#snippet runLine(run: JobRun | null, never: string)}
  <p class="status" class:bad={run?.ok === false}>
    {#if run}<RelativeTime value={run.at} />: {run.message || (run.ok ? 'done' : 'failed')}{:else}{never}{/if}
  </p>
{/snippet}

{#snippet pages(list: SettingsPage[])}
  {#each list as p (p.id)}
    {@const to = { page: 'settings' as const, section: p.id }}
    <NavItem label={p.title} href={href(to)} onclick={router.link(to)} active={page?.id === p.id}>
      {#snippet icon()}<Icon name={p.icon} />{/snippet}
    </NavItem>
  {/each}
{/snippet}

{#snippet saveActions()}
  {#if dirty || Object.keys(resets).length}
    <Button variant="ghost" onclick={undo}>Undo changes</Button>
  {/if}
  <Button variant="primary" loading={saving} disabled={!dirty} onclick={() => void save()}>
    {dirty > 1 ? `Save ${dirty} changes` : 'Save'}
  </Button>
{/snippet}

{#snippet fields(list: Setting[])}
  {#each list as s (s.key)}
    {#if s.kind === 'bool'}
      <SettingField setting={s} bind:flag={flags[s.key]} resetting={!!resets[s.key]} onreset={() => reset(s)} />
    {:else}
      <SettingField
        setting={s}
        bind:text={text[s.key]}
        resetting={!!resets[s.key]}
        error={'key' in patch && patch.key === s.key ? patch.problem : undefined}
        onreset={() => reset(s)}
      />
    {/if}
  {/each}
{/snippet}

<div class="settings" class:phone={phone.current}>
  {#if !page || !phone.current}
    <nav class="side" aria-label="Settings pages">
      {#if phone.current}<PageHeader class="flush" title="Settings" />{/if}
      <NavSection title="Settings">{@render pages(GENERAL)}</NavSection>
      <NavSection title="Sources">{@render pages(SOURCE_PAGES)}</NavSection>
    </nav>
  {/if}

  {#if page}
    <div class="content">
      {#if phone.current}
        <Button variant="ghost" size="sm" onclick={() => router.go({ page: 'settings' })}>
          {#snippet icon()}<Icon name="sidebar" size="sm" />{/snippet}
          Settings
        </Button>
      {/if}
      <PageHeader class="flush" title={page.title} description={page.about}>
        {#snippet actions()}{@render saveActions()}{/snippet}
      </PageHeader>

      {#if page.id === 'slate'}
        <Subhead title="Interests">
          {#snippet actions()}
            <Button size="sm" loading={busy === 'sync'} onclick={() => void syncNow()}>Sync now</Button>
          {/snippet}
        </Subhead>
        {#if sync}
          <p class="meta">
            {sync.interests.length} interests, {sync.interests.filter((i) => i.on).length} on.
            <a href={href({ page: 'interests' })} onclick={router.link({ page: 'interests' })}>Manage interests</a>
          </p>
          {@render runLine(sync.sync, 'Not synced yet')}
        {:else}
          <p class="meta">Set slate's address and token below to read your interests.</p>
        {/if}
      {:else if page.id === 'scoring'}
        <Subhead title="Now">
          {#snippet actions()}
            {#if scoring?.mode === 'endpoint'}
              <Button size="sm" loading={busy === 'score'} onclick={() => void scoreNow()}>Score now</Button>
            {/if}
          {/snippet}
        </Subhead>
        {#if scoring}
          <p class="meta">{MODES[scoring.mode] ?? scoring.mode}</p>
          <p class="meta">{scoring.unscored} waiting · {scoring.items_today} scored today</p>
          {@render runLine(scoring.last_run, 'Nothing scored yet')}
        {:else}
          <p class="meta">Loading…</p>
        {/if}
      {/if}

      {#if error}
        <EmptyState title="Couldn't load settings" description={error}>
          {#snippet action()}<Button onclick={() => void load()}>Try again</Button>{/snippet}
        </EmptyState>
      {:else if !settings}
        <SkeletonRows count={4} description />
      {:else}
        <form
          onsubmit={(e) => {
            e.preventDefault();
            void save();
          }}
        >
          {#each sectionsOf(page, settings) as g (g.title)}
            {@const shown = g.settings.filter((x) => !isAdvanced(x.key))}
            {#if shown.length}
              <section class="group">
                {#if g.title !== page.title}<Subhead title={g.title} />{/if}
                {@render fields(shown)}
              </section>
            {/if}
          {/each}
          {#if page.id === 'kite' && unplaced(settings).length}
            <section class="group">
              <Subhead title="Other" />
              {@render fields(unplaced(settings))}
            </section>
          {/if}
        </form>
        <!-- Outside the form: the Advanced heading is a button, and inside it
             would save. -->
        {#if advanced.length}
          <Accordion class="advanced" items={[{ label: 'Advanced', value: 'advanced' }]} level={3}>
            {#snippet content()}{@render fields(advanced)}{/snippet}
          </Accordion>
        {/if}
      {/if}

      {#if page.sources}
        <SourceList {counts} only={page.sources} kinds={page.kinds} empty="Add one to start reading {page.title}." />
      {/if}
    </div>
  {/if}
</div>

<style>
  .settings {
    display: grid;
    grid-template-columns: 208px minmax(0, 1fr);
    gap: var(--mica-space-8);
    max-width: calc(var(--feed-width) + 240px);
    margin: 0 auto;
    padding: var(--mica-space-4);
  }
  .settings.phone {
    display: block;
    padding: var(--mica-space-2) var(--mica-space-4);
  }
  .side {
    position: sticky;
    top: var(--mica-space-4);
    align-self: start;
    display: flex;
    flex-direction: column;
    gap: var(--mica-space-4);
  }
  .content {
    min-width: 0;
    display: flex;
    flex-direction: column;
    align-items: stretch;
  }
  .content > :global(.mica-button:first-child) {
    align-self: flex-start;
  }
  .group {
    margin-bottom: var(--mica-space-4);
  }
  .meta,
  .status {
    margin: 0 0 var(--mica-space-1);
    color: var(--mica-text-3);
    font-size: var(--mica-font-size-sm);
  }
  .meta a {
    color: var(--mica-accent-text);
  }
  .status {
    margin-bottom: var(--mica-space-4);
  }
  .status.bad {
    color: var(--mica-danger-text);
  }
</style>
