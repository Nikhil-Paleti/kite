import { describe, expect, it } from 'vitest';
import { addable, blankForm, bodyOf, everyWords, formOf, pulled, sharedWords, splitEvery } from './sources';
import type { Source } from './types';

const rss = { kind: 'rss', about: '', config: { url: "The feed's address." } };

describe('source form', () => {
  it('sends only what was filled, and the kind only when adding', () => {
    const f = { ...blankForm(rss), config: { url: ' https://x.dev/feed ' }, every: '' };
    expect(bodyOf(f, true)).toEqual({
      body: {
        kind: 'rss',
        config: { url: 'https://x.dev/feed' },
        all_interests: true,
        interests: [],
      },
    });
    const g = { ...f, name: 'X', all: false, interests: ['ml', 'rust'], every: '6', unit: 'hours' as const, enabled: false };
    expect(bodyOf(g, false)).toEqual({
      body: {
        name: 'X',
        config: { url: 'https://x.dev/feed' },
        all_interests: false,
        interests: ['ml', 'rust'],
        every_minutes: 360,
        enabled: false,
      },
    });
    expect(bodyOf({ ...f, every: '2', unit: 'days' }, true)).toMatchObject({ body: { every_minutes: 2880 } });
  });

  it('refuses a schedule that is not whole, or no interest at all', () => {
    expect(bodyOf({ ...blankForm(rss), every: '1.5' }, true)).toEqual({
      problem: 'How often takes a whole number.',
    });
    expect(bodyOf({ ...blankForm(rss), all: false }, true)).toEqual({
      problem: 'Pick at least one interest, or feed them all.',
    });
  });

  it('fills the form from a source, in the largest whole unit', () => {
    const s = {
      kind: 'hn_search',
      name: 'HN',
      config: { queries: ['rust', 'cuda'] },
      all_interests: false,
      interests: ['ml'],
      every_minutes: 1440,
      enabled: true,
    } as unknown as Source;
    const hn = { kind: 'hn_search', about: '', config: { queries: 'One per line.' } };
    expect(formOf(s, hn)).toEqual({
      kind: 'hn_search',
      name: 'HN',
      config: { queries: 'rust\ncuda' },
      all: false,
      interests: ['ml'],
      every: '1',
      unit: 'days',
      enabled: true,
    });
    expect(splitEvery(90)).toEqual({ every: '90', unit: 'minutes' });
  });
});

describe('schedules in words', () => {
  it('picks the largest whole unit', () => {
    expect(everyWords(30)).toBe('every 30 minutes');
    expect(everyWords(1)).toBe('every minute');
    expect(everyWords(60)).toBe('every hour');
    expect(everyWords(360)).toBe('every 6 hours');
    expect(everyWords(1440)).toBe('every day');
    expect(everyWords(2880)).toBe('every 2 days');
    expect(everyWords(90)).toBe('every 90 minutes');
  });
});

describe('kinds kite pulls', () => {
  it('pulls readers, not agents or Shared, and offers every kind but Shared', () => {
    expect(pulled('rss')).toBe(true);
    expect(pulled('bluesky')).toBe(true);
    expect(pulled('agent')).toBe(false);
    expect(pulled('shared')).toBe(false);
    expect(addable('agent')).toBe(true);
    expect(addable('shared')).toBe(false);
  });
});

describe('adding a link', () => {
  const out = (isNew: boolean, ok: boolean, message: string) =>
    ({ item: {} as never, new: isNew, source: 1, page: { ok, message } });
  it('says what happened', () => {
    expect(sharedWords(out(true, true, 'read the page'))).toBe('Link added to Shared');
    expect(sharedWords(out(false, false, 'kite already had it'))).toBe('kite already had that link');
    expect(sharedWords(out(true, false, "it's on a private address"))).toBe(
      "Link added to Shared, without its page: it's on a private address",
    );
  });
});
