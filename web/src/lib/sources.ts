// The add and edit form for a source, and what it sends.

import type { Source, SourceKind } from './types';

export const KIND_NAMES: Record<string, string> = {
  rss: 'RSS or Atom feed',
  hf_papers: 'Hugging Face papers',
  hn_front: 'Hacker News front page',
  hn_search: 'Hacker News search',
  youtube_search: 'YouTube search',
};

export function kindName(kind: string): string {
  return KIND_NAMES[kind] ?? kind;
}

/** What the form holds; every field is text or a switch, as typed. */
export interface SourceForm {
  kind: string;
  name: string;
  /** One text per config key the kind takes, like url. */
  config: Record<string, string>;
  onlyMatching: boolean;
  /** '' for every interest. */
  interest: string;
  /** '' for kite's default. */
  every: string;
}

export function blankForm(kind: SourceKind | undefined): SourceForm {
  return {
    kind: kind?.kind ?? '',
    name: '',
    config: Object.fromEntries(Object.keys(kind?.config ?? {}).map((k) => [k, ''])),
    onlyMatching: false,
    interest: '',
    every: '',
  };
}

export function formOf(s: Source, kind: SourceKind | undefined): SourceForm {
  const config: Record<string, string> = {};
  for (const key of Object.keys(kind?.config ?? {})) {
    const v = s.config[key];
    config[key] = typeof v === 'string' ? v : Array.isArray(v) ? v.join('\n') : '';
  }
  return {
    kind: s.kind,
    name: s.name,
    config,
    onlyMatching: s.config.only_matching === true,
    interest: s.all_interests ? '' : (s.interests[0] ?? ''),
    every: String(s.every_minutes),
  };
}

/** The body for POST or PATCH /api/sources, or a problem to show on the form. */
export function bodyOf(f: SourceForm, adding: boolean): { body: Record<string, unknown> } | { problem: string } {
  const every = f.every.trim();
  if (every && !/^\d+$/.test(every)) return { problem: 'How often takes a whole number of minutes.' };
  const config: Record<string, unknown> = {};
  for (const [k, v] of Object.entries(f.config)) if (v.trim()) config[k] = v.trim();
  config.only_matching = f.onlyMatching;
  const body: Record<string, unknown> = {
    config,
    all_interests: !f.interest,
    interests: f.interest ? [f.interest] : [],
  };
  if (f.name.trim()) body.name = f.name.trim();
  if (every) body.every_minutes = Number(every);
  if (adding) body.kind = f.kind;
  return { body };
}
