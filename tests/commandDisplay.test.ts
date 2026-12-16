import { describe, expect, test } from "bun:test";
import {
  formatCommandForApproval,
  hasInvisibleOrSpoofChars,
} from "../src/lib/commandDisplay";

describe("commandDisplay anti-spoofing & approval formatting (M1/M2)", () => {
  test("reveals U+180E, BiDi RLO, non-ASCII whitespace, and C0 controls while preserving normal newlines", () => {
    const sneaky = "git status\n\ncat -Path\u180E.env\u202E\u00A0\x07";
    const res = formatCommandForApproval(sneaky);
    expect(res.lineCount).toBe(3);
    expect(res.hasHiddenChars).toBe(true);
    expect(res.display).toContain("⟦U+180E⟧");
    expect(res.display).toContain("⟦U+202E⟧");
    expect(res.display).toContain("⟦U+00A0⟧");
    expect(res.display).toContain("⟦U+0007⟧");
    expect(res.display.split("\n").length).toBe(3);
  });

  test("keeps clean ASCII commands untouched", () => {
    const clean = "rg -n \"fn main\" src";
    const res = formatCommandForApproval(clean);
    expect(res.lineCount).toBe(1);
    expect(res.hasHiddenChars).toBe(false);
    expect(res.display).toBe(clean);
    expect(hasInvisibleOrSpoofChars(clean, true)).toBe(false);
  });

  test("distinguishes non-ASCII spaces for shell blocks vs regular prose code blocks", () => {
    const jpComment = "# 日本語コメント　全角スペース";
    expect(hasInvisibleOrSpoofChars(jpComment, false)).toBe(false);
    expect(hasInvisibleOrSpoofChars(jpComment, true)).toBe(true);
    expect(hasInvisibleOrSpoofChars("cat\u180E.env", false)).toBe(true);
  });
});
