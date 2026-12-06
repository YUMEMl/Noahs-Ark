import { describe, expect, it } from "bun:test";
import {
  expectedCodeForShortcut,
  matchesCtrlShortcut,
  normalizeShortcutKeyChar,
} from "../src/lib/shortcuts";

describe("shortcuts Japanese IME & Windows WebView2 resilience", () => {
  it("matches Ctrl+, even when Windows Japanese IME reports key='Process' or '、'", () => {
    expect(
      matchesCtrlShortcut(
        { key: "Process", code: "Comma", ctrlKey: true, metaKey: false },
        ",",
      ),
    ).toBe(true);

    expect(
      matchesCtrlShortcut(
        { key: "、", code: "Comma", ctrlKey: true, metaKey: false },
        ",",
      ),
    ).toBe(true);

    expect(
      matchesCtrlShortcut(
        { key: ",", code: "Comma", ctrlKey: true, metaKey: false },
        ",",
      ),
    ).toBe(true);
  });

  it("matches Ctrl+. and letter shortcuts under IME Process key", () => {
    expect(
      matchesCtrlShortcut(
        { key: "Process", code: "Period", ctrlKey: true, metaKey: false },
        ".",
      ),
    ).toBe(true);

    expect(
      matchesCtrlShortcut(
        { key: "Process", code: "KeyK", ctrlKey: true, metaKey: false },
        "k",
      ),
    ).toBe(true);

    expect(expectedCodeForShortcut("n")).toBe("KeyN");
    expect(expectedCodeForShortcut("b")).toBe("KeyB");
  });

  it("ignores repeated events, AltGr, Shift+Comma, and shortcut editor inputs", () => {
    expect(
      matchesCtrlShortcut(
        { key: ",", code: "Comma", ctrlKey: true, metaKey: false, repeat: true },
        ",",
      ),
    ).toBe(false);

    expect(
      matchesCtrlShortcut(
        { key: ",", code: "Comma", ctrlKey: true, metaKey: false, altKey: true },
        ",",
      ),
    ).toBe(false);

    expect(
      matchesCtrlShortcut(
        { key: "<", code: "Comma", ctrlKey: true, metaKey: false, shiftKey: true },
        ",",
      ),
    ).toBe(false);

    const fakeInput = {
      getAttribute: (name: string) =>
        name === "data-shortcut-input" ? "true" : null,
    } as unknown as EventTarget;
    expect(
      matchesCtrlShortcut(
        {
          key: ",",
          code: "Comma",
          ctrlKey: true,
          metaKey: false,
          target: fakeInput,
        },
        ",",
      ),
    ).toBe(false);
  });

  it("normalizes full-width Japanese punctuation and alphanumeric characters", () => {
    expect(normalizeShortcutKeyChar("、")).toBe(",");
    expect(normalizeShortcutKeyChar("。")).toBe(".");
    expect(normalizeShortcutKeyChar("Ｋ")).toBe("k");
  });
});
