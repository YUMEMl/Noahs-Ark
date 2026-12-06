import pkg from "../../package.json";
import type { LanguageMode } from "../types/llm";

export const APP_VERSION = pkg.version;
export const APP_REPO_URL = "https://github.com/YUMEMl/Noahs-Ark";
export const APP_MODELS_9B_URL = "https://huggingface.co/y0mes/Noahs-Ark-9B-GGUF";
export const APP_MODELS_ROUTER_URL =
  "https://huggingface.co/y0mes/Noahs-Ark-Router-126M";

export function resolveLanguage(lang?: string | null): LanguageMode {
  return lang === "en" ? "en" : "ja";
}

/**
 * Lightweight zero-dependency bilingual helper (Japanese / English).
 * Keeps UI copy strictly typed and instant-switching without page reload.
 */
export function tr(lang: LanguageMode, ja: string, en: string): string {
  return lang === "en" ? en : ja;
}
