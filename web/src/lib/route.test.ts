import { describe, expect, it } from 'vitest';
import { href, parse, type Route } from './route';

describe('routes', () => {
  it('round-trips every screen through its address', () => {
    const routes: Route[] = [
      { page: 'feed', view: 'today' },
      { page: 'feed', view: 'hn' },
      { page: 'feed', view: 'arxiv' },
      { page: 'feed', view: 'hf' },
      { page: 'feed', view: 'blogs' },
      { page: 'feed', view: 'youtube' },
      { page: 'feed', view: 'saved' },
      { page: 'feed', view: 'all' },
      { page: 'feed', view: 'interest', interest: 'ml systems/2' },
      { page: 'browse' },
      { page: 'ideas' },
      { page: 'interests' },
      { page: 'settings' },
      { page: 'settings', section: 'youtube' },
    ];
    for (const r of routes) expect(parse(href(r))).toEqual(r);
  });

  it('sends old addresses to where they live now', () => {
    expect(parse('/research')).toEqual({ page: 'feed', view: 'arxiv' });
    expect(parse('/sources')).toEqual({ page: 'settings' });
  });

  it('sends unknown or broken addresses to Today', () => {
    expect(parse('/nope')).toEqual({ page: 'feed', view: 'today' });
    expect(parse('/i/%E0%A4%A')).toEqual({ page: 'feed', view: 'today' });
    expect(parse('/i/a/b')).toEqual({ page: 'feed', view: 'today' });
  });
});
