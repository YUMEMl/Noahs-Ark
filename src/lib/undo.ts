// Undo by inverse operation.
//
// An Undo toast stays up for a few seconds, and other changes can land in that time
// (another item removed, a toggle flipped, the prompt edited). Restoring a snapshot taken
// before the action would silently revert those too. These helpers undo only the one
// change the toast is about, and do nothing if that change has already been overtaken.

/**
 * Put a removed item back where it was. Returns the new list, or `null` when the item is
 * already there again (so Undo pressed twice, or re-added by hand, changes nothing).
 * Items removed or added since are left exactly as they are.
 */
export function reinsertRemoved<T extends { id: string }>(
  current: readonly T[],
  removed: T,
  originalIndex: number,
): T[] | null {
  if (current.some((item) => item.id === removed.id)) return null;
  const at = Math.max(0, Math.min(originalIndex, current.length));
  return [...current.slice(0, at), removed, ...current.slice(at)];
}

/**
 * Undo a value change only while the value is still what the action set. Returns the value
 * to restore, or `null` when it has been changed again since (that newer change wins).
 */
export function revertIfUnchanged<T>(current: T, setByAction: T, previous: T): T | null {
  return current === setByAction ? previous : null;
}
