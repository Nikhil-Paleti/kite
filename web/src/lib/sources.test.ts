import { describe, expect, it } from 'vitest';
import { blankForm, bodyOf, formOf } from './sources';
import type { Source } from './types';

const rss = { kind: 'rss', about: '', config: { url: "The feed's address." } };

describe('source form', () => {
  it('sends only what was filled, and the kind only when adding', () => {
    const f = { ...blankForm(rss), config: { url: ' https://x.dev/feed ' }, every: '' };
    expect(bodyOf(f, true)).toEqual({
      body: {
        kind: 'rss',
        config: { url: 'https://x.dev/feed', only_matching: false },
        all_interests: true,
        interests: [],
      },
    });
    const g = { ...f, name: 'X', interest: 'ml', every: '90', onlyMatching: true };
    expect(bodyOf(g, false)).toEqual({
      body: {
        name: 'X',
        config: { url: 'https://x.dev/feed', only_matching: true },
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
      config: { url: 'https://b/feed', only_matching: true },
      all_interests: true,
      interests: [],
      every_minutes: 60,
    } as unknown as Source;
    expect(formOf(s, rss)).toEqual({
      kind: 'rss',
      name: 'Blog',
      config: { url: 'https://b/feed' },
      onlyMatching: true,
      interest: '',
      every: '60',
    });
  });
});
