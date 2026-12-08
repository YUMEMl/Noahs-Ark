import { describe, expect, test } from "bun:test";
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";
import { APP_VERSION, resolveLanguage, tr } from "../src/lib/i18n";

function collectTsxFiles(dir: string): string[] {
  const out: string[] = [];
  for (const entry of readdirSync(dir)) {
    const full = join(dir, entry);
    if (statSync(full).isDirectory()) {
      out.push(...collectTsxFiles(full));
    } else if (entry.endsWith(".tsx")) {
      out.push(full);
    }
  }
  return out;
}

describe("i18n helpers and EN/JA parity", () => {
  test("resolveLanguage and tr switch cleanly between Japanese and English", () => {
    expect(APP_VERSION).toBe("3.0.1");
    expect(resolveLanguage(undefined)).toBe("ja");
    expect(resolveLanguage("ja")).toBe("ja");
    expect(resolveLanguage("en")).toBe("en");
    expect(resolveLanguage("fr")).toBe("ja");

    expect(tr("ja", "設定", "Settings")).toBe("設定");
    expect(tr("en", "設定", "Settings")).toBe("Settings");
  });

  test("all TSX UI components wrap Japanese copy in tr() or bilingual tables", () => {
    const srcRoot = join(import.meta.dir, "..", "src");
    const files = collectTsxFiles(srcRoot);
    expect(files.length).toBeGreaterThanOrEqual(10);

    const jpRe = /[\u3040-\u309F\u30A0-\u30FF\u4E00-\u9FFF]/;
    const leaks: string[] = [];

    for (const file of files) {
      const raw = readFileSync(file, "utf8");
      const noComments = raw
        .replace(/\/\*[\s\S]*?\*\//g, "")
        .replace(/\{\s*\/\*[\s\S]*?\*\/\s*\}/g, "")
        .replace(/\/\/.*/g, "");

      const lines = noComments.split(/\r?\n/);
      let trDepth = 0;

      for (let i = 0; i < lines.length; i += 1) {
        const s = lines[i].trim();
        const trStarts = (s.match(/\btr\(/g) ?? []).length;
        if (trStarts > 0) {
          trDepth += trStarts;
        }
        if (trDepth > 0) {
          const opens = (s.match(/\(/g) ?? []).length;
          const closes = (s.match(/\)/g) ?? []).length;
          trDepth = Math.max(0, trDepth + opens - closes - trStarts);
          continue;
        }
        if (!jpRe.test(s)) continue;

        // Allow declared bilingual lookup table fields (paired with *En / en sibling) and the language switcher label itself
        const nextLine = (lines[i + 1] ?? "").trim();
        const isBilingualEntry =
          s.includes("日本語") ||
          s.includes("labelEn") ||
          s.includes("descEn") ||
          s.includes("titleEn") ||
          s.includes("groupEn") ||
          s.includes('en: "') ||
          nextLine.includes("labelEn:") ||
          nextLine.includes("ctxLabelEn:") ||
          nextLine.includes("descEn:") ||
          nextLine.includes("titleEn:") ||
          nextLine.includes("groupEn:") ||
          s.startsWith('group: "');

        if (!isBilingualEntry) {
          leaks.push(`${file.split(/[\\/]/).pop()}:${i + 1}: ${s.slice(0, 80)}`);
        }
      }
    }

    expect(leaks).toEqual([]);
  });

  test("no raw native <select> elements remain in UI components (uses SelectMenu / custom popover)", () => {
    const srcRoot = join(import.meta.dir, "..", "src", "components");
    const files = collectTsxFiles(srcRoot);
    const nativeSelects: string[] = [];
    for (const file of files) {
      const raw = readFileSync(file, "utf8");
      const noComments = raw
        .replace(/\/\*[\s\S]*?\*\//g, "")
        .replace(/\{\s*\/\*[\s\S]*?\*\/\s*\}/g, "")
        .replace(/\/\/.*/g, "");
      if (/<select\b/.test(noComments)) {
        nativeSelects.push(file.split(/[\\/]/).pop() ?? file);
      }
    }
    expect(nativeSelects).toEqual([]);
  });
});
