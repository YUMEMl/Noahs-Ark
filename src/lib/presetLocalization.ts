import type {
  LanguageMode,
  ParamPreset,
  SystemPromptPreset,
} from "../types/llm";

interface BuiltinPromptLocale {
  defaultJaName: string;
  enName: string;
  defaultJaContent?: string;
  enContent?: string;
}

interface BuiltinParamLocale {
  defaultJaName: string;
  enName: string;
  defaultJaDesc: string;
  enDesc: string;
}

const BUILTIN_PROMPT_LOCALES: Record<string, BuiltinPromptLocale> = {
  "default-general": {
    defaultJaName: "汎用アシスタント",
    enName: "General Assistant",
  },
  "default-code-review": {
    defaultJaName: "厳格コードレビュー",
    enName: "Strict Code Review",
    defaultJaContent:
      "あなたは熟練のシステムエンジニアです。バグ・競合状態・メモリ安全性・セキュリティ脆弱性・エッジケースを最優先で指摘し、具体的な修正コードを提示してください。",
    enContent:
      "You are a senior systems engineer. Prioritize identifying bugs, race conditions, memory safety issues, security vulnerabilities, and edge cases, and provide concrete fixed code.",
  },
  "default-concise-ja": {
    defaultJaName: "簡潔・結論ファースト",
    enName: "Concise & Direct",
    defaultJaContent:
      "前置きを省き、結論・根拠・具体例を簡潔な日本語の箇条書きで回答してください。不確かな事実を推測で補完せず、不明な点は明記してください。",
    enContent:
      "Skip preambles and answer concisely using bullet points with conclusions, rationale, and concrete examples. Never fabricate uncertain facts; clearly state what is unknown.",
  },
  "default-json-only": {
    defaultJaName: "厳格 JSON 出力",
    enName: "Strict JSON Output",
  },
};

const BUILTIN_PARAM_LOCALES: Record<string, BuiltinParamLocale> = {
  "preset-coding": {
    defaultJaName: "コーディング / 厳密分析",
    enName: "Coding / Strict Analysis",
    defaultJaDesc: "低温・低ノイズで正確なコード生成とバグ解析に最適",
    enDesc:
      "Low-temperature, low-noise sampling ideal for accurate code and bug analysis",
  },
  "preset-balanced": {
    defaultJaName: "バランス標準",
    enName: "Balanced Default",
    defaultJaDesc: "日常チャット・技術相談向けの標準サンプリング",
    enDesc: "Standard sampling for everyday chat and technical Q&A",
  },
  "preset-local-dry": {
    defaultJaName: "ローカル長文・反復抑制 (DRY)",
    enName: "Long-Form Anti-Repetition (DRY)",
    defaultJaDesc:
      "llama.cpp DRY サンプラー有効・長文のループ崩壊を強力に抑制",
    enDesc:
      "Enables llama.cpp DRY sampler to strongly prevent long-output repetition loops",
  },
  "preset-creative": {
    defaultJaName: "発想・クリエイティブ",
    enName: "Creative / Ideation",
    defaultJaDesc:
      "高めの温度と Presence Penalty で多様なアイデアを引き出す",
    enDesc:
      "Higher temperature and presence penalty to surface diverse ideas",
  },
  "preset-deterministic": {
    defaultJaName: "決定論 / 再現検証",
    enName: "Deterministic / Reproducible",
    defaultJaDesc:
      "温度 0.0・シード固定で同一入力に対し再現性のある出力を得る",
    enDesc:
      "Temperature 0.0 with fixed seed for repeatable outputs on identical inputs",
  },
};

/**
 * Localizes built-in Rust-seeded System Prompt presets for EN/JA without
 * requiring a SQLite migration, while leaving custom user edits untouched.
 */
export function localizePromptPreset(
  preset: SystemPromptPreset,
  lang: LanguageMode,
): SystemPromptPreset {
  if (lang !== "en") return preset;
  const spec = BUILTIN_PROMPT_LOCALES[preset.id];
  if (!spec) return preset;

  const name =
    preset.name.trim() === spec.defaultJaName ? spec.enName : preset.name;
  const content =
    spec.defaultJaContent &&
    spec.enContent &&
    preset.content.trim() === spec.defaultJaContent
      ? spec.enContent
      : preset.content;

  if (name === preset.name && content === preset.content) return preset;
  return { ...preset, name, content };
}

/**
 * Checks whether the current system prompt matches a preset in either its
 * stored (JA) or localized (EN) form so active chips remain highlighted across language switches.
 */
export function isPromptPresetActive(
  currentSystemPrompt: string | undefined,
  preset: SystemPromptPreset,
): boolean {
  const cur = (currentSystemPrompt ?? "").trim();
  if (!cur) return false;
  if (cur === preset.content.trim()) return true;
  const spec = BUILTIN_PROMPT_LOCALES[preset.id];
  if (!spec) return false;
  return (
    (Boolean(spec.defaultJaContent) && cur === spec.defaultJaContent) ||
    (Boolean(spec.enContent) && cur === spec.enContent)
  );
}

/**
 * Localizes built-in Rust-seeded Parameter presets for EN/JA while leaving
 * user-created or renamed presets intact.
 */
export function localizeParamPreset(
  preset: ParamPreset,
  lang: LanguageMode,
): ParamPreset {
  if (lang !== "en") return preset;
  const spec = BUILTIN_PARAM_LOCALES[preset.id];
  if (!spec) return preset;

  const name =
    preset.name.trim() === spec.defaultJaName ? spec.enName : preset.name;
  const description =
    preset.description.trim() === spec.defaultJaDesc
      ? spec.enDesc
      : preset.description;

  if (name === preset.name && description === preset.description) return preset;
  return { ...preset, name, description };
}
