import { describe, expect, test } from "bun:test";
import { reinsertRemoved, revertIfUnchanged } from "../src/lib/undo";

const a = { id: "a" };
const b = { id: "b" };
const c = { id: "c" };

describe("undo by inverse operation", () => {
  test("undoing one removal leaves a later removal in place", () => {
    // Remove a, then b; undo a. b must stay removed (a snapshot restore would bring it back).
    const afterBoth = [c];
    expect(reinsertRemoved(afterBoth, a, 0)).toEqual([a, c]);
  });

  test("the item goes back to its old position when it still fits", () => {
    expect(reinsertRemoved([a, c], b, 1)).toEqual([a, b, c]);
    expect(reinsertRemoved([a], c, 5)).toEqual([a, c]);
  });

  test("pressing undo twice changes nothing the second time", () => {
    expect(reinsertRemoved([a, b], b, 1)).toBeNull();
  });

  test("a value is restored only while it is still what the action set", () => {
    expect(revertIfUnchanged("concise", "concise", "old prompt")).toBe("old prompt");
    // Edited again after the action: the newer edit wins.
    expect(revertIfUnchanged("my edit", "concise", "old prompt")).toBeNull();
  });
});
