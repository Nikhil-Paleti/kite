<script lang="ts">
  // Adding a link by hand: it goes into the Shared source, not into Saved,
  // and is analyzed against your interests like anything a source finds.
  import { Button, Dialog, TextField } from 'mica';
  import { api, problem } from '../lib/api';
  import type { SharedLink } from '../lib/types';

  let {
    open = $bindable(false),
    url: startUrl = '',
    title: startTitle = '',
    onadded,
  }: {
    open?: boolean;
    /** What to start the form with, like a link shared from another app. */
    url?: string;
    title?: string;
    onadded: (out: SharedLink) => void;
  } = $props();

  let url = $state('');
  let title = $state('');
  let error = $state<string | null>(null);
  let saving = $state(false);

  // Each time it opens, start from what it was given.
  $effect(() => {
    if (!open) return;
    url = startUrl;
    title = startTitle;
    error = null;
  });

  async function save(e: SubmitEvent) {
    e.preventDefault();
    saving = true;
    error = null;
    try {
      const body: Record<string, string> = { url: url.trim() };
      if (title.trim()) body.title = title.trim();
      onadded(await api.share(body));
      open = false;
    } catch (err) {
      error = problem(err);
    } finally {
      saving = false;
    }
  }
</script>

<Dialog
  bind:open
  title="Add a link"
  description="It goes into Shared and is matched to your interests like anything kite finds. Save it from there if you want to keep it."
  onsubmit={save}
>
  <div class="fields">
    <TextField label="Address" bind:value={url} placeholder="https://" inputmode="url" required />
    <TextField label="Title" description="Optional; kite reads it from the page when it's empty." bind:value={title} />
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
