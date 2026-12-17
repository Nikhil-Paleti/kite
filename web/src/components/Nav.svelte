<script lang="ts">
  // The places in kite, for the sidebar: the feeds, one per interest, one
  // per kind of source, and Settings, which the sidebar keeps at its foot.
  import { Button, Icon, NavItem, NavSection, type IconName } from 'mica';
  import type { CountsStore } from '../lib/counts.svelte';
  import { same, type Route } from '../lib/route';
  import type { Router } from '../lib/router.svelte';
  import { href } from '../lib/route';

  let {
    router,
    counts,
    onpick,
    part = 'all',
  }: {
    router: Router;
    counts: CountsStore;
    onpick?: () => void;
    /** The places without Settings, Settings alone, or both. */
    part?: 'places' | 'settings' | 'all';
  } = $props();

  const FEEDS: { label: string; icon: IconName; route: Route }[] = [
    { label: 'Today', icon: 'today', route: { page: 'feed', view: 'today' } },
    { label: 'Saved', icon: 'bookmark', route: { page: 'feed', view: 'saved' } },
    { label: 'All', icon: 'inbox', route: { page: 'feed', view: 'all' } },
    { label: 'Ideas', icon: 'lightbulb', route: { page: 'ideas' } },
  ];
  const SOURCES: { label: string; icon: IconName; route: Route }[] = [
    { label: 'Hacker News', icon: 'flame', route: { page: 'feed', view: 'hn' } },
    { label: 'arXiv', icon: 'note', route: { page: 'feed', view: 'arxiv' } },
    { label: 'Hugging Face', icon: 'star', route: { page: 'feed', view: 'hf' } },
    { label: 'Blogs', icon: 'link', route: { page: 'feed', view: 'blogs' } },
    { label: 'YouTube', icon: 'camera', route: { page: 'feed', view: 'youtube' } },
  ];
  const MANAGE: Route = { page: 'interests' };
  const SETTINGS: Route = { page: 'settings' };

  function count(route: Route): number | undefined {
    if (route.page === 'ideas') return counts.current?.open_ideas;
    if (route.page === 'feed' && route.view === 'saved') return counts.current?.saved;
    return undefined;
  }

  function go(route: Route) {
    const follow = router.link(route);
    return (e: MouseEvent) => {
      follow(e);
      onpick?.();
    };
  }
</script>

{#if part !== 'settings'}
  <NavSection label="Feeds">
    {#each FEEDS as f (f.label)}
      <NavItem
        label={f.label}
        href={href(f.route)}
        onclick={go(f.route)}
        active={same(router.route, f.route)}
        count={count(f.route)}
      >
        {#snippet icon()}<Icon name={f.icon} />{/snippet}
      </NavItem>
    {/each}
  </NavSection>

  <NavSection title="Interests">
    {#snippet action()}
      <Button variant="ghost" size="sm" href={href(MANAGE)} onclick={go(MANAGE)} label="Manage interests">
        {#snippet icon()}<Icon name="edit" />{/snippet}
      </Button>
    {/snippet}
    {#each counts.current?.interests ?? [] as i (i.id)}
      {@const route: Route = { page: 'feed', view: 'interest', interest: i.id }}
      <NavItem label={i.name} href={href(route)} onclick={go(route)} active={same(router.route, route)} count={i.unread}>
        {#snippet icon()}<Icon name="target" />{/snippet}
      </NavItem>
    {:else}
      <li class="none">No interests switched on yet.</li>
    {/each}
  </NavSection>

  <NavSection title="Sources">
    {#each SOURCES as f (f.label)}
      <NavItem
        label={f.label}
        href={href(f.route)}
        onclick={go(f.route)}
        active={same(router.route, f.route)}
      >
        {#snippet icon()}<Icon name={f.icon} />{/snippet}
      </NavItem>
    {/each}
  </NavSection>
{/if}

{#if part !== 'places'}
  <NavSection label="Settings">
    <NavItem label="Settings" href={href(SETTINGS)} onclick={go(SETTINGS)} active={router.route.page === 'settings'}>
      {#snippet icon()}<Icon name="settings" />{/snippet}
    </NavItem>
  </NavSection>
{/if}

<style>
  .none {
    list-style: none;
    padding: var(--mica-space-1) var(--mica-space-2);
    color: var(--mica-text-3);
    font-size: var(--mica-font-size-sm);
  }
</style>
