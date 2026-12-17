<script lang="ts">
  // The words kite looks for in one interest: searches use them, and a
  // source set to "only items that match" keeps just what mentions one.
  import { Button, Dialog, TagField } from 'mica';
  import { api, problem } from '../lib/api';

  let {
    open = $bindable(false),
    interest,
    name,
    onsaved,
  }: { open?: boolean; interest: string; name: string; onsaved: (terms: string[]) => void } = $props();

  let terms = $state<string[]>([]);
  let loading = $state(false);
  let saving = $state(false);
  let error = $state<string | null>(null);

  $effect(() => {
    if (open) void load();
  });

  async function load() {
    loading = true;
    error = null;
    try {
      const found = (await api.interests()).interests.find((i) => i.id === interest);
      terms = found ? [...found.watch_terms] : [];
    } catch (e) {
      error = problem(e);
    } finally {
      loading = false;
    }
  }

  async function save(e: SubmitEvent) {
    e.preventDefault();
    saving = true;
    error = null;
    try {
      const saved = await api.setWatchTerms(interest, terms);
      onsaved(saved);
      open = false;
    } catch (e) {
      error = problem(e);
    } finally {
      saving = false;
    }
  }
</script>

<Dialog
  bind:open
  title="Watch terms for {name}"
  description="Words kite searches for and looks for in new items. Your interests stay in slate; these stay in kite."
  onsubmit={save}
>
  <TagField
    label="Terms"
    bind:values={terms}
    placeholder="speculative decoding"
    description="Press Enter after each term."
    disabled={loading}
    normalize={(v) => v.split(/\s+/).filter(Boolean).join(' ')}
  />
  {#if error}<p class="error" role="alert">{error}</p>{/if}
  {#snippet footer()}
    <Button onclick={() => (open = false)}>Cancel</Button>
    <Button variant="primary" type="submit" loading={saving} disabled={loading}>Save</Button>
  {/snippet}
</Dialog>

<style>
  .error {
    margin: var(--mica-space-2) 0 0;
    color: var(--mica-danger-text);
    font-size: var(--mica-font-size-sm);
  }
</style>
