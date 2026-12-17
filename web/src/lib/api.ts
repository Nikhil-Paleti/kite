// Talking to the kite server. Every request goes through the login proxy in
// front of kite; when it no longer knows this browser (signed out, session
// ended or revoked) the answer is a 401 or a redirect to its sign-in page,
// and the app treats both as signed out.

import type { Mark } from './marks';
import type { Counts, Idea, IdeaState, Item, JobRun, Source, SourcesList, View } from './types';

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
    if (q.before !== undefined) params.set('before', String(q.before));
    if (q.limit !== undefined) params.set('limit', String(q.limit));
    const body = await this.json<{ items: Item[] }>(`/api/feed?${params}`);
    return body.items;
  }

  /** Marks an item read, saved, hidden or thumbed; returns it as it now stands. */
  mark(id: number, mark: Mark): Promise<Item> {
    return this.json(`/api/items/${id}`, { method: 'PATCH', body: mark });
  }

  async ideas(state: IdeaState): Promise<Idea[]> {
    const body = await this.json<{ ideas: Idea[] }>(`/api/ideas?state=${state}`);
    return body.ideas;
  }

  /** Makes the idea a slate task; returns it with the task's name. */
  sendIdea(id: number): Promise<Idea> {
    return this.json(`/api/ideas/${id}/send`, { method: 'POST' });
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

  /** Reads a source now; returns it with how the read went. */
  runSource(id: number): Promise<Source> {
    return this.json(`/api/sources/${id}/run`, { method: 'POST' });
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
