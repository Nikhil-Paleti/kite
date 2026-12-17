<script lang="ts">
  // The buttons under an item: thumbs up and down (they teach the scorer
  // what you like), save for later, mark read, and hide. Saving and hiding
  // say so, with Undo, since they can move the item out of the feed.
  import { Icon, ToggleButton } from 'mica';
  import { thumbs, type Mark } from '../lib/marks';
  import type { Item } from '../lib/types';

  let { item, onmark }: { item: Item; onmark: (mark: Mark, words?: string) => void } = $props();
</script>

<ToggleButton
  size="sm"
  label="More like this"
  pressed={item.feedback === 1}
  onclick={() => onmark({ feedback: thumbs(item, true) })}
>
  {#snippet icon()}<Icon name="thumbs-up" size="sm" />{/snippet}
</ToggleButton>
<ToggleButton
  size="sm"
  label="Less like this"
  pressed={item.feedback === -1}
  onclick={() => onmark({ feedback: thumbs(item, false) })}
>
  {#snippet icon()}<Icon name="thumbs-down" size="sm" />{/snippet}
</ToggleButton>
<ToggleButton
  size="sm"
  label="Save"
  pressed={item.saved}
  onclick={() => onmark({ saved: !item.saved }, item.saved ? 'Taken out of Saved' : 'Saved')}
>
  {#snippet icon()}<Icon name="bookmark" size="sm" />{/snippet}
</ToggleButton>
<ToggleButton
  size="sm"
  label="Read"
  pressed={item.read}
  onclick={() => onmark({ read: !item.read })}
>
  {#snippet icon()}<Icon name="check" size="sm" />{/snippet}
</ToggleButton>
<ToggleButton size="sm" label="Hide" pressed={false} onclick={() => onmark({ hidden: true }, 'Hidden')}>
  {#snippet icon()}<Icon name="archive" size="sm" />{/snippet}
</ToggleButton>
