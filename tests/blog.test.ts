import { describe, expect, test } from "bun:test";
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { build, parsePost } from "../blog/build";

const post = (ja = "本文", en = "Body", title = "Title") =>
  `---\ntitle_ja: 題\ntitle_en: ${title}\ndescription_ja: 説明\ndescription_en: Text\n---\n\n<!-- ja -->\n${ja}\n\n<!-- en -->\n${en}\n`;

describe("blog", () => {
  test("builds every published post, and its local links resolve", () => {
    const out = mkdtempSync(join(tmpdir(), "noahs-blog-"));
    try {
      const posts = build(undefined, out);
      expect(posts.length).toBeGreaterThan(0);
      const site = join(import.meta.dir, "../site");
      const index = readFileSync(join(out, "index.html"), "utf8");
      for (const p of posts) expect(index).toContain(`href="./${p.slug}/"`);

      for (const path of ["", ...posts.map((p) => p.slug)]) {
        const html = readFileSync(join(out, path, "index.html"), "utf8");
        expect(html).toContain("script-src 'self'");
        expect(html.match(/aria-current="page"/g)).toHaveLength(1);
        for (const [, url] of html.matchAll(/(?:href|src)="(\.[^"#]*)/g)) {
          const at = new URL(url, `https://x/blog/${path ? `${path}/` : ""}`).pathname;
          const file = at.startsWith("/blog/") ? join(out, at.slice(6)) : join(site, at);
          expect(existsSync(file), `${path}: ${url}`).toBe(true);
        }
      }
    } finally {
      rmSync(out, { recursive: true, force: true });
    }
  });

  test("shows raw HTML as text and refuses unsafe links", () => {
    expect(parsePost("2026-01-02-a.md", post("<script>x</script>")).ja).not.toContain("<script");
    for (const url of ["javascript:alert(1)", "http://example.com", "//example.com", "data:text/html,x"]) {
      expect(() => parsePost("2026-01-02-a.md", post(`[x](${url})`)), url).toThrow("link not allowed");
    }
    expect(() => parsePost("2026-01-02-a.md", post("![x](https://example.com/x.png)"))).toThrow("image not allowed");
    expect(parsePost("2026-01-02-a.md", post("![x](../../assets/logo.png)")).ja).toContain("<img");
  });

  test("reads CRLF files and rejects incomplete posts", () => {
    expect(parsePost("2026-01-02-a.md", post().replace(/\n/g, "\r\n")).date).toBe("2026-01-02");
    expect(() => parsePost("2026-02-30-a.md", post())).toThrow("name must be");
    expect(() => parsePost("../2026-01-02-A b.md", post())).toThrow("name must be");
    expect(() => parsePost("2026-01-02-a.md", post("本文", " "))).toThrow("both languages");
    expect(() => parsePost("2026-01-02-a.md", post("本文", "Body", ""))).toThrow("title_en");
  });
});
