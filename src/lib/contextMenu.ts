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
  | "copyLink";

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
  if (target.linkHref) {
    groups.push([
      { action: "openLink", enabled: true },
      { action: "copyLink", enabled: true },
    ]);
  }
  if (target.hasSelection) {
    groups.push([{ action: "copy", enabled: true }]);
  }
  return groups;
}

/** Only web links are offered; `javascript:`, `file:` and app-internal hrefs are ignored. */
export function externalLinkHref(href: string | null | undefined): string | null {
  if (!href) return null;
  const trimmed = href.trim();
  return /^https?:\/\/[^\s]+$/i.test(trimmed) ? trimmed : null;
}
