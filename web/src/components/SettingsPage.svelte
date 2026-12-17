<script lang="ts">
  // Every setting kite has, grouped, with how scoring and the slate sync
  // last went. Changes are saved together, all or nothing.
  import { Button, EmptyState, PageHeader, RelativeTime, Select, SkeletonRows, Switch, TextField, toast } from 'mica';
  import { api, problem } from '../lib/api';
  import type { CountsStore } from '../lib/counts.svelte';
  import { changed, grouped, label, patchOf, type Draft } from '../lib/settings';
  import type { InterestsStatus, JobRun, ScoringStatus, Setting } from '../lib/types';

  let { counts }: { counts: CountsStore } = $props();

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
</script>

{#snippet runLine(run: JobRun | null, never: string)}
  <p class="status" class:bad={run?.ok === false}>
    {#if run}<RelativeTime value={run.at} />: {run.message || (run.ok ? 'done' : 'failed')}{:else}{never}{/if}
  </p>
{/snippet}

<div class="page">
  <PageHeader title="Settings" description="Everything here starts empty or at a sensible value; change what you need.">
    {#snippet actions()}
      {#if dirty || Object.keys(resets).length}
        <Button variant="ghost" onclick={undo}>Undo changes</Button>
      {/if}
      <Button variant="primary" loading={saving} disabled={!dirty} onclick={() => void save()}>
        {dirty > 1 ? `Save ${dirty} changes` : 'Save'}
      </Button>
    {/snippet}
  </PageHeader>

  <div class="panels">
    <section class="panel">
      <h2>Interests from slate</h2>
      {#if sync}
        <p class="meta">{sync.interests.length} interests</p>
        {@render runLine(sync.sync, 'Not synced yet')}
      {:else}
        <p class="meta">Set slate url and token below to read your interests.</p>
      {/if}
      <Button size="sm" loading={busy === 'sync'} onclick={() => void syncNow()}>Sync now</Button>
    </section>
    <section class="panel">
      <h2>Scoring</h2>
      {#if scoring}
        <p class="meta">{MODES[scoring.mode] ?? scoring.mode}</p>
        <p class="meta">{scoring.unscored} waiting · {scoring.items_today} scored today</p>
        {@render runLine(scoring.last_run, 'Nothing scored yet')}
        {#if scoring.mode === 'endpoint'}
          <Button size="sm" loading={busy === 'score'} onclick={() => void scoreNow()}>Score now</Button>
        {/if}
      {:else}
        <p class="meta">Loading…</p>
      {/if}
    </section>
  </div>

  {#if error}
    <EmptyState title="Couldn't load settings" description={error}>
      {#snippet action()}<Button onclick={() => void load()}>Try again</Button>{/snippet}
    </EmptyState>
  {:else if !settings}
    <SkeletonRows count={6} description />
  {:else}
    <form
      onsubmit={(e) => {
        e.preventDefault();
        void save();
      }}
    >
      {#each grouped(settings) as g (g.title)}
        <section class="group">
          <h2>{g.title}</h2>
          <ul class="list">
            {#each g.settings as s (s.key)}
              <li class="setting">
                <div class="control">
                  {#if s.kind === 'bool'}
                    <Switch bind:checked={flags[s.key]!} description={s.about}>{label(s.key)}</Switch>
                  {:else if s.kind === 'choice'}
                    <Select
                      label={label(s.key)}
                      showLabel
                      options={s.options.map((o) => ({ value: o, label: o }))}
                      bind:value={text[s.key]}
                    />
                    <p class="about">{s.about}</p>
                  {:else if s.kind === 'secret'}
                    <TextField
                      label={label(s.key)}
                      type="password"
                      autocomplete="off"
                      description={s.about}
                      placeholder={resets[s.key] ? 'Clears when you save' : s.set ? 'Set; type to replace it' : 'Not set'}
                      bind:value={text[s.key]!}
                    />
                  {:else}
                    <TextField
                      label={label(s.key)}
                      type={s.kind === 'url' ? 'url' : 'text'}
                      inputmode={s.kind === 'int' ? 'numeric' : undefined}
                      mono={s.kind === 'url'}
                      description={s.kind === 'int' ? `${s.about} (${s.min} to ${s.max})` : s.about}
                      error={'key' in patch && patch.key === s.key ? patch.problem : undefined}
                      bind:value={text[s.key]!}
                    />
                  {/if}
                </div>
                {#if changed(s) && !resets[s.key]}
                  <Button variant="ghost" size="sm" onclick={() => reset(s)}>
                    {s.kind === 'secret' ? 'Clear' : 'Reset'}
                  </Button>
                {/if}
              </li>
            {/each}
          </ul>
        </section>
      {/each}
    </form>
  {/if}
</div>

<style>
  .page {
    max-width: var(--feed-width);
    margin: 0 auto;
    padding: var(--mica-space-4);
  }
  .panels {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(240px, 1fr));
    gap: var(--mica-space-3);
    margin-bottom: var(--mica-space-6);
  }
  .panel {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: var(--mica-space-1);
    padding: var(--mica-space-3) var(--mica-space-4);
    background: var(--mica-surface);
    border: 1px solid var(--mica-line);
    border-radius: var(--mica-radius-lg);
  }
  h2 {
    margin: 0 0 var(--mica-space-2);
    font-size: var(--mica-font-size-md);
    color: var(--mica-text);
  }
  .group {
    margin-bottom: var(--mica-space-6);
  }
  .list {
    list-style: none;
    margin: 0;
    padding: 0;
    background: var(--mica-surface);
    border: 1px solid var(--mica-line);
    border-radius: var(--mica-radius-lg);
  }
  .setting {
    display: flex;
    gap: var(--mica-space-3);
    align-items: flex-start;
    padding: var(--mica-space-3) var(--mica-space-4);
  }
  .setting + .setting {
    border-top: 1px solid var(--mica-line);
  }
  .control {
    flex: 1;
    min-width: 0;
  }
  .meta,
  .status,
  .about {
    margin: 0;
    color: var(--mica-text-3);
    font-size: var(--mica-font-size-sm);
  }
  .about {
    margin-top: var(--mica-space-1);
  }
  .status.bad {
    color: var(--mica-danger-text);
  }
  .panel :global(button) {
    margin-top: var(--mica-space-2);
  }
</style>
