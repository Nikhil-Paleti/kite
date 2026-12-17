import { describe, expect, it } from 'vitest';
import { moved } from './rank';

const L = ['a', 'b', 'c', 'd'].map((id) => ({ id }));
const ids = (l: { id: string }[]) => l.map((x) => x.id).join('');

describe('moving an interest', () => {
  it('moves one up or down, counting the others', () => {
    expect(ids(moved(L, 'c', 0))).toBe('cabd');
    expect(ids(moved(L, 'a', 3))).toBe('bcda');
    expect(ids(moved(L, 'b', 2))).toBe('acbd');
  });

  it('stops at the ends', () => {
    expect(ids(moved(L, 'a', -1))).toBe('abcd');
    expect(ids(moved(L, 'd', 9))).toBe('abcd');
  });

  it('gives the same list back when nothing moves', () => {
    expect(moved(L, 'b', 1)).toBe(L);
    expect(moved(L, 'zz', 0)).toBe(L);
  });
});
