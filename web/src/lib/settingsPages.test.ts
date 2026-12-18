import { describe, expect, it } from 'vitest';
import { PAGES, pageById, sectionsOf, unplaced } from './settingsPages';
import type { Setting, Source } from './types';

// kite's settings as of this change, so a page losing one shows here.
const KEYS = `ideas.week_days ideas.every_days
ideas.per_interest ideas.items_considered feed.min_score feed.today_hours feed.rank_weight_percent http.timeout_seconds
sources.default_minutes sources.max_backoff_minutes noise.blocked_domains noise.blocked_words
noise.hn_min_points hn.api_url hn.results_per_search hn.search_days hf.api_url hf.papers_per_day
youtube.api_key youtube.api_url youtube.daily_calls youtube.results_per_search youtube.search_days
items.text_chars items.keep_days scoring.mode analysis.endpoint_url analysis.endpoint_key analysis.model
analysis.every_minutes analysis.batch_size analysis.daily_items analysis.lease_minutes analysis.feedback_examples`.split(/\s+/);

const settings: Setting[] = KEYS.map((key) => ({ key, about: '', kind: 'text', value: '', default: '' }));

const source = (kind: string, url = ''): Source => ({
  id: 1,
  kind,
  name: kind,
  config: url ? { url } : {},
  all_interests: true,
  interests: [],
  every_minutes: 60,
  enabled: true,
  next_at: 0,
  fails: 0,
    late: false,
  last: { at: null, ok: null, message: '' },
});

describe('settings pages', () => {
  it('shows every setting on exactly one page', () => {
    for (const key of KEYS) {
      const on = PAGES.filter((p) => sectionsOf(p, settings).some((g) => g.settings.some((s) => s.key === key)));
      expect(on.map((p) => p.id), key).toHaveLength(1);
    }
    expect(unplaced(settings)).toEqual([]);
    expect(unplaced([{ key: 'zz.new', about: '', kind: 'bool', value: false, default: false }])).toHaveLength(1);
  });

  it('puts Hacker News points on the Hacker News page', () => {
    const hn = sectionsOf(pageById('hn')!, settings).flatMap((g) => g.settings.map((s) => s.key));
    expect(hn).toContain('noise.hn_min_points');
  });

  it('gives each source one page by kind and address', () => {
    const pageOf = (s: Source) => PAGES.filter((p) => p.sources?.(s)).map((p) => p.id);
    expect(pageOf(source('hn_search'))).toEqual(['hn']);
    expect(pageOf(source('rss', 'https://rss.arxiv.org/rss/cs.LG'))).toEqual(['arxiv']);
    expect(pageOf(source('rss', 'https://www.youtube.com/feeds/videos.xml?channel_id=x'))).toEqual(['youtube']);
    expect(pageOf(source('rss', 'https://blog.example.com/feed.xml'))).toEqual(['rss']);
    expect(pageOf(source('rss', 'https://notarxiv.org.example/feed'))).toEqual(['rss']);
    expect(pageOf(source('hf_papers'))).toEqual(['hf']);
    expect(pageOf(source('youtube_search'))).toEqual(['youtube']);
  });
});
