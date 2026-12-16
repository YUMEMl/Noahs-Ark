// Trojan Source / BiDi 制御文字・ゼロ幅文字・不可視フィラー・NEL/LS/PS・制御文字の検出と承認画面向け可視化

// 全コードブロック共通で常に危険な不可視・BiDi・行区切り・C0/C1 制御文字（\t, \n, \r を除く）
// biome-ignore lint/suspicious/noControlCharactersInRegex: intentional security scanner for C0/C1 & invisible format chars
const ALWAYS_HIDDEN_OR_CONTROL_RE =
  /[\x00-\x08\x0B\x0C\x0E-\x1F\x7F-\x9F\u00AD\u034F\u061C\u115F\u1160\u180E\u200B-\u200F\u2028-\u202E\u2060-\u206F\u3164\uFEFF\uFFA0]/;

// シェルコマンド内でトークン区切り差やフラグ偽装を招く非 ASCII 空白類
const NON_ASCII_WHITESPACE_RE =
  /[\u00A0\u1680\u2000-\u200A\u202F\u205F\u3000]/;

// formatCommandForApproval で `⟦U+XXXX⟧` へ可視置換する全対象文字（\t, \n, \r は改行・インデントとしてそのまま維持）
// biome-ignore lint/suspicious/noControlCharactersInRegex: intentional security escaping for shell approval preview
const REVEAL_IN_SHELL_APPROVAL_RE =
  /[\x00-\x08\x0B\x0C\x0E-\x1F\x7F-\x9F\u00A0\u00AD\u034F\u061C\u115F\u1160\u1680\u180E\u2000-\u200F\u2028-\u202F\u205F-\u206F\u3000\u3164\uFEFF\uFFA0]/g;

export function hasInvisibleOrSpoofChars(
  text: string,
  includeNonAsciiSpaces = false,
): boolean {
  if (ALWAYS_HIDDEN_OR_CONTROL_RE.test(text)) {
    return true;
  }
  if (includeNonAsciiSpaces && NON_ASCII_WHITESPACE_RE.test(text)) {
    return true;
  }
  return false;
}

export interface CommandApprovalDisplay {
  display: string;
  lineCount: number;
  hasHiddenChars: boolean;
}

export function formatCommandForApproval(raw: string): CommandApprovalDisplay {
  const lineCount = raw.length === 0 ? 1 : raw.split(/\r\n|\r|\n/).length;
  let hasHiddenChars = false;
  const display = raw.replace(REVEAL_IN_SHELL_APPROVAL_RE, (ch) => {
    hasHiddenChars = true;
    const cp = ch.codePointAt(0) ?? 0;
    return `⟦U+${cp.toString(16).toUpperCase().padStart(4, "0")}⟧`;
  });
  return {
    display,
    lineCount,
    hasHiddenChars,
  };
}
