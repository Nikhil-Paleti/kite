// Where the app is: one screen for each address, so a reload or a link
// comes back to the same place.

import type { View } from './types';

export type Route =
  | { page: 'feed'; view: Exclude<View, 'interest'> }
  | { page: 'feed'; view: 'interest'; interest: string }
  | { page: 'browse' }
  | { page: 'ideas' }
  | { page: 'interests' }
  | { page: 'sources' }
  | { page: 'source'; id: number }
  | { page: 'share'; url: string; title: string }
  | { page: 'settings'; section?: string };

const FEEDS: Record<string, Exclude<View, 'interest'>> = {
  '/': 'today',
  '/saved': 'saved',
  '/all': 'all',
};

const PAGES = ['browse', 'ideas', 'interests', 'sources', 'settings'] as const;

/** Addresses kite had before, and where they live now. */
const MOVED: Record<string, Route> = {
  // Each kind of source had its own feed; All filters by source now.
  ...Object.fromEntries(
    ['/hn', '/arxiv', '/hf', '/blogs', '/youtube', '/research'].map((p) => [p, { page: 'feed', view: 'all' } as Route]),
  ),
};

/**
 * A link shared to kite, from `/share?url=&title=&text=`: what a phone's
 * share sheet, the bookmarklet or a shortcut opens. Many apps put the
 * address in the text, with words around it; those words are the title
 * when no title came.
 */
export function shared(search: string): { url: string; title: string } {
  const q = new URLSearchParams(search);
  const text = (q.get('text') ?? '').trim();
  const found = /https?:\/\/\S+/.exec(text)?.[0] ?? '';
  const url = (q.get('url') ?? '').trim() || found;
  let title = (q.get('title') ?? '').trim();
  if (!title) title = (found ? text.replace(found, '') : text).replace(/\s+/g, ' ').trim();
  if (title === url) title = '';
  return { url, title };
}

/** The screen for an address. Anything kite doesn't know is Today. */
export function parse(path: string, search = ''): Route {
  if (path === '/share') return { page: 'share', ...shared(search) };
  if (MOVED[path]) return MOVED[path];
  const feed = FEEDS[path];
  if (feed) return { page: 'feed', view: feed };
  const interest = /^\/i\/([^/]+)$/.exec(path)?.[1];
  if (interest) {
    try {
      return { page: 'feed', view: 'interest', interest: decodeURIComponent(interest) };
    } catch {
      return { page: 'feed', view: 'today' };
    }
  }
  const source = /^\/sources\/([1-9]\d{0,15})$/.exec(path)?.[1];
  if (source) return { page: 'source', id: Number(source) };
  const section = /^\/settings\/([a-z]+)$/.exec(path)?.[1];
  if (section) return { page: 'settings', section };
  const page = PAGES.find((p) => path === `/${p}`);
  return page ? { page } : { page: 'feed', view: 'today' };
}

/** The address of a screen. */
export function href(route: Route): string {
  if (route.page === 'settings' && route.section) return `/settings/${route.section}`;
  if (route.page === 'source') return `/sources/${route.id}`;
  if (route.page === 'share') {
    const q = new URLSearchParams();
    if (route.url) q.set('url', route.url);
    if (route.title) q.set('title', route.title);
    const s = q.toString();
    return s ? `/share?${s}` : '/share';
  }
  if (route.page !== 'feed') return `/${route.page}`;
  if (route.view === 'interest') return `/i/${encodeURIComponent(route.interest)}`;
  return route.view === 'today' ? '/' : `/${route.view}`;
}

export function same(a: Route, b: Route): boolean {
  return href(a) === href(b);
}
