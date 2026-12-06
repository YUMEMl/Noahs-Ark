/**
 * Utilities for v2.7.0 Settings navigation history, server log request masking,
 * and background completion notifications.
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
): boolean {
  if (!enabled || typeof document === "undefined") return false;
  const isBackground =
    document.hidden ||
    (typeof document.hasFocus === "function" && !document.hasFocus());
  if (!isBackground) return false;

  const title = "LLM Desktop — 応答完了";
  const body = sessionTitle.trim()
    ? `「${sessionTitle.trim()}」の応答が完了しました`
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
