// The approval window's page (opened by native_confirm.rs, one window per request).
// It shows the request it was given at creation and sends back yes or no. Everything is
// written with textContent; nothing from the request is parsed as HTML.

import { invoke } from "@tauri-apps/api/core";
import {
  APPROVAL_ARM_DELAY_MS,
  parseApprovalPayload,
  type ApprovalKind,
  type ApprovalPayload,
} from "../lib/approvalPayload";
import "./approval.css";

declare global {
  interface Window {
    __NOAHS_APPROVAL__?: unknown;
  }
}

const SVG_NS = "http://www.w3.org/2000/svg";

// Lucide icon outlines (terminal, shield, plug, triangle-alert).
const ICONS: Record<ApprovalKind | "warning", string[]> = {
  command: ["M4 17l6-6-6-6", "M12 19h8"],
  permission: [
    "M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z",
  ],
  mcp: ["M12 22v-5", "M9 8V2", "M15 8V2", "M18 8v5a4 4 0 0 1-4 4h-4a4 4 0 0 1-4-4V8Z"],
  warning: [
    "m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3",
    "M12 9v4",
    "M12 17h.01",
  ],
};

function icon(name: ApprovalKind | "warning", className: string): SVGSVGElement {
  const svg = document.createElementNS(SVG_NS, "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("fill", "none");
  svg.setAttribute("stroke", "currentColor");
  svg.setAttribute("stroke-width", "2");
  svg.setAttribute("stroke-linecap", "round");
  svg.setAttribute("stroke-linejoin", "round");
  svg.setAttribute("aria-hidden", "true");
  svg.setAttribute("class", className);
  for (const d of ICONS[name]) {
    const path = document.createElementNS(SVG_NS, "path");
    path.setAttribute("d", d);
    svg.appendChild(path);
  }
  return svg;
}

function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  className: string,
  text?: string,
): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

function applyTheme(theme: ApprovalPayload["theme"], lang: ApprovalPayload["lang"]) {
  const root = document.documentElement;
  root.lang = lang;
  root.classList.toggle("light", theme === "light");
  root.classList.toggle("midnight", theme === "midnight");
  root.classList.toggle("dark", theme !== "light");
}

function render(root: HTMLElement, p: ApprovalPayload) {
  root.classList.toggle("is-caution", p.caution);

  const head = el("div", "approval-head");
  head.appendChild(icon(p.kind, "approval-kind-icon"));
  const heading = el("h1", "approval-heading", p.heading);
  heading.id = "approval-heading";
  head.appendChild(heading);
  root.appendChild(head);
  root.setAttribute("aria-labelledby", heading.id);

  if (p.warning) {
    const warn = el("p", "approval-warning");
    warn.appendChild(icon("warning", "approval-warning-icon"));
    warn.appendChild(el("span", "", p.warning));
    root.appendChild(warn);
  }
  if (p.message) root.appendChild(el("p", "approval-message", p.message));
  if (p.code !== null) root.appendChild(el("pre", "approval-code", p.code));
  if (p.facts.length > 0) {
    const list = el("dl", "approval-facts");
    for (const fact of p.facts) {
      const row = el("div", "approval-fact");
      row.append(el("dt", "", fact.label), el("dd", "", fact.value));
      list.appendChild(row);
    }
    root.appendChild(list);
  }

  // Same order and look as the chat's suggestion chips: the yes chip first, with its
  // shortcut, then the no chip.
  const actions = el("div", "approval-actions");
  const ok = el("button", "approval-chip approval-ok");
  ok.appendChild(el("span", "", p.okLabel));
  if (p.defaultOk) {
    const keys = el("span", "approval-keys");
    keys.setAttribute("aria-hidden", "true");
    keys.append(el("kbd", "", "Ctrl"), el("kbd", "", "⏎"));
    ok.appendChild(keys);
    ok.setAttribute("aria-keyshortcuts", "Control+Enter");
  }
  const cancel = el("button", "approval-chip approval-cancel", p.cancelLabel);
  cancel.setAttribute("aria-keyshortcuts", "Escape");
  ok.type = "button";
  cancel.type = "button";
  ok.disabled = true;
  cancel.disabled = true;
  actions.append(ok, cancel);
  root.appendChild(actions);

  let answered = false;
  let armed = false;
  const send = (approved: boolean) => {
    if (answered) return;
    answered = true;
    cancel.disabled = true;
    ok.disabled = true;
    // Rust closes the window once it has the answer.
    invoke("approval_respond", { nonce: p.nonce, approved }).catch(() => undefined);
  };
  cancel.addEventListener("click", () => send(false));
  ok.addEventListener("click", () => send(true));
  window.addEventListener(
    "keydown",
    (event) => {
      if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        send(false);
        return;
      }
      // Ctrl+Enter answers yes only where the chip shows it, and only once armed.
      // Plain Enter does nothing: no button starts focused.
      if (event.key === "Enter" && event.ctrlKey && !event.isComposing) {
        event.preventDefault();
        if (armed && p.defaultOk) send(true);
      }
    },
    true,
  );

  const arm = () => {
    if (answered) return;
    armed = true;
    cancel.disabled = false;
    ok.disabled = false;
  };
  // The content plus the body's 1px border on each side. (The body itself stretches to
  // the window, so measuring it would never let the window shrink.)
  const height = Math.ceil(root.getBoundingClientRect().height) + 2;
  invoke("approval_fit", { nonce: p.nonce, height })
    .catch(() => undefined)
    .finally(() => window.setTimeout(arm, APPROVAL_ARM_DELAY_MS));
}

function renderBroken(root: HTMLElement) {
  root.appendChild(
    el(
      "p",
      "approval-message",
      "この確認を表示できませんでした。Alt+F4 で閉じると「拒否」になります。 / This approval could not be shown. Close it with Alt+F4 to deny.",
    ),
  );
}

const root = document.getElementById("approval");
if (root) {
  const payload = parseApprovalPayload(window.__NOAHS_APPROVAL__);
  if (payload) {
    applyTheme(payload.theme, payload.lang);
    render(root, payload);
  } else {
    renderBroken(root);
  }
}
document.addEventListener("contextmenu", (event) => event.preventDefault());
