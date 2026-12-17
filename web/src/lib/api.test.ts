import { describe, expect, it } from 'vitest';
import { Api, HttpError, SignedOut, problem } from './api';

function answer(status: number, body: unknown, type = 'application/json'): typeof fetch {
  return async () =>
    new Response(typeof body === 'string' ? body : JSON.stringify(body), {
      status,
      headers: { 'content-type': type },
    });
}

describe('Api', () => {
  it('asks for a feed with its query', async () => {
    let asked = '';
    const api = new Api('', async (url) => {
      asked = String(url);
      return new Response('{"items":[]}', { headers: { 'content-type': 'application/json' } });
    });
    await api.feed({ view: 'interest', interest: 'ml', before: 9, limit: 20 });
    expect(asked).toBe('/api/feed?view=interest&interest=ml&before=9&limit=20');
  });

  it('treats a 401 as signed out', async () => {
    await expect(new Api('', answer(401, {})).counts()).rejects.toBeInstanceOf(SignedOut);
  });

  it("passes on the server's message", async () => {
    const err = await new Api('', answer(400, { error: { code: 'bad_request', message: 'no view' } }))
      .counts()
      .catch((e: unknown) => e);
    expect(err).toBeInstanceOf(HttpError);
    expect(problem(err)).toBe('no view');
  });

  it('says so when a web page comes back instead of data', async () => {
    const err = await new Api('', answer(200, '<html>', 'text/html')).counts().catch((e: unknown) => e);
    expect(problem(err)).toMatch(/web page/);
  });
});
