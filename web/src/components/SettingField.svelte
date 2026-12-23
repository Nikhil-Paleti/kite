<script lang="ts">
  // One setting, with the control that fits its kind, and Reset (Clear for
  // a secret) when it differs from its first-run value.
  import { Button, Select, Switch, TagField, TextField } from 'mica';
  import { CHOICES, changed, isList, label, splitList, unit } from '../lib/settings';
  import type { Setting } from '../lib/types';

  let {
    setting: s,
    text = $bindable(''),
    flag = $bindable(false),
    resetting,
    error,
    onreset,
  }: {
    setting: Setting;
    /** What's typed, for every kind but a switch. */
    text?: string;
    /** A switch's state. */
    flag?: boolean;
    /** Reset was pressed and not yet saved. */
    resetting: boolean;
    error?: string;
    onreset: () => void;
  } = $props();

  // A secret shows what's being typed only when asked, and never what's saved.
  let showSecret = $state(false);
  const choice = (o: string) => CHOICES[s.key]?.[o] ?? o;
  const domain = (v: string) => v.trim().toLowerCase().replace(/^https?:\/\//, '').replace(/\/.*$/, '');
</script>

<div class="setting">
  <div class="control">
    {#if s.kind === 'bool'}
      <Switch bind:checked={flag} description={s.about}>{label(s.key)}</Switch>
    {:else if s.kind === 'choice'}
      <Select
        label={label(s.key)}
        showLabel
        options={s.options.map((o) => ({ value: o, label: choice(o) }))}
        bind:value={text}
      />
      <p class="about">{s.about}</p>
    {:else if s.kind === 'secret'}
      <TextField
        label={label(s.key)}
        type={showSecret ? 'text' : 'password'}
        autocomplete="off"
        mono={showSecret}
        description={s.about}
        placeholder={resetting ? 'Clears when you save' : s.set ? 'Set; type to replace it' : 'Not set'}
        bind:value={text}
      >
        {#snippet end()}
          {#if text}
            <Button variant="ghost" size="sm" onclick={() => (showSecret = !showSecret)}>
              {showSecret ? 'Hide' : 'Show'}
            </Button>
          {/if}
        {/snippet}
      </TextField>
    {:else if s.kind === 'int'}
      <TextField
        class="number"
        label={label(s.key)}
        type="number"
        inputmode="numeric"
        min={s.min}
        max={s.max}
        step="1"
        description={`${s.about} From ${s.min} to ${s.max}.`}
        {error}
        bind:value={text}
      >
        {#snippet end()}{#if unit(s.key)}<span class="unit">{unit(s.key)}</span>{/if}{/snippet}
      </TextField>
    {:else if isList(s.key)}
      <TagField
        label={label(s.key)}
        values={splitList(text)}
        normalize={s.key === 'noise.blocked_domains' ? domain : (v) => v.trim()}
        mono={s.key === 'noise.blocked_domains'}
        placeholder={s.key === 'noise.blocked_domains' ? 'example.com' : 'A word or phrase'}
        description={s.key === 'noise.blocked_domains'
          ? 'kite drops items from these sites and their subdomains. Press Enter after each one.'
          : 'kite drops an item when its title or text has one of these. Press Enter after each one.'}
        {error}
        onchange={(v) => (text = v.join(', '))}
      />
    {:else}
      <TextField
        label={label(s.key)}
        type={s.kind === 'url' ? 'url' : 'text'}
        mono={s.kind === 'url'}
        description={s.about}
        {error}
        bind:value={text}
      />
    {/if}
  </div>
  {#if changed(s) && !resetting}
    <Button variant="ghost" size="sm" onclick={onreset}>{s.kind === 'secret' ? 'Clear' : 'Reset'}</Button>
  {/if}
</div>

<style>
  .setting {
    display: flex;
    gap: var(--mica-space-3);
    align-items: flex-start;
    padding: var(--mica-space-3) 0;
  }
  .control {
    flex: 1;
    min-width: 0;
  }
  .control :global(.number .mica-text-field-box) {
    max-width: 16rem;
  }
  .unit {
    color: var(--mica-on-surface-variant);
    font-size: var(--mica-font-size-sm);
  }
  .about {
    margin: var(--mica-space-1) 0 0;
    color: var(--mica-on-surface-variant);
    font-size: var(--mica-font-size-sm);
  }
</style>
