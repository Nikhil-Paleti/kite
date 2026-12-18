// Small words for an item's line: where it's from and how it scored in analysis.

import type { Item } from './types';

const KINDS: Record<string, string> = {
  hn_front: 'Hacker News',
  hn_search: 'Hacker News',
  hf_papers: 'Hugging Face papers',
  youtube_search: 'YouTube',
};

/** Where an item came from, in words: the site's name or its host. */
export function source(item: Item): string {
  const named = KINDS[item.kind];
  if (named) return named;
  if (item.url.startsWith('https://youtube.com/')) return 'YouTube';
  if (item.url.startsWith('https://arxiv.org/')) return 'arXiv';
  try {
    return new URL(item.link || item.url).hostname.replace(/^www\./, '');
  } catch {
    return item.kind;
  }
}

/** The best score any interest gave it, or null when it isn't analyzed yet. */
export function best(item: Item): number | null {
  let top: number | null = null;
  for (const f of item.interests) if (f.score !== null && (top === null || f.score > top)) top = f.score;
  return top;
}

/** The first summary its analysis wrote, for the line under the title. */
export function summary(item: Item): string {
  for (const f of item.interests) if (f.summary) return f.summary;
  return item.text;
}

/** A YouTube item's video id, for its thumbnail, if it is one. */
export function youtubeId(item: Item): string | null {
  return /^https:\/\/youtube\.com\/watch\?v=([\w-]{6,})$/.exec(item.url)?.[1] ?? null;
}

/** The picture for an item: its own, or YouTube's still for a video. */
export function thumbnail(item: Item): string | null {
  if (item.thumbnail.startsWith('https://')) return item.thumbnail;
  const yt = youtubeId(item);
  return yt ? `https://i.ytimg.com/vi/${yt}/hqdefault.jpg` : null;
}
