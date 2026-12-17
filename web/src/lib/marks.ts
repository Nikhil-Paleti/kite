// What you do to an item: read, save, hide, thumbs. The app shows the change
// at once and puts it back if kite refuses it.

import type { Item, View } from './types';

export interface Mark {
  read?: boolean;
  saved?: boolean;
  hidden?: boolean;
  /** 1 thumbs up, -1 thumbs down, 0 neither. */
  feedback?: number;
}

/** The item as it will be once the mark is kept. */
export function applyMark(item: Item, mark: Mark): Item {
  return {
    ...item,
    read: mark.read ?? item.read,
    saved: mark.saved ?? item.saved,
    hidden: mark.hidden ?? item.hidden,
    feedback: mark.feedback ?? item.feedback,
  };
}

/** The mark that takes `mark` back on `item`, as it was before. */
export function undoOf(item: Item, mark: Mark): Mark {
  const back: Mark = {};
  if (mark.read !== undefined) back.read = item.read;
  if (mark.saved !== undefined) back.saved = item.saved;
  if (mark.hidden !== undefined) back.hidden = item.hidden;
  if (mark.feedback !== undefined) back.feedback = item.feedback;
  return back;
}

/** Whether an item still belongs in a feed: hidden ones leave every feed, unsaved ones leave Saved. */
export function belongs(view: View, item: Item): boolean {
  if (item.hidden) return false;
  return view !== 'saved' || item.saved;
}

/** Thumbs: pressing the one already on takes it off. */
export function thumbs(item: Item, up: boolean): number {
  const want = up ? 1 : -1;
  return item.feedback === want ? 0 : want;
}
