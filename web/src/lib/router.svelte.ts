// The current screen, kept in step with the address bar and Back.

import { href, parse, same, type Route } from './route';

export class Router {
  route = $state<Route>(parse(location.pathname, location.search));

  constructor() {
    addEventListener('popstate', () => (this.route = parse(location.pathname, location.search)));
  }

  go(to: Route) {
    if (same(to, this.route)) return;
    history.pushState(null, '', href(to));
    this.route = to;
    scrollTo({ top: 0 });
  }

  /** For a link's onclick: moves in the app, unless a key asks for a new tab. */
  link(to: Route) {
    return (e: MouseEvent) => {
      if (e.metaKey || e.ctrlKey || e.shiftKey || e.altKey || e.button !== 0) return;
      e.preventDefault();
      this.go(to);
    };
  }
}
