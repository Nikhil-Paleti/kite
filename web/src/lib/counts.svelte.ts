// The numbers beside each place in the sidebar: unread items per interest,
// saved items and open ideas. Fetched on start, on coming back to the app,
// and after anything that changes them.

import { api } from './api';
import type { Counts } from './types';

export class CountsStore {
  current = $state<Counts | null>(null);
  error = $state<unknown>(null);

  async load() {
    try {
      this.current = await api.counts();
      this.error = null;
    } catch (e) {
      this.error = e;
    }
  }

  interestName(id: string): string | undefined {
    return this.current?.interests.find((i) => i.id === id)?.name;
  }
}
