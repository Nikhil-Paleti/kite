// The settings screen's pages: kite's own settings, analysis, ideas, and
// the readers kite pulls sources with. Sources themselves have their own
// page.

import type { IconName } from 'mica';
import type { Setting } from './types';

export interface SettingsPage {
  id: string;
  title: string;
  icon: IconName;
  about: string;
  /** Headings on the page, each with the settings under it. */
  sections: { title: string; keys: (key: string) => boolean }[];
}

const prefix =
  (...p: string[]) =>
  (key: string) =>
    p.includes(key.split('.')[0] ?? '');
const only = (...k: string[]) => (key: string) => k.includes(key);


export const GENERAL: SettingsPage[] = [
  {
    id: 'kite',
    title: 'kite',
    icon: 'settings',
    about: 'How the feed looks, how often sources are read, what kite filters out, and how it reads links you share.',
    sections: [
      { title: 'Feed', keys: prefix('feed') },
      { title: 'Reading sources', keys: prefix('sources') },
      { title: 'Filtering', keys: only('noise.blocked_domains', 'noise.blocked_words') },
      { title: 'Items', keys: prefix('items') },
      { title: 'Shared links', keys: prefix('share') },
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
      { title: 'Every analyzer', keys: only('analysis.batch_size', 'analysis.lease_minutes', 'analysis.feedback_examples') },
    ],
  },
  {
    id: 'ideas',
    title: 'Ideas',
    icon: 'lightbulb',
    about: 'Ideas for things to do, drawn from a week of each interest. They stay in kite.',
    sections: [{ title: 'Ideas', keys: prefix('ideas') }],
  },
  {
    id: 'readers',
    title: 'Readers',
    icon: 'layers',
    about: 'How kite talks to the sites it pulls from: their addresses, keys and limits. Add and change sources on the Sources page.',
    sections: [
      { title: 'Bluesky', keys: prefix('bluesky') },
      { title: 'Hacker News', keys: (k) => prefix('hn')(k) || k === 'noise.hn_min_points' },
      { title: 'Hugging Face papers', keys: prefix('hf') },
      { title: 'YouTube', keys: prefix('youtube') },
    ],
  },
];

/** Settings pages that were once one per kind of source. */
const OLD: Record<string, string> = { hn: 'readers', arxiv: 'readers', hf: 'readers', rss: 'readers', youtube: 'readers' };

export const PAGES = GENERAL;

export function pageById(id: string | undefined): SettingsPage | undefined {
  return PAGES.find((p) => p.id === (OLD[id ?? ''] ?? id));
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
