import { describe, expect, it } from 'vitest';
import { best, source, summary, thumbnail } from './format';
import type { Item } from './types';

function item(over: Partial<Item>): Item {
  return {
    id: 1,
    url: 'https://example.com/a',
    link: 'https://www.example.com/a?x=1',
    title: 'A',
    text: 'own text',
    author: '',
    thumbnail: '',
    kind: 'rss',
    points: null,
    comments_url: '',
    published_at: null,
    found_at: 0,
    read: false,
    saved: false,
    hidden: false,
    feedback: 0,
    interests: [],
    ...over,
  };
}

const filed = (score: number | null, summary: string | null) => ({
  id: 'x',
  name: 'X',
  matched: [],
  score,
  summary,
  why: null,
  scored_by: null,
  scored_at: null,
});

describe('format', () => {
  it('names where an item came from', () => {
    expect(source(item({}))).toBe('example.com');
    expect(source(item({ kind: 'hn_front' }))).toBe('Hacker News');
    expect(source(item({ url: 'https://arxiv.org/abs/1' }))).toBe('arXiv');
  });

  it('takes the best score and the first summary', () => {
    const it = item({ interests: [filed(null, null), filed(4, 'four'), filed(7, 'seven')] });
    expect(best(it)).toBe(7);
    expect(summary(it)).toBe('four');
    expect(best(item({}))).toBeNull();
    expect(summary(item({}))).toBe('own text');
  });

  it("uses YouTube's still for a video and never a plain-http picture", () => {
    expect(thumbnail(item({ url: 'https://youtube.com/watch?v=abcdef123' }))).toBe(
      'https://i.ytimg.com/vi/abcdef123/hqdefault.jpg',
    );
    expect(thumbnail(item({ thumbnail: 'http://x/y.png' }))).toBeNull();
    expect(thumbnail(item({ thumbnail: 'https://x/y.png' }))).toBe('https://x/y.png');
  });
});
