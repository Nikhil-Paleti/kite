<script lang="ts">
  // Adding or changing a source: its kind (only when adding), name, what
  // its kind needs (a feed's address), whether to keep only items that
  // match a watch term, the interest it's for, and how often to read it.
  import { Button, Dialog, Select, Switch, TextField } from 'mica';
  import { api, problem } from '../lib/api';
  import { blankForm, bodyOf, formOf, kindName, type SourceForm } from '../lib/sources';
  import type { InterestCount, Source, SourceKind } from '../lib/types';

  let {
    open = $bindable(false),
    source,
    kinds,
    interests,
    onsaved,
    onremoved,
  }: {
    open?: boolean;
    /** The source to change; none to add one. */
    source: Source | null;
    kinds: SourceKind[];
    interests: InterestCount[];
    onsaved: (s: Source) => void;
    onremoved: (id: number) => void;
  } = $props();

  let form = $state<SourceForm>(blankForm(undefined));
  let error = $state<string | null>(null);
  let saving = $state(false);
  let confirming = $state(false);

  const kind = $derived(kinds.find((k) => k.kind === form.kind));
  const kindOptions = $derived(kinds.map((k) => ({ value: k.kind, label: kindName(k.kind), description: k.about })));
  const interestOptions = $derived([
    { value: '', label: 'Every interest' },
    ...interests.map((i) => ({ value: i.id, label: i.name })),
  ]);

  // Each time it opens, start from the source, or from a blank RSS feed.
  $effect(() => {
    if (!open) return;
    const k = source ? kinds.find((x) => x.kind === source.kind) : (kinds.find((x) => x.kind === 'rss') ?? kinds[0]);
    form = source ? formOf(source, k) : blankForm(k);
    error = null;
    confirming = false;
  });

  function pickKind(next: string) {
    const k = kinds.find((x) => x.kind === next);
    form = { ...blankForm(k), name: form.name, interest: form.interest, every: form.every };
  }

  async function save(e: SubmitEvent) {
    e.preventDefault();
    const out = bodyOf(form, !source);
    if ('problem' in out) {
      error = out.problem;
      return;
    }
    saving = true;
    error = null;
    try {
      const saved = source ? await api.changeSource(source.id, out.body) : await api.addSource(out.body);
      onsaved(saved);
      open = false;
    } catch (err) {
      error = problem(err);
    } finally {
      saving = false;
    }
  }

  async function remove() {
    if (!source) return;
    if (!confirming) {
      confirming = true;
      return;
    }
    saving = true;
    try {
      await api.removeSource(source.id);
      onremoved(source.id);
      open = false;
    } catch (err) {
      error = problem(err);
    } finally {
      saving = false;
    }
  }
</script>

<Dialog bind:open title={source ? 'Change source' : 'Add a source'} description={kind?.about} onsubmit={save}>
  <div class="fields">
    {#if !source}
      <Select label="Kind" showLabel options={kindOptions} value={form.kind} onchange={pickKind} />
    {/if}
    <TextField label="Name" bind:value={form.name} placeholder={kindName(form.kind)} />
    {#each Object.entries(kind?.config ?? {}) as [key, about] (key)}
      <TextField label={key === 'url' ? 'Address' : key} description={about} bind:value={form.config[key]} />
    {/each}
    <Select label="For" showLabel options={interestOptions} bind:value={form.interest} />
    <TextField label="Read every (minutes)" bind:value={form.every} placeholder="kite's default" description="Leave it empty for sources.default_minutes." />
    <Switch bind:checked={form.onlyMatching} description="Drop items that don't mention any watch term.">
      Only items that match
    </Switch>
    {#if error}<p class="error" role="alert">{error}</p>{/if}
  </div>
  {#snippet footer()}
    {#if source}
      <Button variant="danger" disabled={saving} onclick={() => void remove()}>
        {confirming ? 'Delete it (items stay)' : 'Delete'}
      </Button>
      <span class="gap"></span>
    {/if}
    <Button onclick={() => (open = false)}>Cancel</Button>
    <Button variant="primary" type="submit" loading={saving}>{source ? 'Save' : 'Add'}</Button>
  {/snippet}
</Dialog>

<style>
  .fields {
    display: flex;
    flex-direction: column;
    gap: var(--mica-space-3);
  }
  .error {
    margin: 0;
    color: var(--mica-danger-text);
  }
  .gap {
    flex: 1;
  }
</style>
