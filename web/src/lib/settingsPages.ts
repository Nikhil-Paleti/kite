// The settings screen's pages: kite's own settings, analysis and
// ideas, then one page per kind of source, each with its settings and the
// sources of that kind.

import type { IconName } from 'mica';
import type { Setting, Source } from './types';

export interface SettingsPage {
  id: string;
  title: string;
  icon: IconName;
  about: string;
  /** Headings on the page, each with the settings under it. */
  sections: { title: string; keys: (key: string) => boolean }[];
  /** The sources this page lists, for a source's page. */
  sources?: (s: Source) => boolean;
  /** The kinds Add source offers here. */
  kinds?: string[];
}

const prefix =
  (...p: string[]) =>
  (key: string) =>
    p.includes(key.split('.')[0] ?? '');
const only = (...k: string[]) => (key: string) => k.includes(key);

const feedUrl = (s: Source) => String(s.config.url ?? '');
const isArxiv = (s: Source) => s.kind === 'rss' && /(^|\.|\/\/)arxiv\.org\//i.test(feedUrl(s));
const isYoutubeFeed = (s: Source) => s.kind === 'rss' && /(^|\.|\/\/)youtube\.com\//i.test(feedUrl(s));

export const GENERAL: SettingsPage[] = [
  {
    id: 'kite',
    title: 'kite',
    icon: 'settings',
    about: 'How the feed looks, how often sources are read, and what kite filters out.',
    sections: [
      { title: 'Feed', keys: prefix('feed') },
      { title: 'Reading sources', keys: prefix('sources') },
      { title: 'Filtering', keys: only('noise.blocked_domains', 'noise.blocked_words') },
      { title: 'Items', keys: prefix('items') },
      { title: 'Network', keys: prefix('http') },
    ],
  },
  {
    id: 'analysis',
    title: 'Analysis',
    icon: 'chart',
    about: 'How items get a score, a reason and a summary for each interest: by kite through an API, by agents over MCP, or both.',
    sections: [
      { title: 'Through an API', keys: only('analysis.endpoint_url', 'analysis.endpoint_key', 'analysis.model', 'analysis.every_minutes', 'analysis.daily_items') },
      { title: 'Every analyzer', keys: only('analysis.batch_size', 'analysis.lease_minutes', 'analysis.feedback_examples', 'scoring.mode') },
    ],
  },
  {
    id: 'ideas',
    title: 'Ideas',
    icon: 'lightbulb',
    about: 'Ideas for things to do, drawn from a week of each interest. They stay in kite.',
    sections: [{ title: 'Ideas', keys: prefix('ideas') }],
  },
];

export const SOURCE_PAGES: SettingsPage[] = [
  {
    id: 'hn',
    title: 'Hacker News',
    icon: 'flame',
    about: 'The front page, and searches for your watch terms.',
    sections: [{ title: 'Hacker News', keys: (k) => prefix('hn')(k) || k === 'noise.hn_min_points' }],
    sources: (s) => s.kind === 'hn_front' || s.kind === 'hn_search',
    kinds: ['hn_front', 'hn_search'],
  },
  {
    id: 'arxiv',
    title: 'arXiv',
    icon: 'note',
    about: 'arXiv listings, read as feeds, like https://rss.arxiv.org/rss/cs.LG.',
    sections: [],
    sources: isArxiv,
    kinds: ['rss'],
  },
  {
    id: 'hf',
    title: 'Hugging Face',
    icon: 'star',
    about: "Hugging Face's daily papers.",
    sections: [{ title: 'Hugging Face papers', keys: prefix('hf') }],
    sources: (s) => s.kind === 'hf_papers',
    kinds: ['hf_papers'],
  },
  {
    id: 'rss',
    title: 'Blogs',
    icon: 'link',
    about: 'Any RSS or Atom feed: blogs, newsletters, release notes.',
    sections: [],
    sources: (s) => s.kind === 'rss' && !isArxiv(s) && !isYoutubeFeed(s),
    kinds: ['rss'],
  },
  {
    id: 'youtube',
    title: 'YouTube',
    icon: 'camera',
    about: "Searches for your watch terms, and channels' upload feeds.",
    sections: [{ title: 'YouTube', keys: prefix('youtube') }],
    sources: (s) => s.kind === 'youtube_search' || isYoutubeFeed(s),
    kinds: ['youtube_search', 'rss'],
  },
];

export const PAGES = [...GENERAL, ...SOURCE_PAGES];

export function pageById(id: string | undefined): SettingsPage | undefined {
  return PAGES.find((p) => p.id === id);
}

/** A page's settings under its headings; empty headings are left out. */
export function sectionsOf(page: SettingsPage, settings: Setting[]): { title: string; settings: Setting[] }[] {
  return page.sections
    .map((s) => ({ title: s.title, settings: settings.filter((x) => s.keys(x.key)) }))
    .filter((s) => s.settings.length);
}

/** Settings no page shows, so a new one still has a home: on kite's page. */
export function unplaced(settings: Setting[]): Setting[] {
  return settings.filter((s) => !PAGES.some((p) => p.sections.some((x) => x.keys(s.key))));
}
