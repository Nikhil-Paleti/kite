<script lang="ts">
  // Adding an interest in kite, or changing or removing one added here.
  // Interests from slate are changed in slate.
  import { Button, Dialog, TextField } from 'mica';
  import { api, problem } from '../lib/api';
  import type { Interest } from '../lib/types';

  let {
    open = $bindable(false),
    interest,
    onsaved,
    onremoved,
  }: {
    open?: boolean;
    /** The interest to change; none to add one. */
    interest: Interest | null;
    onsaved: (i: Interest) => void;
    onremoved: (id: string) => void;
  } = $props();

  let name = $state('');
  let why = $state('');
  let error = $state<string | null>(null);
  let saving = $state(false);
  let confirming = $state(false);

  // Each time it opens, start from the interest, or blank.
  $effect(() => {
    if (!open) return;
    name = interest?.name ?? '';
    why = interest?.why ?? '';
    error = null;
    confirming = false;
  });

  async function save(e: SubmitEvent) {
    e.preventDefault();
    saving = true;
    error = null;
    try {
      const body = { name, why };
      onsaved(interest ? await api.changeInterest(interest.id, body) : await api.addInterest(body));
      open = false;
    } catch (err) {
      error = problem(err);
    } finally {
      saving = false;
    }
  }

  async function remove() {
    if (!interest) return;
    if (!confirming) {
      confirming = true;
      return;
    }
    saving = true;
    try {
      await api.removeInterest(interest.id);
      onremoved(interest.id);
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
  title={interest ? 'Change interest' : 'Add an interest'}
  description="It lives in kite only; slate doesn't see it."
  onsubmit={save}
>
  <div class="fields">
    <TextField label="Name" bind:value={name} placeholder="Like Bread baking" required />
    <TextField
      label="Why it matters (optional)"
      description="A name is enough. If you add a why, scoring reads it the same way it reads the why on your slate interests."
      multiline
      bind:value={why}
    />
    {#if error}<p class="error" role="alert">{error}</p>{/if}
  </div>
  {#snippet footer()}
    {#if interest}
      <Button variant="danger" disabled={saving} onclick={() => void remove()}>
        {confirming ? 'Remove it (items stay)' : 'Remove'}
      </Button>
      <span class="gap"></span>
    {/if}
    <Button onclick={() => (open = false)}>Cancel</Button>
    <Button variant="primary" type="submit" loading={saving}>{interest ? 'Save' : 'Add'}</Button>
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
