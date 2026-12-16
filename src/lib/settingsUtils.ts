import type { LanguageMode } from "../types/llm";

/**
 * Utilities for Settings navigation history, server log request masking,
 * Claude Code / Anthropic bridge snippet escaping, and background completion notifications.
 */

export interface SettingsHistoryState<T extends string> {
  stack: T[];
  index: number;
}

export function createSettingsHistory<T extends string>(
  initial: T,
): SettingsHistoryState<T> {
  return { stack: [initial], index: 0 };
}

export function pushSettingsHistory<T extends string>(
  state: SettingsHistoryState<T>,
  next: T,
): SettingsHistoryState<T> {
  if (state.stack[state.index] === next) return state;
  const trimmed = state.stack.slice(0, state.index + 1);
  trimmed.push(next);
  return { stack: trimmed, index: trimmed.length - 1 };
}

export function goBackSettingsHistory<T extends string>(
  state: SettingsHistoryState<T>,
): SettingsHistoryState<T> {
  if (state.index <= 0) return state;
  return { ...state, index: state.index - 1 };
}

export function goForwardSettingsHistory<T extends string>(
  state: SettingsHistoryState<T>,
): SettingsHistoryState<T> {
  if (state.index >= state.stack.length - 1) return state;
  return { ...state, index: state.index + 1 };
}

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
