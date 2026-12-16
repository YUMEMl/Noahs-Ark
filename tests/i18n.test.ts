import { describe, expect, test } from "bun:test";
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";
import { APP_VERSION, resolveLanguage, tr } from "../src/lib/i18n";
import {
  isPromptPresetActive,
  localizeParamPreset,
  localizePromptPreset,
} from "../src/lib/presetLocalization";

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
    expect(APP_VERSION).toBe("3.2.10");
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
        // tr(ja, en) と showError(ja, en) はどちらも日英の組を受け取る
        const trStarts = (s.match(/\b(?:tr|showError)\(/g) ?? []).length;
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

  test("built-in Rust prompt & param presets localize cleanly to English without Japanese leaks", () => {
    const jpRe = /[\u3040-\u309F\u30A0-\u30FF\u4E00-\u9FFF]/;
    const prompts = [
      {
        id: "default-general",
        name: "汎用アシスタント",
        content: "You are a helpful assistant.",
      },
      {
        id: "default-code-review",
        name: "厳格コードレビュー",
        content:
          "あなたは熟練のシステムエンジニアです。バグ・競合状態・メモリ安全性・セキュリティ脆弱性・エッジケースを最優先で指摘し、具体的な修正コードを提示してください。",
      },
      {
        id: "default-concise-ja",
        name: "簡潔・結論ファースト",
        content:
          "前置きを省き、結論・根拠・具体例を簡潔な日本語の箇条書きで回答してください。不確かな事実を推測で補完せず、不明な点は明記してください。",
      },
      {
        id: "default-json-only",
        name: "厳格 JSON 出力",
        content: "Return strictly valid JSON only.",
      },
    ];
    for (const p of prompts) {
      const en = localizePromptPreset(p, "en");
      expect(jpRe.test(en.name)).toBe(false);
      expect(jpRe.test(en.content)).toBe(false);
      expect(isPromptPresetActive(en.content, p)).toBe(true);
      expect(localizePromptPreset(p, "ja").name).toBe(p.name);
    }

    const custom = { id: "custom-1", name: "独自プロンプト", content: "カスタム" };
    expect(localizePromptPreset(custom, "en")).toEqual(custom);

    const paramPresets = [
      {
        id: "preset-coding",
        name: "コーディング / 厳密分析",
        description: "低温・低ノイズで正確なコード生成とバグ解析に最適",
      },
      {
        id: "preset-balanced",
        name: "バランス標準",
        description: "日常チャット・技術相談向けの標準サンプリング",
      },
      {
        id: "preset-local-dry",
        name: "ローカル長文・反復抑制 (DRY)",
        description: "llama.cpp DRY サンプラー有効・長文のループ崩壊を強力に抑制",
      },
      {
        id: "preset-creative",
        name: "発想・クリエイティブ",
        description: "高めの温度と Presence Penalty で多様なアイデアを引き出す",
      },
      {
        id: "preset-deterministic",
        name: "決定論 / 再現検証",
        description: "温度 0.0・シード固定で同一入力に対し再現性のある出力を得る",
      },
    ];
    for (const pp of paramPresets) {
      const en = localizeParamPreset(
        { ...pp, params: { temperature: 0.7, topP: 0.9, topK: null, minP: null, repeatPenalty: null, maxTokens: 2048, seed: null, grammar: null } },
        "en",
      );
      expect(jpRe.test(en.name)).toBe(false);
      expect(jpRe.test(en.description)).toBe(false);
    }
  });
});
