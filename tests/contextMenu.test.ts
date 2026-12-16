import { describe, expect, test } from "bun:test";
import {
  contextMenuGroups,
  externalLinkHref,
  messageMarkdownAt,
  setMessageMarkdown,
  type ContextTarget,
} from "../src/lib/contextMenu";

const base: ContextTarget = {
  editable: false,
  readOnly: false,
  secret: false,
  hasSelection: false,
  linkHref: null,
  inMessage: false,
  image: false,
};

const actions = (t: ContextTarget) =>
  contextMenuGroups(t).map((g) => g.map((i) => `${i.action}${i.enabled ? "" : "(off)"}`));

describe("context menu model", () => {
  test("blank area opens no menu (no browser Back / Reload / Print)", () => {
    expect(contextMenuGroups(base)).toEqual([]);
  });

  test("selected page text offers Copy only", () => {
    expect(actions({ ...base, hasSelection: true })).toEqual([["copy"]]);
  });

  test("text field without a selection can still paste and select all", () => {
    expect(actions({ ...base, editable: true })).toEqual([
      ["cut(off)", "copy(off)", "paste"],
      ["selectAll"],
    ]);
  });

  test("text field with a selection enables cut and copy", () => {
    expect(actions({ ...base, editable: true, hasSelection: true })).toEqual([
      ["cut", "copy", "paste"],
      ["selectAll"],
    ]);
  });

  test("read-only field never cuts or pastes", () => {
    expect(actions({ ...base, editable: true, readOnly: true, hasSelection: true })).toEqual([
      ["cut(off)", "copy", "paste(off)"],
      ["selectAll"],
    ]);
  });

  test("password field never copies its text", () => {
    expect(actions({ ...base, editable: true, secret: true, hasSelection: true })).toEqual([
      ["cut(off)", "copy(off)", "paste"],
      ["selectAll"],
    ]);
  });

  test("chat messages offer Copy as Markdown, after Copy when text is selected", () => {
    expect(actions({ ...base, inMessage: true })).toEqual([["copyMarkdown"]]);
    expect(actions({ ...base, inMessage: true, hasSelection: true })).toEqual([
      ["copy", "copyMarkdown"],
    ]);
  });

  test("a link inside a message keeps its own group above the copy group", () => {
    expect(actions({ ...base, inMessage: true, linkHref: "https://example.com" })).toEqual([
      ["openLink", "copyLink"],
      ["copyMarkdown"],
    ]);
  });

  test("images offer Copy image and Save image, never the message's Markdown", () => {
    expect(actions({ ...base, image: true })).toEqual([["copyImage", "saveImage"]]);
    expect(actions({ ...base, image: true, inMessage: true })).toEqual([
      ["copyImage", "saveImage"],
    ]);
  });

  test("message markdown is found from any element inside the message", () => {
    const root = { parentElement: null } as unknown as Element;
    const child = { parentElement: root } as unknown as Element;
    const outside = { parentElement: null } as unknown as Element;
    setMessageMarkdown(root, "**bold** and `code`");
    expect(messageMarkdownAt(child)).toBe("**bold** and `code`");
    expect(messageMarkdownAt(outside)).toBeNull();
    setMessageMarkdown(root, "   ");
    expect(messageMarkdownAt(child)).toBeNull();
  });

  test("links offer open in browser and copy link, plus copy when text is selected", () => {
    const href = "https://example.com/a";
    expect(actions({ ...base, linkHref: href })).toEqual([["openLink", "copyLink"]]);
    expect(actions({ ...base, linkHref: href, hasSelection: true })).toEqual([
      ["openLink", "copyLink"],
      ["copy"],
    ]);
  });

  test("only http(s) links are treated as external", () => {
    expect(externalLinkHref("https://example.com/x?y=1")).toBe("https://example.com/x?y=1");
    expect(externalLinkHref(" http://localhost:1235/ ")).toBe("http://localhost:1235/");
    expect(externalLinkHref("javascript:alert(1)")).toBeNull();
    expect(externalLinkHref("file:///C:/Windows/win.ini")).toBeNull();
    expect(externalLinkHref("#section")).toBeNull();
    expect(externalLinkHref("https://exa mple.com")).toBeNull();
    expect(externalLinkHref(null)).toBeNull();
  });
});
