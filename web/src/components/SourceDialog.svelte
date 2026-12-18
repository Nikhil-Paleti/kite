<script lang="ts">
  // Adding a source: its kind, then the same fields its own page shows.
  import { Button, Dialog, Select } from 'mica';
  import { api, problem } from '../lib/api';
  import { blankForm, bodyOf, kindName, type SourceForm } from '../lib/sources';
  import type { Interest, Source, SourceKind } from '../lib/types';
  import SourceFields from './SourceFields.svelte';

  let {
    open = $bindable(false),
    kinds,
    interests,
    onsaved,
  }: {
    open?: boolean;
    kinds: SourceKind[];
    interests: Interest[];
    onsaved: (s: Source) => void;
  } = $props();

  let form = $state<SourceForm>(blankForm(undefined));
  let error = $state<string | null>(null);
  let saving = $state(false);

  const kind = $derived(kinds.find((k) => k.kind === form.kind));
  const kindOptions = $derived(kinds.map((k) => ({ value: k.kind, label: kindName(k.kind), description: k.about })));

  // Each time it opens, start from a blank RSS feed.
  $effect(() => {
    if (!open) return;
    form = blankForm(kinds.find((x) => x.kind === 'rss') ?? kinds[0]);
    error = null;
  });

  function pickKind(next: string) {
    const k = kinds.find((x) => x.kind === next);
    form = { ...blankForm(k), name: form.name, all: form.all, interests: form.interests, every: form.every, unit: form.unit };
  }

  async function save(e: SubmitEvent) {
    e.preventDefault();
    const out = bodyOf(form, true);
    if ('problem' in out) {
      error = out.problem;
      return;
    }
    saving = true;
    error = null;
    try {
      onsaved(await api.addSource(out.body));
      open = false;
    } catch (err) {
      error = problem(err);
    } finally {
      saving = false;
    }
  }
</script>

<Dialog bind:open title="Add a source" description={kind?.about} onsubmit={save}>
  <div class="fields">
    <Select label="Kind" showLabel options={kindOptions} value={form.kind} onchange={pickKind} />
    <SourceFields bind:form {kind} {interests} />
    {#if error}<p class="error" role="alert">{error}</p>{/if}
  </div>
  {#snippet footer()}
    <Button onclick={() => (open = false)}>Cancel</Button>
    <Button variant="primary" type="submit" loading={saving}>Add</Button>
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
</style>
