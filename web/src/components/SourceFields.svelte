<script lang="ts">
  // A source's fields, for adding one and on its own page: its name, what
  // its kind needs (a feed's address, or searches or follows one per line), how often
  // to pull it, and which interests it feeds.
  import { Checkbox, Select, Switch, TextField } from 'mica';
  import { kindName, type SourceForm, type Unit } from '../lib/sources';
  import type { Interest, SourceKind } from '../lib/types';

  let {
    form = $bindable(),
    kind,
    interests,
  }: { form: SourceForm; kind: SourceKind | undefined; interests: Interest[] } = $props();

  const UNITS: { value: Unit; label: string }[] = [
    { value: 'minutes', label: 'minutes' },
    { value: 'hours', label: 'hours' },
    { value: 'days', label: 'days' },
  ];
  const agent = $derived(form.kind === 'agent');

  function pick(id: string, on: boolean) {
    form.interests = on ? [...form.interests, id] : form.interests.filter((x) => x !== id);
  }
</script>

<div class="fields">
  <TextField label="Name" bind:value={form.name} placeholder={kindName(form.kind)} />
  {#each Object.entries(kind?.config ?? {}) as [key, about] (key)}
    {#if key === 'queries'}
      <TextField label="Searches" description={about} multiline rows={4} bind:value={form.config[key]} />
    {:else if key === 'follows'}
      <TextField label="Follows" description={about} multiline rows={4} bind:value={form.config[key]} />
    {:else}
      <TextField label={key === 'url' ? 'Address' : key} description={about} bind:value={form.config[key]} />
    {/if}
  {/each}

  {#if form.kind !== 'shared'}
    <fieldset class="every">
      <legend>{agent ? 'The agent sends items every' : 'Pull every'}</legend>
      <TextField label="How many" hideLabel bind:value={form.every} placeholder="default" inputmode="numeric" />
      <Select label="Unit" options={UNITS} bind:value={form.unit} />
    </fieldset>
    <p class="hint">Leave it empty to use the default from Settings.</p>
  {/if}

  <fieldset class="interests">
    <legend>Feeds</legend>
    <Switch bind:checked={form.all}>Every interest that's on</Switch>
    {#if !form.all}
      {#each interests as i (i.id)}
        <Checkbox checked={form.interests.includes(i.id)} onchange={(on) => pick(i.id, on)}>
          {i.name}{#if !i.on}<span class="off"> (off)</span>{/if}
        </Checkbox>
      {:else}
        <p class="hint">Add interests on the Interests page first.</p>
      {/each}
    {/if}
  </fieldset>
</div>

<style>
  .fields {
    display: flex;
    flex-direction: column;
    gap: var(--mica-space-3);
  }
  fieldset {
    border: 0;
    margin: 0;
    padding: 0;
  }
  legend {
    font: var(--mica-type-label-large);
    margin-bottom: var(--mica-space-1);
  }
  .every {
    display: grid;
    grid-template-columns: 8rem 10rem;
    gap: var(--mica-space-2);
  }
  .every legend {
    grid-column: 1 / -1;
  }
  .interests {
    display: flex;
    flex-direction: column;
    gap: var(--mica-space-2);
  }
  .hint,
  .off {
    margin: 0;
    color: var(--mica-on-surface-variant);
    font: var(--mica-type-body-medium);
  }
</style>
