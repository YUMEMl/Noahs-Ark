const CHAR_TO_CODE: Record<string, string> = {
  ",": "Comma",
  ".": "Period",
  "/": "Slash",
  ";": "Semicolon",
  "'": "Quote",
  "[": "BracketLeft",
  "]": "BracketRight",
  "-": "Minus",
  "=": "Equal",
  "`": "Backquote",
  "\\": "Backslash",
};

const FULLWIDTH_MAP: Record<string, string> = {
  "、": ",",
  "，": ",",
  "。": ".",
  "．": ".",
  "・": "/",
  "／": "/",
  "；": ";",
  "：": ":",
  "「": "[",
  "」": "]",
  "ー": "-",
  "－": "-",
  "＝": "=",
  "￥": "\\",
};

export interface ShortcutKeyEventLike {
  key: string;
  code?: string;
  ctrlKey: boolean;
  metaKey: boolean;
  altKey?: boolean;
  shiftKey?: boolean;
  repeat?: boolean;
  target?: EventTarget | null;
}

/**
 * 日本語 IME（全角・句読点変換・Process キー）を含む入力文字をショートカット比較用の ASCII 1 文字へ正規化する
 */
export function normalizeShortcutKeyChar(raw: string): string {
  const trimmed = raw.trim();
  if (!trimmed) return "";
  const ch = trimmed.slice(-1);
  if (FULLWIDTH_MAP[ch]) return FULLWIDTH_MAP[ch];
  const cp = ch.charCodeAt(0);
  // 全角英数字 (Ａ-Ｚ, ａ-ｚ, ０-９) -> 半角小文字
  if (cp >= 0xff01 && cp <= 0xff5e) {
    return String.fromCharCode(cp - 0xfee0).toLowerCase();
  }
  return ch.toLowerCase();
}

/**
 * 期待する 1 文字ショートカットから物理キーコード (KeyboardEvent.code) を求める
 */
export function expectedCodeForShortcut(expected: string): string | null {
  const norm = normalizeShortcutKeyChar(expected);
  if (!norm) return null;
  if (CHAR_TO_CODE[norm]) return CHAR_TO_CODE[norm];
  if (norm.length === 1 && norm >= "a" && norm <= "z") {
    return `Key${norm.toUpperCase()}`;
  }
  if (norm.length === 1 && norm >= "0" && norm <= "9") {
    return `Digit${norm}`;
  }
  return null;
}

function isShortcutEditorTarget(target: EventTarget | null | undefined): boolean {
  if (!target || typeof target !== "object") return false;
  const el = target as { getAttribute?: (name: string) => string | null };
  return el.getAttribute?.("data-shortcut-input") === "true";
}

/**
 * Ctrl/Cmd + 単一キーのショートカットを判定する。
 * Windows 日本語 IME ON 時に `e.key === "Process"` や `e.key === "、"` になっても
 * `e.code`（`Comma` / `Period` / `KeyK` 等）で確実に発火させる。
 */
export function matchesCtrlShortcut(
  e: ShortcutKeyEventLike,
  expected: string,
): boolean {
  if (!(e.ctrlKey || e.metaKey) || e.altKey || e.repeat) {
    return false;
  }
  if (isShortcutEditorTarget(e.target)) {
    return false;
  }
  const normExpected = normalizeShortcutKeyChar(expected);
  if (!normExpected) return false;

  // 1) 物理キーコード一致（Windows の日本語 IME が key を "Process" や句読点に変えても一致させる）
  const expectedCode = expectedCodeForShortcut(normExpected);
  if (expectedCode && e.code === expectedCode && !e.shiftKey) {
    return true;
  }

  // 2) 正規化 key 一致（非 QWERTY 配列・テストモック・code 未設定イベント向けフォールバック）
  if (e.key && e.key !== "Process" && e.key !== "Unidentified") {
    const normKey = normalizeShortcutKeyChar(e.key);
    if (normKey === normExpected) {
      return true;
    }
  }

  return false;
}
