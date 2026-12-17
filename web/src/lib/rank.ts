// Moving one interest in a ranked list.

/**
 * The list with the item `id` moved to index `to` (counted among the other
 * items, clamped to the ends). The same array back when nothing moves, so
 * callers can tell.
 */
export function moved<T extends { id: string }>(list: T[], id: string, to: number): T[] {
  const at = list.findIndex((x) => x.id === id);
  const item = list[at];
  if (!item) return list;
  const rest = list.filter((x) => x.id !== id);
  const n = Math.max(0, Math.min(rest.length, to));
  if (n === at) return list;
  return [...rest.slice(0, n), item, ...rest.slice(n)];
}
