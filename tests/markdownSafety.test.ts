import { describe, expect, test } from "bun:test";
import {
  isAllowedMarkdownImageSrc,
  sanitizeMarkdownLinkHref,
} from "../src/lib/markdownSafety";

describe("markdownSafety defense-in-depth (XSS / Exfiltration / Navigation Guard)", () => {
  test("blocks javascript:, data:, file:, vbscript: links and allows only http(s)", () => {
    expect(sanitizeMarkdownLinkHref("https://example.com/docs")).toBe(
      "https://example.com/docs",
    );
    expect(sanitizeMarkdownLinkHref("http://127.0.0.1:8080")).toBe(
      "http://127.0.0.1:8080",
    );
    expect(sanitizeMarkdownLinkHref("javascript:alert(1)")).toBeNull();
    expect(sanitizeMarkdownLinkHref("JAVASCRIPT:alert(1)")).toBeNull();
    expect(sanitizeMarkdownLinkHref("data:text/html,<script>alert(1)</script>")).toBeNull();
    expect(sanitizeMarkdownLinkHref("file:///C:/Windows/win.ini")).toBeNull();
    expect(sanitizeMarkdownLinkHref("")).toBeNull();
    expect(sanitizeMarkdownLinkHref(undefined)).toBeNull();
  });

  test("blocks external exfiltration images and SVG data URIs while allowing safe raster data URIs", () => {
    expect(
      isAllowedMarkdownImageSrc("https://attacker.example/leak?secret=abc"),
    ).toBe(false);
    expect(
      isAllowedMarkdownImageSrc("http://127.0.0.1:8080/internal"),
    ).toBe(false);
    expect(
      isAllowedMarkdownImageSrc("data:image/svg+xml;base64,PHN2Zz4="),
    ).toBe(false);
    expect(
      isAllowedMarkdownImageSrc("data:image/png;base64,iVBORw0KGgo="),
    ).toBe(true);
    expect(
      isAllowedMarkdownImageSrc("data:image/jpeg;base64,/9j/4AAQSkZJRg=="),
    ).toBe(true);
    expect(isAllowedMarkdownImageSrc(undefined)).toBe(false);
  });
});
