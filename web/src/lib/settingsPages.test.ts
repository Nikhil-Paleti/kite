import { describe, expect, it } from 'vitest';
import { PAGES, pageById, sectionsOf, unplaced } from './settingsPages';
import type { Setting } from './types';

// kite's settings as of this change, so a page losing one shows here.
const KEYS = `ideas.by ideas.week_days ideas.every_days
ideas.per_interest ideas.items_considered feed.min_score feed.today_hours feed.rank_weight_percent http.timeout_seconds http.max_kb http.max_redirects http.private_addresses
sources.default_minutes sources.max_backoff_minutes noise.blocked_domains noise.blocked_words
noise.hn_min_points bluesky.api_url bluesky.posts_per_follow bluesky.reposts hn.api_url hn.results_per_search hn.search_days hf.api_url hf.papers_per_day
youtube.api_key youtube.api_url youtube.daily_calls youtube.results_per_search youtube.search_days
items.text_chars items.keep_days share.read_pages share.x_oembed_url share.page_kb analysis.endpoint_url analysis.endpoint_key analysis.model
analysis.every_minutes analysis.batch_size analysis.daily_items analysis.lease_minutes analysis.feedback_examples`.split(/\s+/);

const settings: Setting[] = KEYS.map((key) => ({ key, about: '', kind: 'text', value: '', default: '' }));

describe('settings pages', () => {
  it('shows every setting on exactly one page', () => {
    for (const key of KEYS) {
      const on = PAGES.filter((p) => sectionsOf(p, settings).some((g) => g.settings.some((s) => s.key === key)));
      expect(on.map((p) => p.id), key).toHaveLength(1);
    }
    expect(unplaced(settings)).toEqual([]);
    expect(unplaced([{ key: 'zz.new', about: '', kind: 'bool', value: false, default: false }])).toHaveLength(1);
  });

  it('puts the readers together, Hacker News points too', () => {
    const readers = sectionsOf(pageById('readers')!, settings).flatMap((g) => g.settings.map((s) => s.key));
    expect(readers).toContain('noise.hn_min_points');
    expect(readers).toContain('youtube.api_key');
    expect(readers).toContain('hf.api_url');
    expect(readers).toContain('bluesky.reposts');
  });

  it('keeps how shared links are read with kite', () => {
    const kite = sectionsOf(pageById('kite')!, settings).find((g) => g.title === 'Shared links');
    expect(kite?.settings.map((s) => s.key)).toEqual(['share.read_pages', 'share.x_oembed_url', 'share.page_kb']);
    const net = sectionsOf(pageById('kite')!, settings).find((g) => g.title === 'Network');
    expect(net?.settings.map((s) => s.key)).toEqual(['http.timeout_seconds', 'http.max_kb', 'http.max_redirects', 'http.private_addresses']);
  });

  it('sends the old per-source pages to Readers', () => {
    expect(pageById('hn')?.id).toBe('readers');
    expect(pageById('youtube')?.id).toBe('readers');
    expect(pageById('nope')).toBeUndefined();
  });
});
