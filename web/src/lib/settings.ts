// The settings screen: a setting's name, and the changes you typed turned
// into one PATCH, checked first. Which page shows what is settingsPages.ts.

import type { Setting } from './types';

/** Names people read, for the settings kite has today. */
const LABELS: Record<string, string> = {
  'ideas.week_days': 'Look back',
  'ideas.every_days': 'Ask for ideas every',
  'ideas.per_interest': 'Ideas per interest',
  'ideas.items_considered': 'Items read per interest',
  'feed.min_score': 'Lowest score for Today',
  'feed.today_hours': 'Today looks back',
  'feed.rank_weight_percent': 'How much rank counts',
  'http.timeout_seconds': 'Give up on a site after',
  'http.max_kb': 'Most to read from a site (KB)',
  'http.max_redirects': 'Redirects to follow',
  'http.private_addresses': 'Reach private addresses',
  'sources.default_minutes': 'Read a new source every',
  'sources.max_backoff_minutes': 'Longest wait after failures',
  'noise.blocked_domains': 'Blocked sites',
  'noise.blocked_words': 'Blocked words',
  'noise.hn_min_points': 'Fewest points',
  'share.read_pages': 'Read shared pages',
  'share.x_oembed_url': 'X oEmbed address',
  'share.page_kb': 'Most of a page to read (KB)',
  'bluesky.api_url': 'API address',
  'bluesky.posts_per_follow': 'Posts per follow',
  'bluesky.reposts': 'Keep reposts',
  'hn.api_url': 'Search API address',
  'hn.results_per_search': 'Stories per search',
  'hn.search_days': 'Search looks back',
  'hf.api_url': 'API address',
  'hf.papers_per_day': 'Papers per day',
  'youtube.api_key': 'API key',
  'youtube.api_url': 'API address',
  'youtube.daily_calls': 'Searches per day',
  'youtube.results_per_search': 'Videos per search',
  'youtube.search_days': 'Search looks back',
  'items.text_chars': 'Text kept per item',
  'items.keep_days': 'Keep unsaved items for',
  'ideas.by': 'Who makes ideas',
  'analysis.endpoint_url': 'API address',
  'analysis.endpoint_key': 'API key',
  'analysis.model': 'Model',
  'analysis.every_minutes': 'Analyze every',
  'analysis.batch_size': 'Items at a time',
  'analysis.daily_items': 'Most items sent a day',
  'analysis.lease_minutes': 'An analyzer holds items for',
  'analysis.feedback_examples': 'Examples of your taste',
};

/** A setting's name: from the list above, else its key without its group. */
export function label(key: string): string {
  if (LABELS[key]) return LABELS[key];
  const name = key.split('.').slice(1).join('.').replace(/_/g, ' ') || key;
  return name.charAt(0).toUpperCase() + name.slice(1);
}

/** The unit a number setting counts in, from the end of its key. */
export function unit(key: string): string | undefined {
  const m = /_(minutes|hours|days|seconds|chars|percent)$/.exec(key);
  if (!m) return undefined;
  return m[1] === 'chars' ? 'characters' : m[1];
}

/** Text settings that hold a list, separated by commas or new lines. */
export function isList(key: string): boolean {
  return key === 'noise.blocked_domains' || key === 'noise.blocked_words';
}

/** Settings few people change, shown under Advanced: the APIs' addresses. */
export function isAdvanced(key: string): boolean {
  return /\.api_url$/.test(key);
}

/** A list setting's items, the way kite reads them. */
export function splitList(text: string): string[] {
  return text
    .split(/[,\n]/)
    .map((t) => t.trim())
    .filter(Boolean);
}

/** Readable names for the choices of a choice setting. */
export const CHOICES: Record<string, Record<string, string>> = {
  'ideas.by': { agent: 'An agent, over MCP', api: 'kite, through the API', off: 'Nobody (off)' },
};

/**
 * What you typed: text for text, url, int and secret settings, true or
 * false for switches, null to put a setting back to its first-run value.
 */
export type Draft = Record<string, string | boolean | null>;

/** The PATCH body for a draft, or what's wrong with it. Unchanged keys are left out. */
export function patchOf(settings: Setting[], draft: Draft): { body: Record<string, unknown> } | { problem: string; key: string } {
  const body: Record<string, unknown> = {};
  for (const s of settings) {
    if (!(s.key in draft)) continue;
    const v = draft[s.key];
    if (v === null) {
      body[s.key] = null;
      continue;
    }
    switch (s.kind) {
      case 'int': {
        const text = String(v).trim();
        if (!/^-?\d+$/.test(text)) return { problem: 'Takes a whole number.', key: s.key };
        const n = Number(text);
        if (n < s.min || n > s.max) return { problem: `Takes ${s.min} to ${s.max}.`, key: s.key };
        if (n !== s.value) body[s.key] = n;
        break;
      }
      case 'bool':
        if (v !== s.value) body[s.key] = v;
        break;
      case 'secret':
        // Typing nothing leaves a secret as it is; Clear sends null.
        if (String(v) !== '') body[s.key] = String(v);
        break;
      default:
        if (String(v).trim() !== s.value) body[s.key] = String(v).trim();
    }
  }
  return { body };
}

/** Whether a setting differs from its first-run value, so Reset means something. */
export function changed(s: Setting): boolean {
  return s.kind === 'secret' ? s.set : s.value !== s.default;
}
