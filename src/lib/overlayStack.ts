// One stack for everything that floats above the page: menus, popovers, the lightbox,
// the right-click menu, Quick Ask, an armed delete button.
//
// Before, each of them listened to Esc and outside clicks on its own, so one Esc closed
// every open layer at once (for example the right-click menu and the lightbox under it).
// Now a single capture-phase listener hands Esc to the topmost layer only, and an outside
// click closes the layers above the one it landed in. It calls preventDefault() when it uses Esc, which keeps the app rule: the
// stop-generation shortcut (a bubble listener in App) runs only when nothing else used Esc.

import { useEffect, useRef, type RefObject } from "react";

export interface OverlayEntry {
  id: number;
  close: () => void;
  /** Clicks inside these elements don't count as "outside". */
  contains: (target: Node) => boolean;
  closeOnOutsideClick: boolean;
}

const stack: OverlayEntry[] = [];
let nextId = 1;
let listening = false;

/** The layer that should receive Esc and outside clicks, if any. */
export function topOverlay(entries: readonly OverlayEntry[] = stack): OverlayEntry | undefined {
  return entries[entries.length - 1];
}

/** Number of open layers (for tests and debugging). */
export function overlayDepth(): number {
  return stack.length;
}

function onKeyDown(event: KeyboardEvent) {
  if (event.key !== "Escape" || event.defaultPrevented || event.isComposing) return;
  const top = topOverlay();
  if (!top) return;
  event.preventDefault();
  top.close();
}

/**
 * Which layers a pointer-down closes: walking down from the top, every layer the click is
 * outside of, until one that contains the click (it stays open, and so does everything
 * under it) or one that doesn't close on outside clicks (the lightbox handles its own backdrop).
 */
export function layersClosedByPointer(
  entries: readonly OverlayEntry[],
  target: Node | null,
): OverlayEntry[] {
  const closed: OverlayEntry[] = [];
  for (let i = entries.length - 1; i >= 0; i--) {
    const entry = entries[i];
    if (target && entry.contains(target)) break;
    if (!entry.closeOnOutsideClick) break;
    closed.push(entry);
  }
  return closed;
}

function onPointerDown(event: PointerEvent) {
  const target = event.target instanceof Node ? event.target : null;
  for (const entry of layersClosedByPointer(stack, target)) entry.close();
}

function ensureListening() {
  if (listening || typeof window === "undefined") return;
  listening = true;
  window.addEventListener("keydown", onKeyDown, true);
  window.addEventListener("pointerdown", onPointerDown, true);
}

/** Put a layer on top. Returns the function that removes it (wherever it is by then). */
export function pushOverlay(entry: Omit<OverlayEntry, "id">): () => void {
  ensureListening();
  const full: OverlayEntry = { ...entry, id: nextId++ };
  stack.push(full);
  return () => {
    const index = stack.findIndex((e) => e.id === full.id);
    if (index >= 0) stack.splice(index, 1);
  };
}

interface UseOverlayOptions {
  /** Elements that belong to this layer (the popover and the button that opened it). */
  refs?: ReadonlyArray<RefObject<HTMLElement | null>>;
  /** Extra test for "inside", e.g. any of several trigger buttons. */
  isInside?: (target: Node) => boolean;
  /** Close when the pointer goes down outside `refs`. Default true. */
  closeOnOutsideClick?: boolean;
}

/**
 * Register a layer while `open` is true. `onClose` runs when this layer is on top and the
 * user presses Esc or clicks outside it. Returns `isTopmost()`, for layers that handle
 * other keys (arrows, Enter) and should do so only when nothing is open above them.
 */
export function useOverlay(
  open: boolean,
  onClose: () => void,
  options: UseOverlayOptions = {},
): () => boolean {
  const closeRef = useRef(onClose);
  closeRef.current = onClose;
  const refsRef = useRef(options.refs ?? []);
  refsRef.current = options.refs ?? [];
  const isInsideRef = useRef(options.isInside);
  isInsideRef.current = options.isInside;
  const closeOnOutsideClick = options.closeOnOutsideClick ?? true;
  const idRef = useRef<number | null>(null);

  useEffect(() => {
    if (!open) return;
    const remove = pushOverlay({
      close: () => closeRef.current(),
      contains: (target) =>
        refsRef.current.some((r) => r.current?.contains(target) ?? false) ||
        (isInsideRef.current?.(target) ?? false),
      closeOnOutsideClick,
    });
    idRef.current = topOverlay()?.id ?? null;
    return () => {
      idRef.current = null;
      remove();
    };
  }, [open, closeOnOutsideClick]);

  const isTopmostRef = useRef(() => idRef.current !== null && topOverlay()?.id === idRef.current);
  return isTopmostRef.current;
}
