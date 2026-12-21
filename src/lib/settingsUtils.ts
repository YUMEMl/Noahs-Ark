import type { LanguageMode, ModelParams, ServerLaunchConfig } from "../types/llm";

/**
 * Utilities for server log request masking,
 * Claude Code / Anthropic bridge snippet escaping, and background completion notifications.
 */

/**
 * Masks potentially sensitive request payloads, prompts, API keys, and bearer tokens
 * when displaying local server logs with masking enabled.
 */
export function maskServerLogLine(line: string): string {
  return line
    .replace(/(Bearer\s+)[A-Za-z0-9._~+/-]+=*/gi, "$1[MASKED]")
    .replace(
      /((?:api[_-]?key|authorization|token)\s*[:=]\s*["']?)(?!Bearer\b)[^\s"',}]+/gi,
      "$1[MASKED]",
    )
    .replace(
      /("(?:content|prompt|messages|system_prompt)"\s*:\s*)"(?:\\.|[^"\\])*"/gi,
      '$1"[MASKED]"',
    )
    .replace(/(prompt\s*[:=]\s*)(.+)$/i, "$1[MASKED]");
}

/**
 * Triggers a quiet browser/WebView notification when the window is in the background
 * and the user opted into completion notifications. Never throws if unsupported/denied.
 */
export function notifyTurnCompletedIfBackground(
  enabled: boolean | undefined,
  sessionTitle: string,
  lang: LanguageMode = "ja",
): boolean {
  if (!enabled || typeof document === "undefined") return false;
  const isBackground =
    document.hidden ||
    (typeof document.hasFocus === "function" && !document.hasFocus());
  if (!isBackground) return false;

  const trimmedTitle = sessionTitle.trim();
  const title =
    lang === "en" ? "Noah's Ark — Response complete" : "Noah's Ark — 応答完了";
  const body = trimmedTitle
    ? lang === "en"
      ? `"${trimmedTitle}" finished responding`
      : `「${trimmedTitle}」の応答が完了しました`
    : lang === "en"
      ? "Response complete"
      : "応答が完了しました";

  if (typeof window !== "undefined" && "Notification" in window) {
    const Notif = window.Notification;
    try {
      if (Notif.permission === "granted") {
        new Notif(title, { body, silent: false });
        return true;
      }
      if (Notif.permission === "default" && typeof Notif.requestPermission === "function") {
        void Notif.requestPermission()
          .then((perm) => {
            if (perm === "granted") {
              new Notif(title, { body, silent: false });
            }
          })
          .catch(() => {});
        return true;
      }
    } catch {
      // Fallback to subtle title indicator below
    }
  }

  try {
    const prev = document.title;
    if (!prev.startsWith("● ")) {
      document.title = `● ${prev}`;
      const restore = () => {
        document.title = prev;
        window.removeEventListener("focus", restore);
      };
      window.addEventListener("focus", restore);
    }
    return true;
  } catch {
    return false;
  }
}

export function formatCompactCtx(n: number): string {
  if (n >= 1024 && n % 1024 === 0) {
    return `${n / 1024}K`;
  }
  if (n >= 1000) {
    return `${(n / 1000).toFixed(n % 1000 === 0 ? 0 : 1)}K`;
  }
  return String(n);
}

export interface ClaudeCodeBridgeSnippets {
  baseUrl: string;
  model: string;
  powershell: string;
  bash: string;
}

function stripControlChars(raw: string): string {
  return raw.replace(/[\r\n\0]+/g, "").trim();
}

/**
 * Escapes a string as a single-quoted PowerShell literal ('...').
 * Single-quoted strings never interpolate $, `, ", or $(...).
 * Unicode curly single quotes (\u2018-\u201B) are normalized to ASCII '
 * because Windows PowerShell 5.1 treats them as single-quote delimiters.
 */
export function escapePowerShellSingleQuoted(raw: string): string {
  const clean = stripControlChars(raw).replace(/[\u2018\u2019\u201a\u201b]/g, "'");
  return `'${clean.replace(/'/g, "''")}'`;
}

/**
 * Escapes a string as a single-quoted POSIX / Bash / Zsh literal ('...').
 */
export function escapePosixSingleQuoted(raw: string): string {
  const clean = stripControlChars(raw);
  return `'${clean.replace(/'/g, "'\\''")}'`;
}

/**
 * Normalizes wildcard bind addresses (0.0.0.0, ::, [::]) to loopback client
 * addresses (127.0.0.1, [::1]) so local agents like Claude Code can connect.
 */
export function normalizeBridgeBaseUrl(
  serverUrl: string | null | undefined,
  host: string | null | undefined,
  port: number | null | undefined,
): string {
  const safePort =
    typeof port === "number" && Number.isInteger(port) && port >= 1 && port <= 65535
      ? port
      : 1235;
  const rawUrl = stripControlChars(serverUrl ?? "");
  if (rawUrl) {
    try {
      const parsed = new URL(rawUrl);
      if (parsed.hostname === "0.0.0.0") {
        parsed.hostname = "127.0.0.1";
      } else if (parsed.hostname === "[::]" || parsed.hostname === "::") {
        parsed.hostname = "[::1]";
      }
      return parsed.toString().replace(/\/+$/, "");
    } catch {
      return rawUrl.replace(/\/+$/, "");
    }
  }
  const rawHost = stripControlChars(host ?? "") || "127.0.0.1";
  let clientHost: string;
  if (rawHost === "0.0.0.0") {
    clientHost = "127.0.0.1";
  } else if (rawHost === "::" || rawHost === "[::]") {
    clientHost = "[::1]";
  } else if (rawHost.includes(":") && !rawHost.startsWith("[")) {
    clientHost = `[${rawHost}]`;
  } else {
    clientHost = rawHost;
  }
  return `http://${clientHost}:${safePort}`;
}

export function buildClaudeCodeBridgeSnippets(opts: {
  serverUrl?: string | null;
  host?: string | null;
  port?: number | null;
  model?: string | null;
}): ClaudeCodeBridgeSnippets {
  const baseUrl = normalizeBridgeBaseUrl(opts.serverUrl, opts.host, opts.port);
  const model = stripControlChars(opts.model ?? "") || "noahs-ark-9b";
  const powershell = [
    `$env:ANTHROPIC_BASE_URL=${escapePowerShellSingleQuoted(baseUrl)}`,
    `$env:ANTHROPIC_AUTH_TOKEN='local'`,
    `$env:ANTHROPIC_MODEL=${escapePowerShellSingleQuoted(model)}`,
    "claude",
  ].join("\n");
  const bash = [
    `export ANTHROPIC_BASE_URL=${escapePosixSingleQuoted(baseUrl)}`,
    `export ANTHROPIC_AUTH_TOKEN='local'`,
    `export ANTHROPIC_MODEL=${escapePosixSingleQuoted(model)}`,
    "claude",
  ].join("\n");
  return { baseUrl, model, powershell, bash };
}

/**
 * Derives a CLI-safe `--alias` matching Rust's `validate_cli_alias` rules
 * (ASCII alphanumeric + `- _ .`, max 48 chars, no leading `-`) from a GGUF file path.
 */
export function deriveModelAliasFromPath(modelPath: string): string {
  const trimmed = modelPath.trim();
  if (!trimmed) return "";
  const filename = trimmed.split(/[\\/]/).pop() ?? "";
  const stem = filename.replace(/\.gguf$/i, "");
  const cleaned = stem
    .replace(/[^A-Za-z0-9._-]+/g, "-")
    .replace(/^-+/, "")
    .slice(0, 48)
    .replace(/-+$/, "");
  return cleaned;
}

/**
 * Updates `modelPath` and automatically syncs `modelAlias` when switching to a
 * different GGUF file so `/v1/models` and chat badges never display a stale model name.
 */
export function withSyncedModelPath<
  T extends { modelPath: string; modelAlias?: string },
>(server: T, nextModelPath: string): T {
  const prevTrimmed = server.modelPath.trim();
  const nextTrimmed = nextModelPath.trim();
  if (!nextTrimmed || prevTrimmed === nextTrimmed) {
    return { ...server, modelPath: nextModelPath };
  }
  const derived = deriveModelAliasFromPath(nextTrimmed);
  return {
    ...server,
    modelPath: nextModelPath,
    modelAlias: derived,
  };
}

/**
 * Parses a decimal string (including Japanese full-width digits/dot),
 * clamps it to [min, max], and rounds away floating-point noise.
 */
export function parseClampedFloat(
  raw: string,
  min: number,
  max: number,
  maxDecimals = 3,
): number | null {
  const normalized = raw
    .trim()
    .replace(/[０-９]/g, (ch) =>
      String.fromCharCode(ch.charCodeAt(0) - 0xfee0),
    )
    .replace(/[．。]/g, ".")
    .replace(/[－ー]/g, "-")
    .replace(/[＋]/g, "+");
  if (!normalized) return null;
  if (!/^[+-]?(?:\d+(?:\.\d*)?|\.\d+)$/.test(normalized)) return null;
  const parsed = Number.parseFloat(normalized);
  if (!Number.isFinite(parsed)) return null;
  const clamped = Math.min(max, Math.max(min, parsed));
  const factor = 10 ** maxDecimals;
  return Math.round(clamped * factor) / factor;
}

/**
 * Formats a sampling parameter with at least 2 decimal places while preserving
 * a 3rd decimal digit when manually entered (e.g. 0.6 -> "0.60", 0.955 -> "0.955").
 */
export function formatSamplingValue(value: number): string {
  if (!Number.isFinite(value)) return "0.00";
  const rounded = Math.round(value * 1000) / 1000;
  const three = rounded.toFixed(3);
  return three.endsWith("0") ? rounded.toFixed(2) : three;
}

export interface ExternalToolLaunchSnippets {
  claudeCli: string;
  opencodeCli: string;
  codexCli: string;
  clineCli: string;
}

export function buildExternalToolLaunchSnippets(opts: {
  serverUrl?: string | null;
  host?: string | null;
  port?: number | null;
  model?: string | null;
}): ExternalToolLaunchSnippets {
  const baseUrl = normalizeBridgeBaseUrl(opts.serverUrl, opts.host, opts.port);
  const model = stripControlChars(opts.model ?? "") || "noahs-ark-9b";
  const safeModel = model.replace(/[^A-Za-z0-9._:/-]/g, "");
  return {
    claudeCli: `noahs-ark-cli launch claude --url ${baseUrl} --model ${safeModel || "noahs-ark-9b"}`,
    opencodeCli: `noahs-ark-cli launch opencode --url ${baseUrl} --model ${safeModel || "noahs-ark-9b"}`,
    codexCli: `noahs-ark-cli launch codex --url ${baseUrl} --model ${safeModel || "noahs-ark-9b"}`,
    clineCli: `noahs-ark-cli launch cline --url ${baseUrl} --model ${safeModel || "noahs-ark-9b"}`,
  };
}

export function shouldAutoCompactBeforeSend(params: {
  autoCompactEnabled: boolean | undefined;
  compacting: boolean;
  connectionStatus: "idle" | "connected" | "error";
  messageCount: number;
  estimatedTokens: number;
  ctxLimit: number;
}): boolean {
  if (!params.autoCompactEnabled) return false;
  if (params.compacting) return false;
  if (params.connectionStatus === "error") return false;
  if (params.messageCount < 6) return false;
  if (!Number.isFinite(params.ctxLimit) || params.ctxLimit <= 0) return false;
  return params.estimatedTokens >= Math.floor(params.ctxLimit * 0.78);
}

const GENERIC_SHARED_MODEL_DIRS = new Set([
  "",
  "models",
  "model",
  "gguf",
  "ggufs",
  "downloads",
  "download",
  "desktop",
  "documents",
  "weights",
  "llm",
  "llms",
  "cache",
  "tmp",
  "temp",
]);

const QUANT_OR_ROLE_TOKENS = new Set([
  "mmproj",
  "dflash",
  "draft",
  "model",
  "vision",
  "projector",
  "clip",
  "gguf",
  "instruct",
  "it",
  "chat",
  "hf",
  "f16",
  "f32",
  "fp16",
  "bf16",
  "q8",
  "q4",
  "q5",
  "q6",
  "q2",
  "q3",
  "0",
  "1",
  "k",
  "m",
  "s",
  "l",
  "xs",
  "xxs",
  "nl",
  "ud",
  "xl",
]);

/**
 * Returns true if a scanned `.gguf` filename is a runnable main LLM model
 * rather than an auxiliary projector (`mmproj`), speculative draft (`dflash`/`draft`), or 126M router.
 */
export function isRunnableMainGgufName(name: string): boolean {
  const lower = name.toLowerCase();
  return (
    !lower.includes("mmproj") &&
    !lower.includes("dflash") &&
    !lower.includes("router-126m") &&
    !/(^|[-_])draft([-_.]|$)/i.test(name)
  );
}

/**
 * Extracts a normalized model family tag from a `.gguf` filename or path.
 * `Noahs-Ark-9B` and `Qwen3.5-9B` resolve to the shared `"qwen3.5-9b"` family.
 * Generic companion filenames such as `mmproj-model-f16.gguf` return `null`.
 */
export function extractModelFamilyTag(pathOrName: string): string | null {
  const trimmed = pathOrName.trim();
  if (!trimmed) return null;
  const base = trimmed.replace(/\\/g, "/").split("/").pop() ?? trimmed;
  const stem = base.replace(/\.gguf$/i, "").toLowerCase();
  if (!stem) return null;

  const norm = stem.replace(/_/g, "-");
  if (
    norm.includes("noahs-ark-9b") ||
    norm.includes("qwen3.5-9b") ||
    norm.includes("qwen35-9b")
  ) {
    return "qwen3.5-9b";
  }

  const kept = stem.split(/[-_]/).filter((tok) => {
    if (!tok) return false;
    if (QUANT_OR_ROLE_TOKENS.has(tok)) return false;
    if (/^i?q\d[a-z0-9]*$/.test(tok)) return false;
    return true;
  });

  return kept.length > 0 ? kept.join("-") : null;
}

/**
 * Extracts a brand-preserving model stem tag without merging `Noahs-Ark-9B` into `Qwen3.5-9B`,
 * so `mmproj` auto-selection prefers a model's dedicated projector over a parent-family fallback.
 */
export function extractExactModelStemTag(pathOrName: string): string | null {
  const trimmed = pathOrName.trim();
  if (!trimmed) return null;
  const base = trimmed.replace(/\\/g, "/").split("/").pop() ?? trimmed;
  const stem = base.replace(/\.gguf$/i, "").toLowerCase();
  if (!stem) return null;
  const norm = stem.replace(/_/g, "-");
  if (norm.includes("noahs-ark-9b")) return "noahs-ark-9b";
  if (norm.includes("qwen3.5-9b") || norm.includes("qwen35-9b")) {
    return "qwen3.5-9b";
  }
  return extractModelFamilyTag(pathOrName);
}

function normalizedParentDir(p: string): string {
  const parts = p.trim().replace(/\\/g, "/").replace(/\/+$/, "").split("/");
  parts.pop();
  return parts.join("/").toLowerCase();
}

/**
 * Picks the best compatible `mmproj` GGUF for `mainPath`, prioritizing:
 * 1. Exact model-stem match (e.g. `Noahs-Ark-9B-mmproj` over `mmproj-Qwen3.5-9B`)
 * 2. Same parent directory as `mainPath`
 * 3. `preferredCurrentPath` (preserves user's explicit selection within the same match tier)
 * 4. Larger file size (`sizeMb`)
 */
export function pickBestCompatibleMmproj(
  mainPath: string,
  candidates: readonly { path: string; name?: string; sizeMb?: number }[],
  preferredCurrentPath?: string | null,
): string | null {
  const m = mainPath.trim();
  if (!m) return null;

  const mainExact = extractExactModelStemTag(m);
  const mainDir = normalizedParentDir(m);
  const prefNorm = (preferredCurrentPath ?? "").trim().replace(/\\/g, "/").toLowerCase();

  const pool: { path: string; sizeMb: number; isPreferred: boolean }[] = [];
  const seen = new Set<string>();
  const pushCandidate = (rawPath: string | null | undefined, sizeMb: number) => {
    const trimmed = (rawPath ?? "").trim();
    if (!trimmed) return;
    const key = trimmed.replace(/\\/g, "/").toLowerCase();
    if (seen.has(key)) return;
    const baseName = key.split("/").pop() ?? "";
    if (!baseName.includes("mmproj")) return;
    if (!areCompanionGgufPathsCompatible(m, trimmed)) return;
    seen.add(key);
    pool.push({
      path: trimmed,
      sizeMb,
      isPreferred: prefNorm.length > 0 && key === prefNorm,
    });
  };

  for (const c of candidates) {
    const nameOrPath = c.name ?? c.path;
    if (!nameOrPath.toLowerCase().includes("mmproj")) continue;
    pushCandidate(c.path, c.sizeMb ?? 0);
  }
  pushCandidate(preferredCurrentPath, 0);

  if (pool.length === 0) return null;

  pool.sort((a, b) => {
    const aExact = mainExact !== null && extractExactModelStemTag(a.path) === mainExact ? 1 : 0;
    const bExact = mainExact !== null && extractExactModelStemTag(b.path) === mainExact ? 1 : 0;
    if (aExact !== bExact) return bExact - aExact;

    const aDir = mainDir.length > 0 && normalizedParentDir(a.path) === mainDir ? 1 : 0;
    const bDir = mainDir.length > 0 && normalizedParentDir(b.path) === mainDir ? 1 : 0;
    if (aDir !== bDir) return bDir - aDir;

    if (a.isPreferred !== b.isPreferred) return a.isPreferred ? -1 : 1;
    return b.sizeMb - a.sizeMb;
  });

  return pool[0]?.path ?? null;
}

/**
 * Checks whether a companion GGUF (`mmproj` or `draft`/`dflash`) belongs to the same
 * model family as `mainPath`, avoiding false matches inside flat shared `models/` folders.
 */
export function areCompanionGgufPathsCompatible(
  mainPath: string,
  companionPath?: string | null,
): boolean {
  const m = mainPath.trim();
  const c = (companionPath ?? "").trim();
  if (!m || !c) return false;

  const mainTag = extractModelFamilyTag(m);
  const compTag = extractModelFamilyTag(c);

  if (compTag !== null) {
    return mainTag === compTag;
  }

  const parentInfo = (p: string) => {
    const parts = p.replace(/\\/g, "/").replace(/\/+$/, "").split("/");
    parts.pop();
    const dirPath = parts.join("/").toLowerCase();
    const dirName = (parts[parts.length - 1] ?? "").toLowerCase();
    return { dirPath, dirName };
  };

  const mp = parentInfo(m);
  const cp = parentInfo(c);
  return (
    mp.dirPath.length > 0 &&
    mp.dirPath === cp.dirPath &&
    !GENERIC_SHARED_MODEL_DIRS.has(mp.dirName)
  );
}

/**
 * Pure state reducer for applying a newly downloaded Model Hub artifact (`runtime` / `router` /
 * `vision` / `draft` / `main`) onto the latest `ServerLaunchConfig` without clobbering concurrent downloads.
 */
export function applyDownloadedModelToServerConfig(
  base: ServerLaunchConfig,
  role: string,
  savedPath: string,
): ServerLaunchConfig {
  if (role === "runtime") {
    return { ...base, binaryPath: savedPath };
  }
  if (role === "router") {
    return { ...base, launchRouter: true, routerModelPath: savedPath };
  }
  if (role === "vision") {
    return { ...base, withVision: true, mmprojPath: savedPath };
  }
  if (role === "draft") {
    return {
      ...base,
      specMode: savedPath.toLowerCase().includes("dflash") ? "dflash" : "draft",
      specDraftModelPath: savedPath,
    };
  }
  let next = withSyncedModelPath(base, savedPath);
  if (next.withVision && !areCompanionGgufPathsCompatible(savedPath, next.mmprojPath)) {
    next = { ...next, withVision: false };
  }
  if (
    (next.specMode === "dflash" ||
      next.specMode === "dflash_ngram" ||
      next.specMode === "draft") &&
    !areCompanionGgufPathsCompatible(savedPath, next.specDraftModelPath)
  ) {
    next = {
      ...next,
      specMode: next.specMode === "dflash_ngram" ? "ngram" : "off",
    };
  }
  return next;
}

/**
 * 今のパラメータとすべての値が同じプリセットを返す（無ければ null）。
 * キーの順番と「未設定（undefined / null）」の書き方の違いは無視する。
 */
export function findMatchingParamPreset<T extends { params: ModelParams }>(
  params: ModelParams | null | undefined,
  presets: readonly T[],
): T | null {
  if (!params) return null;
  const current = params as unknown as Record<string, unknown>;
  for (const preset of presets) {
    const candidate = preset.params as unknown as Record<string, unknown>;
    const keys = new Set([...Object.keys(current), ...Object.keys(candidate)]);
    let same = true;
    for (const key of keys) {
      const a = current[key] ?? null;
      const b = candidate[key] ?? null;
      // stop（配列）などは中身で比べる
      const equal =
        typeof a === "object" || typeof b === "object"
          ? JSON.stringify(a) === JSON.stringify(b)
          : Object.is(a, b);
      if (!equal) {
        same = false;
        break;
      }
    }
    if (same) return preset;
  }
  return null;
}
