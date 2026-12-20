<script lang="ts">
  // The app window: mica's app frame, with the sidebar of places on it and
  // the screen beside it as a panel. Phones get a tab bar at the bottom
  // instead.
  import { Icon, Panel, Sidebar, TabBar, Toaster, type IconName, type Tab } from 'mica';
  import { MediaQuery } from 'svelte/reactivity';
  import BrowsePage from './components/BrowsePage.svelte';
  import FeedPage from './components/FeedPage.svelte';
  import IdeasPage from './components/IdeasPage.svelte';
  import InterestsPage from './components/InterestsPage.svelte';
  import SettingsPage from './components/SettingsPage.svelte';
  import SharePage from './components/SharePage.svelte';
  import SourcePage from './components/SourcePage.svelte';
  import SourcesPage from './components/SourcesPage.svelte';
  import KiteMark from './components/KiteMark.svelte';
  import Nav from './components/Nav.svelte';
  import { SignedOut } from './lib/api';
  import { CountsStore } from './lib/counts.svelte';
  import type { Route } from './lib/route';
  import { Router } from './lib/router.svelte';

  const router = new Router();
  const counts = new CountsStore();
  void counts.load();

  // Coming back to the app brings the numbers up to date.
  function onvisibilitychange() {
    if (document.visibilityState === 'visible') void counts.load();
  }

  const phone = new MediaQuery('(max-width: 760px)');
  const signedOut = $derived(counts.error instanceof SignedOut);

  type TabName = 'today' | 'browse' | 'saved' | 'ideas';
  const TABS: Tab<TabName>[] = $derived([
    { value: 'today', label: 'Today' },
    { value: 'browse', label: 'More' },
    { value: 'saved', label: 'Saved' },
    { value: 'ideas', label: 'Ideas', badge: counts.current?.open_ideas || undefined },
  ]);
  const TAB_ICONS: Record<TabName, IconName> = { today: 'today', browse: 'menu', saved: 'bookmark', ideas: 'lightbulb' };
  const TAB_ROUTES: Record<TabName, Route> = {
    today: { page: 'feed', view: 'today' },
    browse: { page: 'browse' },
    saved: { page: 'feed', view: 'saved' },
    ideas: { page: 'ideas' },
  };
  /** The screen's name, for its panel. */
  const screenName = $derived.by(() => {
    const r = router.route;
    switch (r.page) {
      case 'feed':
        return r.view === 'today' ? 'Today' : r.view === 'saved' ? 'Saved' : 'Feed';
      case 'ideas':
        return 'Ideas';
      case 'interests':
        return 'Interests';
      case 'sources':
      case 'source':
        return 'Sources';
      case 'share':
        return 'Share a link';
      case 'settings':
        return 'Settings';
      default:
        return 'More';
    }
  });

  const tab = $derived.by((): TabName => {
    const r = router.route;
    if (r.page === 'feed' && r.view === 'today') return 'today';
    if (r.page === 'feed' && r.view === 'saved') return 'saved';
    if (r.page === 'ideas') return 'ideas';
    return 'browse';
  });
</script>

<svelte:document {onvisibilitychange} />

{#snippet screen()}
  {#if signedOut}
    <div class="signed-out">
      <p>You're signed out.</p>
      <button type="button" class="link" onclick={() => location.reload()}>Sign in again</button>
    </div>
  {:else if router.route.page === 'ideas'}
    <IdeasPage {counts} />
  {:else if router.route.page === 'interests'}
    <InterestsPage {counts} {router} />
  {:else if router.route.page === 'sources'}
    <SourcesPage {counts} {router} />
  {:else if router.route.page === 'source'}
    <SourcePage id={router.route.id} {counts} {router} />
  {:else if router.route.page === 'share'}
    <SharePage url={router.route.url} title={router.route.title} {counts} {router} />
  {:else if router.route.page === 'settings'}
    <SettingsPage {counts} {router} section={router.route.section} />
  {:else if router.route.page === 'browse'}
    <BrowsePage {router} {counts} />
  {:else}
    <FeedPage route={router.route} {counts} />
  {/if}
{/snippet}

{#if phone.current}
  <div class="phone">
    <header class="top">
      <KiteMark size="sm" />
      <span class="name">kite</span>
    </header>
    <main class="body">{@render screen()}</main>
    <TabBar tabs={TABS} value={tab} label="kite" onchange={(t) => router.go(TAB_ROUTES[t])}>
      {#snippet icon(t, selected)}
        <Icon name={TAB_ICONS[t.value]} size="lg" class={selected ? 'on' : undefined} />
      {/snippet}
    </TabBar>
  </div>
{:else}
  <div class="window mica-frame">
    <Sidebar label="kite">
      {#snippet header()}
        <div class="brand">
          <KiteMark size="sm" />
          <span class="name">kite</span>
        </div>
      {/snippet}
      <Nav {router} {counts} part="places" />
      {#snippet footer()}<Nav {router} {counts} part="settings" />{/snippet}
    </Sidebar>
    <Panel element="div" role="main" label={screenName} padded={false} class="screen">
      {@render screen()}
    </Panel>
  </div>
{/if}

<Toaster position={phone.current ? 'top' : 'bottom-end'} />

<style>
  /* The screen takes the room the sidebar leaves; mica's frame sets it in
     as a panel. */
  .window :global(.screen) {
    flex: 1;
  }
  .brand,
  .top {
    display: flex;
    align-items: center;
    gap: var(--mica-space-2);
    padding: var(--mica-space-2);
  }
  .name {
    font-weight: 600;
    font-size: var(--mica-font-size-lg);
  }
  .phone {
    min-height: 100%;
    background: var(--mica-panel);
    padding-top: env(safe-area-inset-top);
    /* Room for the floating tab bar. */
    padding-bottom: calc(env(safe-area-inset-bottom) + 88px);
  }
  .phone .top {
    padding-inline: var(--mica-space-4);
  }
  .signed-out {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--mica-space-2);
    padding: var(--mica-space-12) var(--mica-space-4);
    color: var(--mica-text-2);
  }
  .link {
    color: var(--mica-accent-text);
    text-decoration: underline;
  }
</style>
