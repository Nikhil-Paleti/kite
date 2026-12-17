import { describe, expect, it } from 'vitest';
import { applyMark, belongs, thumbs, undoOf } from './marks';
import type { Item } from './types';

const item = {
  id: 1,
  read: false,
  saved: true,
  hidden: false,
  feedback: 0,
} as Item;

describe('marks', () => {
  it('applies a mark and undoes only what it changed', () => {
    const mark = { saved: false, feedback: 1 };
    const after = applyMark(item, mark);
    expect(after).toMatchObject({ read: false, saved: false, feedback: 1 });
    expect(undoOf(item, mark)).toEqual({ saved: true, feedback: 0 });
    expect(applyMark(after, undoOf(item, mark))).toEqual(item);
  });

  it('takes hidden items out of every feed and unsaved ones out of Saved', () => {
    expect(belongs('today', applyMark(item, { hidden: true }))).toBe(false);
    expect(belongs('saved', applyMark(item, { saved: false }))).toBe(false);
    expect(belongs('all', applyMark(item, { saved: false }))).toBe(true);
  });

  it('turns a thumb off when pressed again', () => {
    expect(thumbs(item, true)).toBe(1);
    expect(thumbs({ ...item, feedback: 1 }, true)).toBe(0);
    expect(thumbs({ ...item, feedback: 1 }, false)).toBe(-1);
  });
});
