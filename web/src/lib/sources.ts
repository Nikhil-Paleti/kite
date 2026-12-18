// The add and edit form for a source, and what it sends.

import type { SharedLink, Source, SourceKind } from './types';

export const KIND_NAMES: Record<string, string> = {
  rss: 'RSS or Atom feed',
  bluesky: 'Bluesky',
  hf_papers: 'Hugging Face papers',
  hn_front: 'Hacker News front page',
  hn_search: 'Hacker News search',
  youtube_search: 'YouTube search',
  agent: 'An agent, over MCP',
  shared: 'Shared links',
};

/** Whether kite pulls a kind on a schedule: not an agent's, not Shared. */
export function pulled(kind: string): boolean {
  return kind !== 'agent' && kind !== 'shared';
}

/** Whether Add source offers a kind: kite makes Shared itself. */
export function addable(kind: string): boolean {
  return kind !== 'shared';
}

/** What adding a link did, in a few words. */
export function sharedWords(out: SharedLink): string {
  if (!out.new) return 'kite already had that link';
  if (out.page.ok || out.page.message === 'the title and text came with it') return 'Link added to Shared';
  return `Link added to Shared, without its page: ${out.page.message}`;
}

export function kindName(kind: string): string {
  return KIND_NAMES[kind] ?? kind;
}

/** How often, in words: every 30 minutes, every hour, every 2 days. */
export function everyWords(minutes: number): string {
  const [n, unit] =
    minutes % 1440 === 0 ? [minutes / 1440, 'day'] : minutes % 60 === 0 ? [minutes / 60, 'hour'] : [minutes, 'minute'];
  return n === 1 ? `every ${unit}` : `every ${n} ${unit}s`;
}

export type Unit = 'minutes' | 'hours' | 'days';
const MINUTES: Record<Unit, number> = { minutes: 1, hours: 60, days: 1440 };

/** A schedule in the largest whole unit, for the form. */
export function splitEvery(minutes: number): { every: string; unit: Unit } {
  if (minutes % 1440 === 0) return { every: String(minutes / 1440), unit: 'days' };
  if (minutes % 60 === 0) return { every: String(minutes / 60), unit: 'hours' };
  return { every: String(minutes), unit: 'minutes' };
}

/** What the form holds; every field is text or a switch, as typed. */
export interface SourceForm {
  kind: string;
  name: string;
  /** One text per config key the kind takes: url, or searches or follows one per line. */
  config: Record<string, string>;
  /** Feeds every interest that's on, or only `interests`. */
  all: boolean;
  interests: string[];
  /** '' for kite's default, sources.default_minutes. */
  every: string;
  unit: Unit;
  enabled: boolean;
}

export function blankForm(kind: SourceKind | undefined): SourceForm {
  return {
    kind: kind?.kind ?? '',
    name: '',
    config: Object.fromEntries(Object.keys(kind?.config ?? {}).map((k) => [k, ''])),
    all: true,
    interests: [],
    every: '',
    unit: 'hours',
    enabled: true,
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
    all: s.all_interests,
    interests: [...s.interests],
    ...splitEvery(s.every_minutes),
    enabled: s.enabled,
  };
}

/** The body for POST or PATCH /api/sources, or a problem to show on the form. */
export function bodyOf(f: SourceForm, adding: boolean): { body: Record<string, unknown> } | { problem: string } {
  const every = f.every.trim();
  if (every && !/^[1-9]\d*$/.test(every)) return { problem: 'How often takes a whole number.' };
  if (!f.all && f.interests.length === 0) return { problem: 'Pick at least one interest, or feed them all.' };
  const config: Record<string, unknown> = {};
  for (const [k, v] of Object.entries(f.config)) if (v.trim()) config[k] = v.trim();
  const body: Record<string, unknown> = {
    config,
    all_interests: f.all,
    interests: f.all ? [] : f.interests,
  };
  if (f.name.trim()) body.name = f.name.trim();
  if (every) body.every_minutes = Number(every) * MINUTES[f.unit];
  if (adding) body.kind = f.kind;
  else body.enabled = f.enabled;
  return { body };
}
