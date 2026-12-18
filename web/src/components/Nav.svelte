<script lang="ts">
  // The places in kite, for the sidebar: Today, Saved, All, Ideas,
  // Interests and Sources, and Settings, which the sidebar keeps at its foot. Each
  // interest's feed opens from the Interests page; All filters by source.
  import { Icon, NavItem, NavSection, type IconName } from 'mica';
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
    { label: 'Interests', icon: 'target', route: { page: 'interests' } },
    { label: 'Sources', icon: 'layers', route: { page: 'sources' } },
  ];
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
        active={same(router.route, f.route) || (f.route.page === 'sources' && router.route.page === 'source')}
        count={count(f.route)}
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
