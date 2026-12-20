<script lang="ts">
  // A link shared to kite from another app, the bookmarklet or a shortcut:
  // shown first, added to Shared only when you press Add, so a link can't
  // be added behind your back.
  import { Button, EmptyState, Icon, PageHeader, TextField } from 'mica';
  import { api, problem } from '../lib/api';
  import type { CountsStore } from '../lib/counts.svelte';
  import { href } from '../lib/route';
  import type { Router } from '../lib/router.svelte';
  import { sharedWords } from '../lib/sources';
  import type { SharedLink } from '../lib/types';

  let { url: startUrl, title: startTitle, counts, router }: {
    url: string;
    title: string;
    counts: CountsStore;
    router: Router;
  } = $props();

  let url = $state('');
  let title = $state('');
  let error = $state<string | null>(null);
  let saving = $state(false);
  let added = $state<SharedLink | null>(null);

  // Start again whenever another link arrives.
  $effect(() => {
    url = startUrl;
    title = startTitle;
    error = null;
    added = null;
  });

  async function add(e: SubmitEvent) {
    e.preventDefault();
    saving = true;
    error = null;
    try {
      const body: Record<string, string> = { url: url.trim() };
      if (title.trim()) body.title = title.trim();
      added = await api.share(body);
      void counts.load();
    } catch (err) {
      error = problem(err);
    } finally {
      saving = false;
    }
  }
</script>

<div class="page">
  {#if added}
    {@const shared = { page: 'source', id: added.source } as const}
    {@const today = { page: 'feed', view: 'today' } as const}
    <EmptyState title={sharedWords(added)} description={added.item.title}>
      {#snippet action()}
        <div class="buttons">
          <Button href={href(shared)} onclick={router.link(shared)}>Open Shared</Button>
          <Button variant="primary" href={href(today)} onclick={router.link(today)}>Done</Button>
        </div>
      {/snippet}
    </EmptyState>
  {:else}
    <PageHeader size="lg"
      title="Add a link"
      description="It goes into Shared and is matched to your interests like anything kite finds. Save it from there if you want to keep it."
    />
    <form onsubmit={add}>
      <TextField label="Address" bind:value={url} placeholder="https://" inputmode="url" required />
      <TextField label="Title" description="Optional; kite reads it from the page when it's empty." bind:value={title} />
      {#if error}<p class="error" role="alert">{error}</p>{/if}
      <div class="buttons">
        <Button variant="primary" type="submit" loading={saving}>
          {#snippet icon()}<Icon name="plus" size="sm" />{/snippet}
          Add
        </Button>
      </div>
    </form>
  {/if}
</div>

<style>
  .page {
    max-width: var(--feed-width);
    margin: 0 auto;
    padding: var(--mica-space-4);
  }
  form {
    display: flex;
    flex-direction: column;
    gap: var(--mica-space-3);
  }
  .buttons {
    display: flex;
    gap: var(--mica-space-2);
  }
  .error {
    margin: 0;
    color: var(--mica-danger-text);
  }
  @media (max-width: 760px) {
    .page {
      padding: var(--mica-space-2) var(--mica-space-3);
    }
  }
</style>
