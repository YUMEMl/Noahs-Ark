import { describe, expect, test } from "bun:test";
import {
  findArithmeticMismatches as find,
  formatCheckedResult,
} from "../src/lib/arithmeticCheck";

describe("findArithmeticMismatches", () => {
  test("reports wrong results that a local model really wrote", () => {
    const cases: [string, number][] = [
      ["(3480 * 27) + (1250 * 14) + 1800 = 92900", 113260],
      ["18600 * 0.85 * 1.1 = 17415", 17391],
      ["1,340 * 6.5 * 18 = 156,060", 156780],
      ["Aのスコア: 8*0.5 + 6*0.3 + 5*0.2 = 5.8", 6.8],
      ["((0.7*240) + (0.3*-90)) = 138", 141],
      ["B構成比: 140/(150+140+95)*100≈34.8%", 36.3636363636],
      ["(150+140+95) = 400", 385],
    ];
    for (const [text, actual] of cases) {
      const found = find(text);
      expect(found, text).toHaveLength(1);
      expect(found[0].actual, text).toBeCloseTo(actual, 6);
    }
    expect(find("合計は 3480*27 + 1800 = 92,900円 です。")[0]).toEqual({
      expression: "3480*27 + 1800",
      stated: "92,900円",
      actual: 95760,
      percent: false,
    });
  });

  test("reads units, scales, Markdown and LaTeX", () => {
    expect(find("3,480円 × 27個 = 93,960円")).toEqual([]);
    expect(find("3,480円 × 27個 = 92,960円")[0]?.actual).toBe(93960);
    expect(find("3万円 × 5 = 15万円")).toEqual([]);
    expect(find("3万円 + 5,000円 = 35,000円")).toEqual([]);
    expect(find("3万円 × 5 = 16万円")[0]?.actual).toBe(150000);
    expect(find("0.7×240 − 0.3×90 = 141万円")).toEqual([]);
    expect(find("- **12 × 4 = 50**")[0]?.actual).toBe(48);
    expect(find("$12 \\times 4 = 50$")[0]?.actual).toBe(48);
    expect(find("12 x 4 = 50")[0]?.actual).toBe(48);
    expect(find("（12 + 4 = 17）")[0]?.expression).toBe("12 + 4");
    expect(find("310 - 275 = -35")[0]?.actual).toBe(35);
  });

  test("accepts rounding, percentages and approximate results", () => {
    for (const ok of [
      "218/485*100 = 44.9",
      "218/485 = 44.9%",
      "218 / 485 = 0.449",
      "200 / 3 = 66.6",
      "200 / 3 = 66.7",
      "7 / 2 = 3",
      "18,600 × 15% = 2,790",
      "100% - 15% = 85%",
      "100 + 10% = 110",
      "0.1 + 0.2 = 0.3",
      "4,827 × 369 ≈ 1,780,000",
      "365 × 24 = 約8,800",
    ]) {
      expect(find(ok), ok).toEqual([]);
    }
    expect(find("4,827 × 369 ≈ 1,500,000")).toHaveLength(1);
  });

  test("never checks a formula it cannot read in full", () => {
    for (const unclear of [
      // Steps of a longer calculation
      "7×0.4 + 9×0.35 + 6×0.25 = 2.8 + 3.15 + 1.5 = 7.45",
      "100 +\n20 + 30 = 150",
      "税抜 + 20 + 30 = 150",
      "A案は価格8×0.5＋品質6×0.3＋納期5×0.2＝6.2",
      "price 8*0.5 + quality 6*0.3 = 5.9",
      "2 ** 3 + 5 = 13",
      "2^3 + 5 = 13",
      "3 + 2^3 = 11",
      "√16 + 3 = 7",
      "2(3 + 4) = 14",
      "2x + 3 + 4 = 10",
      "x2 + 3 = 9",
      "0x10 + 5 = 21",
      "f(3 + 4) = 9",
      "\\frac{1}{2} + 3 = 3.5",
      "17 ÷ 5 = 3 余り 2",
      "17 / 5 = 3 R2",
      "9:30 + 1 = 10:30",
      "1時間 + 30分 = 90分",
      "2時間 × 60 = 120分",
      "1500 * 1000 = 1.5M",
      "10 / 0 = 5",
      "3 + 4 != 8",
      "3 + 4 == 8",
      "a = 5",
      "2026-12-24",
      "```python\nx = 1 + 1 = 3\n```",
    ]) {
      expect(find(unclear), unclear).toEqual([]);
    }
  });

  test("never checks part of a formula joined by a dot, range or plus-minus mark", () => {
    for (const unclear of [
      // A dot used as the multiplication sign
      "2·3 + 1 = 7",
      "2 ⋅ 3 + 1 = 7",
      "2 ∙ 3 + 1 = 7",
      "2 ・ 3 + 1 = 7",
      // Ranges and tolerances
      "1〜3 + 2 = 3〜5",
      "1～3 + 2 = 3～5",
      "5 ± 1 + 2 = 7 ± 1",
      "2 + 3 = 4〜6",
      "2 + 3 = 4 ± 1",
    ]) {
      expect(find(unclear), unclear).toEqual([]);
    }
    // The same marks as a Japanese bullet or "about" do not hide a mistake
    for (const prose of ["・3 + 4 = 8", "合計は～3 + 4 = 8"]) {
      expect(find(prose), prose).toHaveLength(1);
    }
  });

  test("skips indented code but still reads list items", () => {
    for (const code of [
      "Example:\n\n    1 + 1 = 3\n    2 + 2 = 5",
      "Example:\n\n    1 + 1 = 2\n\n    2 + 2 = 5",
      "Example:\n\n\t1 + 1 = 3",
      "- item\n\n      1 + 1 = 3",
      "- item\n\nText\n\n    1 + 1 = 3",
    ]) {
      expect(find(code), code).toEqual([]);
    }
    for (const prose of [
      "- item\n    - 1 + 1 = 3",
      "- item\n\n    1 + 1 = 3",
      "Text\n    1 + 1 = 3",
      "Example:\n\n    a = 1\n\n1 + 1 = 3",
    ]) {
      expect(find(prose), prose).toHaveLength(1);
    }
  });

  test("converts percentages only in the direction they are written", () => {
    const shown = (text: string) => find(text).map(formatCheckedResult);
    expect(shown("10% + 20% = 35%")).toEqual(["30%"]);
    expect(shown("10% + 20% = 0.3%")).toEqual(["30%"]);
    expect(shown("1/2000 = 5%")).toEqual(["0.05%"]);
    expect(shown("500/10 = 0.5")).toEqual(["50"]);
    // Models often leave "%" out of the formula, so these are not mistakes
    for (const ok of ["10% + 20% = 30%", "100 - 15 = 85%", "0.4*30 + 0.6*50 = 42%"]) {
      expect(find(ok), ok).toEqual([]);
    }
    // Mixed operands stay ambiguous
    expect(find("100 + 10% = 120")).toEqual([]);
  });

  test("checks the last step of a chain and lists each mistake once", () => {
    expect(find("7×0.4 + 9×0.35 = 2.8 + 3.15 = 6.95")[0]?.actual).toBe(5.95);
    expect(find("1 + 1 = 3\n1 + 1 = 3\n2 + 2 = 5")).toHaveLength(2);
  });

  test("stays fast on hostile input", () => {
    const started = performance.now();
    find("1+".repeat(100_000) + "=1");
    find(("(1+1)*".repeat(300) + "1=2\n").repeat(100));
    find("=".repeat(200_000));
    find(("1=".repeat(900) + "\n").repeat(100));
    expect(performance.now() - started).toBeLessThan(2_000);
  });

  test("formats results for display", () => {
    const shown = (text: string) => formatCheckedResult(find(text)[0]);
    expect(shown("3480*27 + 1250*14 + 1800 = 92900")).toBe("113,260");
    expect(shown("100 / 7 = 12.5")).toBe("14.2857");
    // Small results and small differences must not be rounded away
    expect(shown("0.00001 + 0.00001 = 0.00003")).toBe("0.00002");
    expect(shown("1.00001 + 0.00001 = 1.00003")).toBe("1.00002");
    expect(shown("0.3 - 0.1 - 0.2 = 1")).toBe("0");
    expect(shown("218/485 = 43.8%")).toBe("44.9485%");
    expect(shown("218/485*100 = 43.8%")).toBe("44.9485%");
  });
});
