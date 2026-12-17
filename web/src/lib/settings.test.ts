import { describe, expect, it } from 'vitest';
import { changed, grouped, label, patchOf } from './settings';
import type { Setting } from './types';

const S: Setting[] = [
  { key: 'scoring.mode', about: '', kind: 'choice', value: 'mcp', default: 'mcp', options: ['off', 'mcp', 'endpoint'] },
  { key: 'scoring.endpoint_key', about: '', kind: 'secret', set: false },
  { key: 'feed.min_score', about: '', kind: 'int', value: 5, default: 5, min: 0, max: 10 },
  { key: 'slate.url', about: '', kind: 'url', value: '', default: '' },
  { key: 'zz.new', about: '', kind: 'bool', value: false, default: false },
];

describe('settings', () => {
  it('groups by prefix in a fixed order, with Other last', () => {
    expect(grouped(S).map((g) => g.title)).toEqual(['slate', 'Scoring', 'Feed', 'Other']);
    expect(label('scoring.endpoint_url')).toBe('endpoint url');
  });

  it('sends only what changed, typed as kite wants it', () => {
    expect(
      patchOf(S, {
        'scoring.mode': 'endpoint',
        'scoring.endpoint_key': '',
        'feed.min_score': ' 7 ',
        'slate.url': '',
        'zz.new': true,
      }),
    ).toEqual({ body: { 'scoring.mode': 'endpoint', 'feed.min_score': 7, 'zz.new': true } });
    expect(patchOf(S, { 'scoring.endpoint_key': 'k-1', 'slate.url': null })).toEqual({
      body: { 'scoring.endpoint_key': 'k-1', 'slate.url': null },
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
