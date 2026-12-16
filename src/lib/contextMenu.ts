/**
 * Right-click menu model. WebView2's browser menu (Print, "Copy link to highlight",
 * Back, Reload, Save as...) is turned off natively, so the app decides what to offer.
 */

export type ContextMenuAction =
  | "cut"
  | "copy"
  | "paste"
  | "selectAll"
  | "openLink"
  | "copyLink"
  | "copyMarkdown"
  | "copyImage"
  | "saveImage";

export interface ContextMenuItem {
  action: ContextMenuAction;
  enabled: boolean;
}

/** What was under the pointer when the menu was requested. */
export interface ContextTarget {
  /** A text field or contenteditable region. */
  editable: boolean;
  /** Read-only or disabled field: nothing may be written into it. */
  readOnly: boolean;
  /** Password field: its text must never reach the clipboard. */
  secret: boolean;
  /** Text is selected (inside the field, or on the page). */
  hasSelection: boolean;
  /** http(s) link under the pointer, if any. */
  linkHref: string | null;
  /** The pointer is on a chat message whose Markdown source can be copied. */
  inMessage: boolean;
  /** The pointer is on a loaded image. */
  image: boolean;
}

/** Groups of items, separated by a divider. Empty when no menu should open. */
export function contextMenuGroups(target: ContextTarget): ContextMenuItem[][] {
  if (target.editable) {
    const canCopy = target.hasSelection && !target.secret;
    return [
      [
        { action: "cut", enabled: canCopy && !target.readOnly },
        { action: "copy", enabled: canCopy },
        { action: "paste", enabled: !target.readOnly },
      ],
      [{ action: "selectAll", enabled: true }],
    ];
  }
  const groups: ContextMenuItem[][] = [];
  if (target.image) {
    groups.push([
      { action: "copyImage", enabled: true },
      { action: "saveImage", enabled: true },
    ]);
  }
  if (target.linkHref) {
    groups.push([
      { action: "openLink", enabled: true },
      { action: "copyLink", enabled: true },
    ]);
  }
  const copyGroup: ContextMenuItem[] = [];
  if (target.hasSelection) copyGroup.push({ action: "copy", enabled: true });
  // An image is not the message's text: copying Markdown there would surprise.
  if (target.inMessage && !target.image) {
    copyGroup.push({ action: "copyMarkdown", enabled: true });
  }
  if (copyGroup.length > 0) groups.push(copyGroup);
  return groups;
}

// Markdown source of each rendered chat message, keyed by its root element.
// A WeakMap keeps no message alive after React unmounts its element.
const messageMarkdown = new WeakMap<Element, string>();

export function setMessageMarkdown(el: Element, markdown: string): void {
  messageMarkdown.set(el, markdown);
}

/** Markdown of the message that contains `el`, or null outside any message. */
export function messageMarkdownAt(el: Element | null): string | null {
  for (let node = el; node; node = node.parentElement) {
    const markdown = messageMarkdown.get(node);
    if (markdown !== undefined) return markdown.trim() ? markdown : null;
  }
  return null;
}

/** Only web links are offered; `javascript:`, `file:` and app-internal hrefs are ignored. */
export function externalLinkHref(href: string | null | undefined): string | null {
  if (!href) return null;
  const trimmed = href.trim();
  return /^https?:\/\/[^\s]+$/i.test(trimmed) ? trimmed : null;
}

/** 自前の右クリックメニューを持つ要素に付ける属性。その中ではこのメニューを出さない。 */
export const OWN_CONTEXT_MENU_ATTR = "data-own-context-menu";

const MENU_MODIFIER_KEYS = new Set(["Shift", "Control", "Alt", "Meta"]);

/**
 * メニュー表示中のキー入力の扱い。
 * - "close": 閉じて、キーは下の画面に渡さない（Esc、項目を選んでいない Enter）
 * - "run": 選択中の項目を実行する
 * - "move": 選択を上下に動かす
 * - "closeAndPass": 閉じて、キーはそのまま入力欄などに渡す（文字入力を続けられる）
 * - "ignore": 何もしない（修飾キーだけ）
 */
export type MenuKeyAction = "close" | "run" | "move" | "closeAndPass" | "ignore";

export function menuKeyAction(key: string, hasActiveItem: boolean): MenuKeyAction {
  if (key === "Escape") return "close";
  if (key === "ArrowDown" || key === "ArrowUp") return "move";
  // 項目を選んでいない Enter を入力欄に渡すと、メッセージが送信されてしまう
  if (key === "Enter") return hasActiveItem ? "run" : "close";
  if (MENU_MODIFIER_KEYS.has(key)) return "ignore";
  return "closeAndPass";
}

/**
 * クリップボードの読み取りを待った後でも、貼り付け先が元の入力欄のままかを確かめる。
 * 待っている間に欄が消えたりフォーカスが移ったりしたら、別の欄には貼り付けない。
 */
export function canPasteInto(
  original: { isConnected: boolean } | null,
  focused: unknown,
): boolean {
  return original !== null && original.isConnected && focused === original;
}
