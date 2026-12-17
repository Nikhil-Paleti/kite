<script lang="ts">
  // One setting, with the control that fits its kind, and Reset (Clear for
  // a secret) when it differs from its first-run value.
  import { Button, Select, Switch, TextField } from 'mica';
  import { changed, label } from '../lib/settings';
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
</script>

<div class="setting">
  <div class="control">
    {#if s.kind === 'bool'}
      <Switch bind:checked={flag} description={s.about}>{label(s.key)}</Switch>
    {:else if s.kind === 'choice'}
      <Select label={label(s.key)} showLabel options={s.options.map((o) => ({ value: o, label: o }))} bind:value={text} />
      <p class="about">{s.about}</p>
    {:else if s.kind === 'secret'}
      <TextField
        label={label(s.key)}
        type="password"
        autocomplete="off"
        description={s.about}
        placeholder={resetting ? 'Clears when you save' : s.set ? 'Set; type to replace it' : 'Not set'}
        bind:value={text}
      />
    {:else}
      <TextField
        label={label(s.key)}
        type={s.kind === 'url' ? 'url' : 'text'}
        inputmode={s.kind === 'int' ? 'numeric' : undefined}
        mono={s.kind === 'url'}
        description={s.kind === 'int' ? `${s.about} (${s.min} to ${s.max})` : s.about}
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
  .about {
    margin: var(--mica-space-1) 0 0;
    color: var(--mica-text-3);
    font-size: var(--mica-font-size-sm);
  }
</style>
