import { describe, expect, it } from 'vitest';
import { href, parse, shared, type Route } from './route';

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
    const share: Route = { page: 'share', url: 'https://a.example/x?y=1&z=2', title: 'A & B' };
    const at = new URL(href(share), 'https://kite.example');
    expect(parse(at.pathname, at.search)).toEqual(share);
    expect(parse('/share')).toEqual({ page: 'share', url: '', title: '' });
  });

  it('reads a link shared from another app', () => {
    expect(shared('?url=https%3A%2F%2Fa.example%2Fp&title=A%20post')).toEqual({ url: 'https://a.example/p', title: 'A post' });
    // The address in the text, as many Android apps send it.
    expect(shared('?text=Look%20at%20this%20https%3A%2F%2Fb.example%2Fq%3Fr%3D1')).toEqual({
      url: 'https://b.example/q?r=1',
      title: 'Look at this',
    });
    expect(shared('?title=Ignored%3F&text=https%3A%2F%2Fc.example')).toEqual({ url: 'https://c.example', title: 'Ignored?' });
    expect(shared('?url=https%3A%2F%2Fd.example&title=https%3A%2F%2Fd.example')).toEqual({ url: 'https://d.example', title: '' });
    expect(shared('')).toEqual({ url: '', title: '' });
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
