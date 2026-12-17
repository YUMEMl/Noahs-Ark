import { describe, expect, test } from "bun:test";
import {
  layersClosedByPointer,
  overlayDepth,
  pushOverlay,
  topOverlay,
  type OverlayEntry,
} from "../src/lib/overlayStack";
import { isPermanentVoiceFailure, nextComposerMenu } from "../src/components/InputBar";

function layer(id: number, inside: Node[] = [], closeOnOutsideClick = true): OverlayEntry {
  return { id, close: () => {}, contains: (t) => inside.includes(t), closeOnOutsideClick };
}

describe("overlay stack", () => {
  test("Esc goes to the layer opened last, and removing a layer from the middle keeps the order", () => {
    const closed: string[] = [];
    const removeLightbox = pushOverlay({ close: () => closed.push("lightbox"), contains: () => false, closeOnOutsideClick: false });
    const removeMenu = pushOverlay({ close: () => closed.push("menu"), contains: () => false, closeOnOutsideClick: true });
    topOverlay()?.close();
    expect(closed).toEqual(["menu"]);
    removeLightbox();
    expect(overlayDepth()).toBe(1);
    topOverlay()?.close();
    expect(closed).toEqual(["menu", "menu"]);
    removeMenu();
    expect(overlayDepth()).toBe(0);
    expect(topOverlay()).toBeUndefined();
  });

  test("a click closes every layer above the one it lands in", () => {
    const inMenu = {} as Node;
    const inArmedButton = {} as Node;
    const outside = {} as Node;
    const menu = layer(1, [inMenu, inArmedButton]);
    const armed = layer(2, [inArmedButton]);
    // Click elsewhere in the menu: only the armed button disarms.
    expect(layersClosedByPointer([menu, armed], inMenu).map((l) => l.id)).toEqual([2]);
    // Click outside everything: both close.
    expect(layersClosedByPointer([menu, armed], outside).map((l) => l.id)).toEqual([2, 1]);
    // Click on the armed button itself: nothing closes.
    expect(layersClosedByPointer([menu, armed], inArmedButton)).toEqual([]);
  });

  test("a layer that handles its own backdrop stops the walk", () => {
    const lightbox = layer(1, [], false);
    const contextMenu = layer(2);
    expect(layersClosedByPointer([lightbox, contextMenu], {} as Node).map((l) => l.id)).toEqual([2]);
  });
});

describe("composer menus", () => {
  test("opening one menu closes the other, and closing a closed menu changes nothing", () => {
    expect(nextComposerMenu("model", "plus", true)).toBe("plus");
    expect(nextComposerMenu("model", "plus", false)).toBe("model");
    expect(nextComposerMenu("plus", "plus", (open) => !open)).toBeNull();
    expect(nextComposerMenu(null, "perm", (open) => !open)).toBe("perm");
  });
});

describe("voice input fallback", () => {
  test("only lasting failures switch the mic button to the Win+H guide", () => {
    expect(isPermanentVoiceFailure("service-not-allowed")).toBe(true);
    expect(isPermanentVoiceFailure("network")).toBe(true);
    // A denied prompt or silence can work next time.
    expect(isPermanentVoiceFailure("not-allowed")).toBe(false);
    expect(isPermanentVoiceFailure("no-speech")).toBe(false);
    expect(isPermanentVoiceFailure(undefined)).toBe(false);
  });
});
