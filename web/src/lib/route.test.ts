import { describe, expect, it } from 'vitest';
import { href, parse, type Route } from './route';

describe('routes', () => {
  it('round-trips every screen through its address', () => {
    const routes: Route[] = [
      { page: 'feed', view: 'today' },
      { page: 'feed', view: 'saved' },
      { page: 'feed', view: 'all' },
      { page: 'feed', view: 'interest', interest: 'ml systems/2' },
      { page: 'browse' },
      { page: 'ideas' },
      { page: 'interests' },
      { page: 'sources' },
      { page: 'source', id: 12 },
      { page: 'settings' },
      { page: 'settings', section: 'youtube' },
    ];
    for (const r of routes) expect(parse(href(r))).toEqual(r);
  });

  it('sends old addresses to where they live now', () => {
    expect(parse('/research')).toEqual({ page: 'feed', view: 'all' });
    expect(parse('/hn')).toEqual({ page: 'feed', view: 'all' });
    expect(parse('/youtube')).toEqual({ page: 'feed', view: 'all' });
  });

  it('sends unknown or broken addresses to Today', () => {
    expect(parse('/nope')).toEqual({ page: 'feed', view: 'today' });
    expect(parse('/i/%E0%A4%A')).toEqual({ page: 'feed', view: 'today' });
    expect(parse('/i/a/b')).toEqual({ page: 'feed', view: 'today' });
    expect(parse('/sources/x')).toEqual({ page: 'feed', view: 'today' });
    expect(parse('/sources/0')).toEqual({ page: 'feed', view: 'today' });
  });
});
