import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { useChatStore } from "../store/chatStore";
import { resolveLanguage, tr } from "../lib/i18n";
import type { LanguageMode } from "../types/llm";
import { tauriApi } from "../lib/tauri";
import { useOverlay } from "../lib/overlayStack";
import {
  canPasteInto,
  contextMenuGroups,
  externalLinkHref,
  menuKeyAction,
  messageMarkdownAt,
  OWN_CONTEXT_MENU_ATTR,
  type ContextMenuAction,
  type ContextMenuItem,
} from "../lib/contextMenu";

type TextField = HTMLInputElement | HTMLTextAreaElement;

interface OpenMenu {
  x: number;
  y: number;
  groups: ContextMenuItem[][];
  field: TextField | HTMLElement | null;
  linkHref: string | null;
  selectionText: string;
  markdown: string | null;
  image: HTMLImageElement | null;
}

const TEXT_INPUT_TYPES = new Set(["text", "search", "url", "email", "tel", "password", "number", ""]);

function findEditable(el: Element | null): TextField | HTMLElement | null {
  const node = el?.closest("input, textarea, [contenteditable]") ?? null;
  if (node instanceof HTMLTextAreaElement) return node;
  if (node instanceof HTMLInputElement) {
    return TEXT_INPUT_TYPES.has(node.type) ? node : null;
  }
  if (node instanceof HTMLElement && node.isContentEditable) return node;
  return null;
}

function fieldSelection(field: TextField | HTMLElement): string {
  if (field instanceof HTMLInputElement || field instanceof HTMLTextAreaElement) {
    try {
      const start = field.selectionStart ?? 0;
      const end = field.selectionEnd ?? 0;
      return field.value.slice(start, end);
    } catch {
      return ""; // type=number has no selection API
    }
  }
  return window.getSelection()?.toString() ?? "";
}

function label(lang: LanguageMode, action: ContextMenuAction): string {
  switch (action) {
    case "cut":
      return tr(lang, "切り取り", "Cut");
    case "copy":
      return tr(lang, "コピー", "Copy");
    case "paste":
      return tr(lang, "貼り付け", "Paste");
    case "selectAll":
      return tr(lang, "すべて選択", "Select all");
    case "openLink":
      return tr(lang, "ブラウザで開く", "Open in browser");
    case "copyLink":
      return tr(lang, "リンクをコピー", "Copy link");
    case "copyMarkdown":
      return tr(lang, "Markdown としてコピー", "Copy as Markdown");
    case "copyImage":
      return tr(lang, "画像をコピー", "Copy image");
    case "saveImage":
      return tr(lang, "画像を保存…", "Save image as…");
  }
}

/** A fully loaded image under the pointer (attachments, chat images, the lightbox). */
function loadedImageAt(el: Element | null): HTMLImageElement | null {
  const img = el?.closest("img");
  return img instanceof HTMLImageElement && img.complete && img.naturalWidth > 0 ? img : null;
}

/**
 * Re-encode the image as PNG at its natural size. Chat images are data: or blob: URLs
 * (the CSP allows no others), so the canvas is never tainted; PNG is what the Windows
 * clipboard and the save dialog both expect.
 */
function imageToPng(img: HTMLImageElement): Promise<Blob> {
  const canvas = document.createElement("canvas");
  canvas.width = img.naturalWidth;
  canvas.height = img.naturalHeight;
  const ctx = canvas.getContext("2d");
  if (!ctx) return Promise.reject(new Error("Canvas is unavailable"));
  ctx.drawImage(img, 0, 0);
  return new Promise((resolve, reject) =>
    canvas.toBlob((blob) => (blob ? resolve(blob) : reject(new Error("PNG encode failed"))), "image/png"),
  );
}

/** Suggested file name: the attachment's own name with a .png extension. */
function imageFileName(img: HTMLImageElement): string {
  const base = (img.alt || "image").trim().replace(/\.[a-z0-9]{1,5}$/i, "") || "image";
  return `${base}.png`;
}

const SHORTCUTS: Partial<Record<ContextMenuAction, string>> = {
  cut: "Ctrl+X",
  copy: "Ctrl+C",
  paste: "Ctrl+V",
  selectAll: "Ctrl+A",
};

/**
 * The app's own right-click menu. WebView2's browser menu is disabled natively
 * (src-tauri/src/native_webview.rs), so text fields get Cut / Copy / Paste / Select all,
 * selected text gets Copy, links get Open in browser / Copy link, images get Copy image /
 * Save image, chat messages get Copy as Markdown, and anything else gets no menu.
 */
export function NativeContextMenu() {
  const lang = useChatStore((s) => resolveLanguage(s.config?.ui.language));
  const [menu, setMenu] = useState<OpenMenu | null>(null);
  const [active, setActive] = useState(-1);
  const [pos, setPos] = useState<{ left: number; top: number } | null>(null);
  const menuRef = useRef<HTMLDivElement>(null);

  const close = useCallback(() => {
    setMenu(null);
    setActive(-1);
    setPos(null);
  }, []);

  useEffect(() => {
    const onContextMenu = (e: MouseEvent) => {
      e.preventDefault();
      const target = e.target instanceof Element ? e.target : null;
      if (target && menuRef.current?.contains(target)) return;
      // 自前のメニューを出す要素（サイドバーのチャット行など）では、こちらは出さない
      if (target?.closest(`[${OWN_CONTEXT_MENU_ATTR}]`)) {
        close();
        return;
      }

      const field = findEditable(target);
      const readOnly =
        field instanceof HTMLInputElement || field instanceof HTMLTextAreaElement
          ? field.readOnly || field.disabled
          : false;
      const selectionText = field
        ? fieldSelection(field)
        : (window.getSelection()?.toString() ?? "");
      const linkHref = field
        ? null
        : externalLinkHref(target?.closest("a[href]")?.getAttribute("href"));
      const markdown = field ? null : messageMarkdownAt(target);
      const image = field ? null : loadedImageAt(target);

      const groups = contextMenuGroups({
        editable: field !== null,
        readOnly,
        secret: field instanceof HTMLInputElement && field.type === "password",
        hasSelection: selectionText.trim().length > 0,
        linkHref,
        inMessage: markdown !== null,
        image: image !== null,
      });
      if (groups.length === 0) {
        close();
        return;
      }

      // Keyboard invocation (Menu key / Shift+F10) reports 0,0: anchor to the element instead.
      let { clientX: x, clientY: y } = e;
      if (x === 0 && y === 0 && target) {
        const rect = target.getBoundingClientRect();
        x = rect.left + 12;
        y = rect.top + Math.min(rect.height, 24);
      }
      setMenu({ x, y, groups, field, linkHref, selectionText, markdown, image });
      setActive(-1);
      setPos(null);
    };
    window.addEventListener("contextmenu", onContextMenu, true);
    return () => window.removeEventListener("contextmenu", onContextMenu, true);
  }, [close]);

  // Keep the menu inside the window once its size is known.
  useLayoutEffect(() => {
    if (!menu || !menuRef.current) return;
    const { offsetWidth: w, offsetHeight: h } = menuRef.current;
    const margin = 8;
    setPos({
      left: Math.max(margin, Math.min(menu.x, window.innerWidth - w - margin)),
      top: menu.y + h + margin > window.innerHeight ? Math.max(margin, menu.y - h) : menu.y,
    });
  }, [menu]);

  const run = useCallback(
    async (action: ContextMenuAction) => {
      if (!menu) return;
      const { field, linkHref, selectionText, markdown, image } = menu;
      close();
      if (field) field.focus();
      try {
        switch (action) {
          case "cut":
          case "copy":
            if (!document.execCommand(action) && selectionText) {
              await navigator.clipboard.writeText(selectionText);
            }
            break;
          case "paste": {
            const text = await navigator.clipboard.readText();
            // The read is async: paste only if the original field is still there and focused.
            if (!canPasteInto(field, document.activeElement)) break;
            // insertText keeps the field's undo history and fires React's onChange.
            if (text) document.execCommand("insertText", false, text);
            break;
          }
          case "selectAll":
            if (field instanceof HTMLInputElement || field instanceof HTMLTextAreaElement) {
              field.select();
            } else {
              document.execCommand("selectAll");
            }
            break;
          case "openLink":
            if (linkHref) await useChatStore.getState().openExternalLink(linkHref);
            break;
          case "copyLink":
            if (linkHref) await navigator.clipboard.writeText(linkHref);
            break;
          case "copyMarkdown":
            if (markdown) await navigator.clipboard.writeText(markdown);
            break;
          case "copyImage":
            if (image) {
              const png = await imageToPng(image);
              await navigator.clipboard.write([new ClipboardItem({ "image/png": png })]);
            }
            break;
          case "saveImage":
            if (image) {
              const png = await imageToPng(image);
              await tauriApi.saveImageFile(
                new Uint8Array(await png.arrayBuffer()),
                imageFileName(image),
              );
            }
            break;
        }
      } catch (err) {
        // Text actions fail quietly, like a disabled item. Image copy / save are slower,
        // explicit operations, so say why they did not happen.
        if (action === "copyImage" || action === "saveImage") {
          const detail = err instanceof Error ? err.message : String(err);
          useChatStore
            .getState()
            .showToast(
              tr(lang, `画像を${action === "copyImage" ? "コピー" : "保存"}できませんでした: ${detail}`,
                `Could not ${action === "copyImage" ? "copy" : "save"} the image: ${detail}`),
              "error",
            );
        }
      }
    },
    [menu, close, lang],
  );

  const flat = useMemo(() => (menu ? menu.groups.flat() : []), [menu]);

  // Esc and clicks outside the menu are handled by lib/overlayStack, so a menu opened over
  // the lightbox closes on its own without closing the lightbox too.
  useOverlay(Boolean(menu), close, { refs: [menuRef] });

  useEffect(() => {
    if (!menu) return;
    const enabledIndexes = flat.flatMap((item, i) => (item.enabled ? [i] : []));
    const onKey = (e: KeyboardEvent) => {
      const action = menuKeyAction(e.key, active >= 0);
      if (action === "ignore") return;
      if (action === "close") {
        // Esc was already used by the overlay stack (it closed this menu).
        if (e.defaultPrevented) return;
        e.preventDefault();
        e.stopPropagation();
        close();
      } else if (action === "move") {
        e.preventDefault();
        if (enabledIndexes.length === 0) return;
        const at = enabledIndexes.indexOf(active);
        const step = e.key === "ArrowDown" ? 1 : -1;
        const next =
          at === -1
            ? step === 1
              ? 0
              : enabledIndexes.length - 1
            : (at + step + enabledIndexes.length) % enabledIndexes.length;
        setActive(enabledIndexes[next]);
      } else if (action === "run") {
        e.preventDefault();
        e.stopPropagation();
        void run(flat[active].action);
      } else {
        close();
      }
    };
    window.addEventListener("keydown", onKey, true);
    window.addEventListener("blur", close);
    window.addEventListener("resize", close);
    // Close on the user's own scrolling only: a "scroll" listener would also fire for the chat's
    // auto-scroll while a reply streams, closing the menu the moment it opens.
    window.addEventListener("wheel", close, { capture: true, passive: true });
    return () => {
      window.removeEventListener("keydown", onKey, true);
      window.removeEventListener("blur", close);
      window.removeEventListener("resize", close);
      window.removeEventListener("wheel", close, true);
    };
  }, [menu, flat, active, run, close]);

  if (!menu) return null;

  let index = -1;
  return (
    <div
      ref={menuRef}
      role="menu"
      aria-label={tr(lang, "コンテキストメニュー", "Context menu")}
      className="native-context-menu ui-popover animate-popover-top"
      style={{
        left: pos?.left ?? menu.x,
        top: pos?.top ?? menu.y,
        visibility: pos ? "visible" : "hidden",
      }}
      // Keep focus and the text selection where they are while clicking an item.
      onMouseDown={(e) => e.preventDefault()}
    >
      {menu.groups.map((group, g) => (
        <div key={g} role="group" className="native-context-menu-group">
          {group.map((item) => {
            index += 1;
            const i = index;
            return (
              <button
                key={item.action}
                type="button"
                role="menuitem"
                tabIndex={-1}
                disabled={!item.enabled}
                data-active={i === active || undefined}
                onMouseEnter={() => item.enabled && setActive(i)}
                onClick={() => void run(item.action)}
                className="native-context-menu-item"
              >
                <span>{label(lang, item.action)}</span>
                {SHORTCUTS[item.action] && <kbd>{SHORTCUTS[item.action]}</kbd>}
              </button>
            );
          })}
        </div>
      ))}
    </div>
  );
}
