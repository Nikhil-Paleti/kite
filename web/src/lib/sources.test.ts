import { describe, expect, it } from 'vitest';
import { blankForm, bodyOf, everyWords, formOf } from './sources';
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
    const g = { ...f, name: 'X', interest: 'ml', every: '90' };
    expect(bodyOf(g, false)).toEqual({
      body: {
        name: 'X',
        config: { url: 'https://x.dev/feed' },
        all_interests: false,
        interests: ['ml'],
        every_minutes: 90,
      },
    });
  });

  it('refuses a how-often that is not whole minutes', () => {
    expect(bodyOf({ ...blankForm(rss), every: '1.5' }, true)).toEqual({
      problem: 'How often takes a whole number of minutes.',
    });
  });

  it('fills the form from a source', () => {
    const s = {
      kind: 'rss',
      name: 'Blog',
      config: { url: 'https://b/feed' },
      all_interests: true,
      interests: [],
      every_minutes: 60,
    } as unknown as Source;
    expect(formOf(s, rss)).toEqual({
      kind: 'rss',
      name: 'Blog',
      config: { url: 'https://b/feed' },
      interest: '',
      every: '60',
    });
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
