// What the approval window receives from Rust (`native_confirm::ApprovalPayload`).
// The page only shows it; anything malformed means the window cannot approve.

export type ApprovalKind = "command" | "permission" | "mcp";
export type ApprovalTheme = "light" | "dark" | "midnight";

export interface ApprovalFact {
  label: string;
  value: string;
}

export interface ApprovalPayload {
  nonce: string;
  theme: ApprovalTheme;
  lang: "ja" | "en";
  kind: ApprovalKind;
  heading: string;
  code: string | null;
  message: string | null;
  facts: ApprovalFact[];
  warning: string | null;
  okLabel: string;
  cancelLabel: string;
  caution: boolean;
  defaultOk: boolean;
}

const isString = (v: unknown): v is string => typeof v === "string";
const optString = (v: unknown): string | null | undefined =>
  v === null || v === undefined ? null : isString(v) ? v : undefined;

/** Check the raw object from the initialization script. Returns null if anything is off. */
export function parseApprovalPayload(raw: unknown): ApprovalPayload | null {
  if (!raw || typeof raw !== "object") return null;
  const r = raw as Record<string, unknown>;
  if (!isString(r.nonce) || r.nonce.length < 32) return null;
  if (!isString(r.heading) || !isString(r.okLabel) || !isString(r.cancelLabel)) return null;
  const kind = r.kind;
  if (kind !== "command" && kind !== "permission" && kind !== "mcp") return null;
  const tone = r.tone;
  if (tone !== "calm" && tone !== "caution") return null;
  const code = optString(r.code);
  const message = optString(r.message);
  const warning = optString(r.warning);
  if (code === undefined || message === undefined || warning === undefined) return null;
  if (!Array.isArray(r.facts)) return null;
  const facts: ApprovalFact[] = [];
  for (const f of r.facts) {
    if (!f || typeof f !== "object") return null;
    const { label, value } = f as Record<string, unknown>;
    if (!isString(label) || !isString(value)) return null;
    facts.push({ label, value });
  }
  const theme: ApprovalTheme =
    r.theme === "light" || r.theme === "midnight" ? r.theme : "dark";
  const caution = tone === "caution";
  return {
    nonce: r.nonce,
    theme,
    lang: r.lang === "en" ? "en" : "ja",
    kind,
    heading: r.heading,
    code,
    message,
    facts,
    warning,
    okLabel: r.okLabel,
    cancelLabel: r.cancelLabel,
    caution,
    // A high-risk request never starts with "yes" focused, whatever the payload says.
    defaultOk: r.defaultOk === true && !caution,
  };
}

/** How long the buttons stay inert after the window appears, so a keystroke or click
 * meant for the main window cannot land on "allow". */
export const APPROVAL_ARM_DELAY_MS = 450;
