import { describe, expect, test } from "bun:test";
import { tokenizeCodeLine } from "../src/lib/syntaxHighlight";

describe("syntaxHighlight safe zero-dependency tokenizer", () => {
  test("highlights Rust keywords, types, functions, strings, numbers, and comments without losing characters", () => {
    const line = 'pub fn calc(x: usize) -> Result<String, ()> { let s = "ok"; return Ok(42.5); } // note';
    const tokens = tokenizeCodeLine(line, "rust");
    expect(tokens.map((t) => t.text).join("")).toBe(line);
    expect(tokens.some((t) => t.kind === "kw" && t.text === "pub")).toBe(true);
    expect(tokens.some((t) => t.kind === "fn" && t.text === "calc")).toBe(true);
    expect(tokens.some((t) => t.kind === "type" && t.text === "Result")).toBe(true);
    expect(tokens.some((t) => t.kind === "str" && t.text === '"ok"')).toBe(true);
    expect(tokens.some((t) => t.kind === "num" && t.text === "42.5")).toBe(true);
    expect(tokens.some((t) => t.kind === "com" && t.text === "// note")).toBe(true);
  });

  test("handles Python hash comments and HTML tags safely with exact roundtrip", () => {
    const py = "def greet(name): # comment with <script>alert(1)</script>";
    const pyTokens = tokenizeCodeLine(py, "python");
    expect(pyTokens.map((t) => t.text).join("")).toBe(py);
    expect(pyTokens.some((t) => t.kind === "com")).toBe(true);

    const html = '<div class="box">hello</div>';
    const htmlTokens = tokenizeCodeLine(html, "html");
    expect(htmlTokens.map((t) => t.text).join("")).toBe(html);
    expect(htmlTokens.some((t) => t.kind === "kw" && t.text === "<div")).toBe(true);
  });

  test("falls back to plain text on ultra-long lines in O(1) without hanging", () => {
    const huge = "a".repeat(5000);
    const tokens = tokenizeCodeLine(huge, "ts");
    expect(tokens).toEqual([{ kind: "plain", text: huge }]);
  });
});
