// The settings screen: settings grouped by what they're for, and the
// changes you typed turned into one PATCH, checked first.

import type { Setting } from './types';

const GROUPS: [string, string][] = [
  ['slate', 'slate'],
  ['scoring', 'Scoring'],
  ['ideas', 'Ideas'],
  ['feed', 'Feed'],
  ['sources', 'Sources'],
  ['noise', 'Filtering'],
  ['hn', 'Hacker News'],
  ['hf', 'Hugging Face papers'],
  ['youtube', 'YouTube'],
  ['items', 'Items'],
  ['http', 'Network'],
];

/** Settings in groups, in a fixed order; any new prefix lands in Other. */
export function grouped(settings: Setting[]): { title: string; settings: Setting[] }[] {
  const out = GROUPS.map(([prefix, title]) => ({
    title,
    settings: settings.filter((s) => s.key.split('.')[0] === prefix),
  }));
  const known = new Set(GROUPS.map(([p]) => p));
  out.push({ title: 'Other', settings: settings.filter((s) => !known.has(s.key.split('.')[0] ?? '')) });
  return out.filter((g) => g.settings.length);
}

/** A setting's name without its group: scoring.endpoint_url is "endpoint url". */
export function label(key: string): string {
  return key.split('.').slice(1).join('.').replace(/_/g, ' ') || key;
}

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
