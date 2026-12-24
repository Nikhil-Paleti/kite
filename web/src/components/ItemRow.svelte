<script lang="ts">
  // One item in a feed: its picture, title, where it's from, when, how it
  // scored, and its analysis's summary. The title opens the item's own page.
  import { Badge, MediaThumbnail, RelativeTime } from 'mica';
  import type { Snippet } from 'svelte';
  import { best, source, summary, thumbnail } from '../lib/format';
  import type { Item } from '../lib/types';

  let { item, actions, onopen }: { item: Item; actions?: Snippet; onopen?: () => void } = $props();

  const picture = $derived(thumbnail(item));
  const score = $derived(best(item));
  const blurb = $derived(summary(item));
</script>

<article class="item" class:read={item.read}>
  {#if picture}
    <a class="pic" href={item.link || item.url} target="_blank" rel="noopener noreferrer" tabindex="-1" aria-hidden="true" onclick={onopen}>
      <MediaThumbnail src={picture} alt="" ratio="16 / 9" />
    </a>
  {/if}
  <div class="main">
    <a class="title" href={item.link || item.url} target="_blank" rel="noopener noreferrer" onclick={onopen}>{item.title}</a>
    <p class="meta">
      <span>{source(item)}</span>
      <span aria-hidden="true">·</span>
      <RelativeTime value={item.published_at ?? item.found_at} />
      {#if item.points !== null}
        <span aria-hidden="true">·</span>
        <span>{item.points} points</span>
      {/if}
      {#if item.comments_url}
        <span aria-hidden="true">·</span>
        <a href={item.comments_url} target="_blank" rel="noopener noreferrer">comments</a>
      {/if}
    </p>
    {#if blurb}<p class="blurb">{blurb}</p>{/if}
    {#if item.interests.length}
      <p class="filed">
        {#each item.interests as f (f.id)}
          <span title={f.why ?? undefined}>
            <Badge size="sm">{f.name}{#if f.score !== null}&nbsp;<b>{f.score}</b>{/if}</Badge>
          </span>
        {/each}
        {#if score === null}<span class="unscored">not analyzed yet</span>{/if}
      </p>
    {/if}
    {#if actions}<div class="actions">{@render actions()}</div>{/if}
  </div>
</article>

<style>
  /* Each item sits on its own tint, 2px apart, with large corners at the
     ends of the list: mica's list rows, as RowCore draws them. */
  .item {
    display: flex;
    gap: var(--mica-space-4);
    padding: var(--mica-space-4);
    border-radius: var(--mica-shape-extra-small);
    background: var(--mica-list-item-container);
  }
  .item:first-child {
    border-start-start-radius: var(--mica-shape-large);
    border-start-end-radius: var(--mica-shape-large);
  }
  .item:last-child {
    border-end-start-radius: var(--mica-shape-large);
    border-end-end-radius: var(--mica-shape-large);
  }
  .item:not(:last-child) {
    margin-bottom: 2px;
  }
  .pic {
    flex: 0 0 168px;
    align-self: flex-start;
  }
  .main {
    min-width: 0;
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: var(--mica-space-1);
  }
  .title {
    color: var(--mica-on-surface);
    font-weight: 600;
    font-size: var(--mica-font-size-lg);
    text-decoration: none;
    overflow-wrap: anywhere;
  }
  .title:hover {
    text-decoration: underline;
  }
  .read .title {
    color: var(--mica-on-surface-variant);
    font-weight: 500;
  }
  .meta,
  .filed {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--mica-space-1);
    margin: 0;
    color: var(--mica-on-surface-variant);
    font-size: var(--mica-font-size-sm);
  }
  .meta a {
    color: inherit;
  }
  .blurb {
    margin: 0;
    color: var(--mica-on-surface-variant);
    display: -webkit-box;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  .actions {
    display: flex;
    gap: var(--mica-space-1);
    margin-top: var(--mica-space-1);
  }
  @media (max-width: 760px) {
    .item {
      flex-direction: column;
      gap: var(--mica-space-2);
    }
    .pic {
      flex-basis: auto;
      align-self: stretch;
    }
  }
</style>
