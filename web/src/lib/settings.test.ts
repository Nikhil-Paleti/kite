import { describe, expect, it } from 'vitest';
import { changed, isAdvanced, isList, label, patchOf, splitList, unit } from './settings';
import type { Setting } from './types';

const S: Setting[] = [
  { key: 'scoring.mode', about: '', kind: 'choice', value: 'mcp', default: 'mcp', options: ['off', 'mcp', 'endpoint'] },
  { key: 'analysis.endpoint_key', about: '', kind: 'secret', set: false },
  { key: 'feed.min_score', about: '', kind: 'int', value: 5, default: 5, min: 0, max: 10 },
  { key: 'analysis.endpoint_url', about: '', kind: 'url', value: '', default: '' },
  { key: 'zz.new', about: '', kind: 'bool', value: false, default: false },
];

describe('settings', () => {
  it('names a setting plainly, with a fallback for new ones', () => {
    expect(label('analysis.endpoint_url')).toBe('API address');
    expect(label('feeds.new_thing')).toBe('New thing');
    expect(unit('sources.default_minutes')).toBe('minutes');
    expect(unit('items.text_chars')).toBe('characters');
    expect(unit('feed.rank_weight_percent')).toBe('percent');
    expect(unit('feed.min_score')).toBeUndefined();
    expect(isList('noise.blocked_words')).toBe(true);
    expect(isAdvanced('hn.api_url')).toBe(true);
    expect(isAdvanced('analysis.endpoint_url')).toBe(false);
    expect(splitList(' a.com,\nb.com, ,c')).toEqual(['a.com', 'b.com', 'c']);
  });

  it('sends only what changed, typed as kite wants it', () => {
    expect(
      patchOf(S, {
        'scoring.mode': 'endpoint',
        'analysis.endpoint_key': '',
        'feed.min_score': ' 7 ',
        'analysis.endpoint_url': '',
        'zz.new': true,
      }),
    ).toEqual({ body: { 'scoring.mode': 'endpoint', 'feed.min_score': 7, 'zz.new': true } });
    expect(patchOf(S, { 'analysis.endpoint_key': 'k-1', 'analysis.endpoint_url': null })).toEqual({
      body: { 'analysis.endpoint_key': 'k-1', 'analysis.endpoint_url': null },
    });
  });

  it('checks numbers before sending', () => {
    expect(patchOf(S, { 'feed.min_score': '11' })).toEqual({ problem: 'Takes 0 to 10.', key: 'feed.min_score' });
    expect(patchOf(S, { 'feed.min_score': 'five' })).toEqual({ problem: 'Takes a whole number.', key: 'feed.min_score' });
  });

  it('knows which settings differ from their first-run value', () => {
    expect(changed(S[0]!)).toBe(false);
    expect(changed({ ...S[2]!, value: 6 } as Setting)).toBe(true);
    expect(changed({ key: 'k', about: '', kind: 'secret', set: true })).toBe(true);
  });
});
