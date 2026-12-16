import { describe, expect, test } from "bun:test";
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";
import { connectionStatusLabel } from "../src/lib/connectionLabel";

function listSources(dir: string): string[] {
  return readdirSync(dir).flatMap((name) => {
    const path = join(dir, name);
    if (statSync(path).isDirectory()) return listSources(path);
    return /\.(ts|tsx)$/.test(name) ? [path] : [];
  });
}

// presetLocalization.ts はバックエンドの進捗文と照合するため、原文の "..." を残す
const UI_FILES = listSources(join(import.meta.dir, "..", "src")).filter(
  (f) => !f.endsWith("presetLocalization.ts"),
);

describe("UI copy consistency", () => {
  test("UI strings use a single ellipsis character, not three dots", () => {
    const offenders: string[] = [];
    for (const file of UI_FILES) {
      readFileSync(file, "utf8")
        .split("\n")
        .forEach((line, i) => {
          const t = line.trim();
          if (t.startsWith("//") || t.startsWith("*")) return;
          if (/[^\s.([{]\.\.\.["'`]/.test(line)) {
            offenders.push(`${file.split(/[\\/]/).pop()}:${i + 1}`);
          }
        });
    }
    expect(offenders).toEqual([]);
  });

  test("short English labels use sentence case", () => {
    // 例: "Command Palette" ではなく "Command palette"。固有名詞・略語・キー名は対象外
    const allowed = /^(?:[A-Z]{2,}\w*|Noah['’]s|Ark|GitHub|Hugging|Face|Claude|Code|Ollama|LM|Studio|Quick|Ask|Vision|Markdown|Enter|Esc|Ctrl|Alt|Auto-Router|Auto-Review|Windows|JSON|English|Japanese|Intel)$/;
    const offenders: string[] = [];
    const re = /tr\(\s*(?:lang|selected),\s*"[^"\n]*",\s*"([^"\n]+)"\s*\)/g;
    for (const file of UI_FILES) {
      const src = readFileSync(file, "utf8");
      for (const m of src.matchAll(re)) {
        const en = m[1];
        if (/[.·>→+:]/.test(en)) continue;
        const words = en.split(" ");
        if (words.length < 2 || words.length > 7) continue;
        const titled = words
          .slice(1)
          .filter((w) => /^[A-Z][a-z]+$/.test(w.replace(/[^\w'’-]/g, "")))
          .filter((w) => !allowed.test(w.replace(/[^\w'’-]/g, "")));
        if (titled.length > 0) offenders.push(`${file.split(/[\\/]/).pop()}: ${en}`);
      }
    }
    expect(offenders).toEqual([]);
  });

  test("connection status has one name per state in both languages", () => {
    expect(connectionStatusLabel("connected", "ja")).toBe("接続中");
    expect(connectionStatusLabel("error", "ja")).toBe("未接続");
    expect(connectionStatusLabel("idle", "ja")).toBe("確認中");
    expect(connectionStatusLabel("connected", "en")).toBe("Connected");
    expect(connectionStatusLabel("error", "en")).toBe("Not connected");
    expect(connectionStatusLabel("idle", "en")).toBe("Checking");
  });
});
