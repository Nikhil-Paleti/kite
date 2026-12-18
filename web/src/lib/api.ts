// Talking to the kite server. Every request goes through the login proxy in
// front of kite; when it no longer knows this browser (signed out, session
// ended or revoked) the answer is a 401 or a redirect to its sign-in page,
// and the app treats both as signed out.

import type { Mark } from './marks';
import type {
  Counts,
  Idea,
  IdeaState,
  Interest,
  InterestsStatus,
  Item,
  JobRun,
  AnalysisStatus,
  Setting,
  SharedLink,
  Source,
  SourcesList,
  View,
  Waiting,
} from './types';

export class SignedOut extends Error {
  constructor() {
    super('signed out');
  }
}

export class HttpError extends Error {
  constructor(
    readonly status: number,
    message: string,
  ) {
    super(message);
  }
}

export interface FeedQuery {
  view: View;
  interest?: string;
  /** All only: items this source found. */
  source?: number;
  /** All only: analyzed items, or ones not analyzed yet. */
  analyzed?: boolean;
  /** Only items older than this id: the next page. */
  before?: number;
  limit?: number;
}

export class Api {
  constructor(
    private base = '',
    private fetcher: typeof fetch = (...args) => fetch(...args),
  ) {}

  async json<T>(path: string, init: { method?: string; body?: unknown } = {}): Promise<T> {
    const headers: Record<string, string> = { accept: 'application/json' };
    if (init.body !== undefined) headers['content-type'] = 'application/json';
    const res = await this.fetcher(this.base + path, {
      method: init.method ?? 'GET',
      body: init.body === undefined ? undefined : JSON.stringify(init.body),
      headers,
      credentials: 'same-origin',
      // A redirect means the login service wants a sign-in; don't follow it here.
      redirect: 'manual',
      cache: 'no-store',
    });
    if (res.type === 'opaqueredirect' || res.status === 401 || (res.status >= 300 && res.status < 400)) {
      throw new SignedOut();
    }
    if (!res.ok) {
      let message = `kite answered ${res.status}`;
      try {
        const body = (await res.json()) as { error?: { message?: string } };
        message = body.error?.message ?? message;
      } catch {
        // Not JSON; keep the status.
      }
      throw new HttpError(res.status, message);
    }
    // A Wi-Fi sign-in page or a misrouted proxy answers 200 with a web
    // page. Say so, rather than showing an empty feed.
    if (!res.headers.get('content-type')?.includes('application/json')) {
      throw new HttpError(res.status, "the answer was a web page, not kite's data");
    }
    return (await res.json()) as T;
  }

  async feed(q: FeedQuery): Promise<Item[]> {
    const params = new URLSearchParams({ view: q.view });
    if (q.interest) params.set('interest', q.interest);
    if (q.source !== undefined) params.set('source', String(q.source));
    if (q.analyzed !== undefined) params.set('analyzed', String(q.analyzed));
    if (q.before !== undefined) params.set('before', String(q.before));
    if (q.limit !== undefined) params.set('limit', String(q.limit));
    const body = await this.json<{ items: Item[] }>(`/api/feed?${params}`);
    return body.items;
  }

  /** Today: ranked items, then what waits to be analyzed. */
  today(limit: number): Promise<{ items: Item[]; waiting: Waiting }> {
    return this.json(`/api/feed?view=today&limit=${limit}`);
  }

  /** Clears an item's analysis so the next run analyzes it again. */
  analyzeAgain(id: number): Promise<Item> {
    return this.json(`/api/items/${id}/analyze-again`, { method: 'POST' });
  }

  /** Marks an item read, saved, hidden or thumbed; returns it as it now stands. */
  mark(id: number, mark: Mark): Promise<Item> {
    return this.json(`/api/items/${id}`, { method: 'PATCH', body: mark });
  }

  async ideas(state: IdeaState): Promise<Idea[]> {
    const body = await this.json<{ ideas: Idea[] }>(`/api/ideas?state=${state}`);
    return body.ideas;
  }

  /** Sets an idea aside, or brings it back. */
  dismissIdea(id: number, on: boolean): Promise<Idea> {
    return this.json(`/api/ideas/${id}/dismiss`, { method: on ? 'POST' : 'DELETE' });
  }

  /** Asks kite to make this week's ideas now (only when it scores through an API). */
  makeIdeas(): Promise<{ last_run: JobRun | null }> {
    return this.json('/api/ideas/run', { method: 'POST' });
  }

  sources(): Promise<SourcesList> {
    return this.json('/api/sources');
  }

  addSource(body: Record<string, unknown>): Promise<Source> {
    return this.json('/api/sources', { method: 'POST', body });
  }

  changeSource(id: number, body: Record<string, unknown>): Promise<Source> {
    return this.json(`/api/sources/${id}`, { method: 'PATCH', body });
  }

  removeSource(id: number): Promise<unknown> {
    return this.json(`/api/sources/${id}`, { method: 'DELETE' });
  }

  /** Adds a link to the Shared source. */
  share(body: Record<string, string>): Promise<SharedLink> {
    return this.json('/api/shared', { method: 'POST', body });
  }

  /** Reads a source now; returns it with how the read went. */
  runSource(id: number): Promise<Source> {
    return this.json(`/api/sources/${id}/run`, { method: 'POST' });
  }

  async settings(): Promise<Setting[]> {
    return (await this.json<{ settings: Setting[] }>('/api/settings')).settings;
  }

  /** Changes several settings at once, all or nothing; returns them all. */
  async changeSettings(body: Record<string, unknown>): Promise<Setting[]> {
    return (await this.json<{ settings: Setting[] }>('/api/settings', { method: 'PATCH', body })).settings;
  }

  analysis(): Promise<AnalysisStatus> {
    return this.json('/api/analysis');
  }

  /** Analyzes what's waiting now, through the API set in Settings. */
  analyzeNow(): Promise<AnalysisStatus> {
    return this.json('/api/analysis/run', { method: 'POST' });
  }

  interests(): Promise<InterestsStatus> {
    return this.json('/api/interests');
  }

  /** Adds an interest in kite, switched on. */
  addInterest(body: { name: string; why: string }): Promise<Interest> {
    return this.json('/api/interests', { method: 'POST', body });
  }

  /** Switches an interest on or off, or changes its name or why. */
  changeInterest(id: string, body: { on?: boolean; name?: string; why?: string }): Promise<Interest> {
    return this.json(`/api/interests/${encodeURIComponent(id)}`, { method: 'PATCH', body });
  }

  /** Ranks every interest in this order, first-ranked first. */
  rankInterests(ids: string[]): Promise<InterestsStatus> {
    return this.json('/api/interests/order', { method: 'PUT', body: { ids } });
  }

  /** Removes an interest; its items stay. */
  async removeInterest(id: string): Promise<void> {
    await this.json(`/api/interests/${encodeURIComponent(id)}`, { method: 'DELETE' });
  }

  counts(): Promise<Counts> {
    return this.json('/api/feed/counts');
  }
}

export const api = new Api();

/** Words for an error, for a toast or an empty page. */
export function problem(e: unknown): string {
  if (e instanceof SignedOut) return 'You are signed out.';
  if (e instanceof HttpError) return e.message;
  if (e instanceof TypeError) return "kite can't be reached. Check your connection.";
  return e instanceof Error ? e.message : String(e);
}
