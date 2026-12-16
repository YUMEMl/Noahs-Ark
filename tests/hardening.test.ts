import { describe, expect, test } from "bun:test";
import { sanitizeHtmlForPreview, STRICT_ARTIFACT_CSP, svgPreviewDocument } from "../src/lib/artifactHtml";
import { CONFIRM_MIN_DELAY_MS, confirmClickAction } from "../src/lib/confirm";
import { canPasteInto, menuKeyAction } from "../src/lib/contextMenu";
import {
  MAX_IMPORT_FILE_BYTES,
  MAX_IMPORT_NODES,
  parseImportedSessionJson,
  saneImportTimestamp,
} from "../src/lib/exportMarkdown";

describe("two-step confirm button", () => {
  test("a double-click does not confirm; a deliberate second click does", () => {
    expect(confirmClickAction(null, 1000)).toBe("arm");
    expect(confirmClickAction(1000, 1000)).toBe("ignore");
    expect(confirmClickAction(1000, 1000 + CONFIRM_MIN_DELAY_MS - 1)).toBe("ignore");
    expect(confirmClickAction(1000, 1000 + CONFIRM_MIN_DELAY_MS)).toBe("confirm");
    // A typical double-click interval (well under 400 ms) must never be enough
    expect(CONFIRM_MIN_DELAY_MS).toBeGreaterThanOrEqual(300);
  });
});

describe("artifact preview document", () => {
  const HEAD = `<!doctype html><html><head><meta charset="utf-8"/>${STRICT_ARTIFACT_CSP}`;

  test("the strict CSP is always the first thing in the document", () => {
    const cases = [
      '<!-- <head> --><script>fetch("http://127.0.0.1:1235")</script>',
      '<div title="<head>">x</div>',
      '<head lang="en"><title>t</title></head><body>hi</body>',
      "<!DOCTYPE html><html><head><style>p{color:red}</style></head><body><p>x</p></body></html>",
      "<p>plain</p>",
      "",
    ];
    for (const raw of cases) {
      const out = sanitizeHtmlForPreview(raw);
      expect(out.startsWith(HEAD)).toBe(true);
      // Exactly one CSP, and never spliced into the model's own markup
      expect(out.split("Content-Security-Policy").length).toBe(2);
      expect(out).not.toContain("<head <meta");
      expect(out).not.toContain("<head<meta");
    }
    expect(svgPreviewDocument("<svg></svg>", true).startsWith(HEAD)).toBe(true);
  });

  test("meta refresh and <base> are removed whatever the attribute order", () => {
    for (const raw of [
      '<meta http-equiv="refresh" content="0;url=//evil.example">',
      '<meta content="0;url=//evil.example" http-equiv=refresh>',
      "<META HTTP-EQUIV = 'Refresh' content='0'>",
      '<base href="//evil.example/">',
    ]) {
      const body = sanitizeHtmlForPreview(raw).slice(HEAD.length);
      expect(body.toLowerCase()).not.toContain("refresh");
      expect(body.toLowerCase()).not.toContain("<base");
    }
  });
});

describe("context menu keys and paste target", () => {
  test("Enter never leaks to the composer while the menu is open", () => {
    expect(menuKeyAction("Enter", false)).toBe("close");
    expect(menuKeyAction("Enter", true)).toBe("run");
    expect(menuKeyAction("Escape", false)).toBe("close");
    expect(menuKeyAction("ArrowDown", false)).toBe("move");
    expect(menuKeyAction("Shift", false)).toBe("ignore");
    // Typing closes the menu and the key still reaches the field
    expect(menuKeyAction("a", false)).toBe("closeAndPass");
  });

  test("paste only goes into the field the menu was opened on", () => {
    const field = { isConnected: true };
    const other = { isConnected: true };
    expect(canPasteInto(field, field)).toBe(true);
    expect(canPasteInto(field, other)).toBe(false);
    expect(canPasteInto({ isConnected: false }, field)).toBe(false);
    expect(canPasteInto(null, null)).toBe(false);
  });
});

describe("session import limits", () => {
  const session = (extra: object) =>
    JSON.stringify({ title: "t", messages: [{ role: "user", content: "hi" }], ...extra });

  test("oversized files are rejected before parsing", () => {
    expect(() => parseImportedSessionJson(" ".repeat(MAX_IMPORT_FILE_BYTES + 1))).toThrow(
      /larger than/,
    );
  });

  test("message count is capped", () => {
    const many = Array.from({ length: MAX_IMPORT_NODES + 25 }, (_, i) => ({
      id: `n${i}`,
      role: "user",
      content: "",
    }));
    const imported = parseImportedSessionJson(session({ messages: many, nodes: many }));
    expect(imported.messages).toHaveLength(MAX_IMPORT_NODES);
    expect(imported.nodes).toHaveLength(MAX_IMPORT_NODES);
  });

  test("future, unreadable or absurdly long timestamps become the current time", () => {
    const now = Date.parse("2026-12-17T00:00:00Z");
    expect(saneImportTimestamp("2026-12-01T10:00:00Z", now)).toBe("2026-12-01T10:00:00Z");
    for (const bad of ["9999-12-31T23:59:59Z", "not a date", "", 42, null, `2026-01-01T00:00:00.${"0".repeat(64)}Z`]) {
      expect(saneImportTimestamp(bad, now)).toBe("2026-12-17T00:00:00.000Z");
    }
    const imported = parseImportedSessionJson(
      session({
        createdAt: "9999-12-31T23:59:59Z",
        messages: [{ role: "user", content: "hi", createdAt: "9999-01-01T00:00:00Z" }],
      }),
    );
    expect(Date.parse(imported.createdAt)).toBeLessThanOrEqual(Date.now() + 60_000);
    expect(Date.parse(imported.messages[0].createdAt)).toBeLessThanOrEqual(Date.now() + 60_000);
  });
});

describe("callers check whether a save succeeded", () => {
  test("slash commands and the RAG shortcut do not report success after a failed save", async () => {
    const inputBar = await Bun.file("src/components/InputBar.tsx").text();
    expect(inputBar).not.toMatch(/^\s*await setRouterConfig\(/m);
    expect(inputBar).not.toMatch(/^\s*await setSystemPrompt\(/m);
    const sidebar = await Bun.file("src/components/Sidebar.tsx").text();
    expect(sidebar).not.toMatch(/^\s*await updateRagConfig\(/m);
  });
});
