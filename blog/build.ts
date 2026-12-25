// Builds site/blog/ from blog/posts/*.md. Run: bun blog/build.ts
// The header and footer come from site/models/index.html, so the blog follows the rest of the site.
import { mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { basename, join } from "node:path";

const ROOT = join(import.meta.dir, "..");
const FIELDS = ["title_ja", "title_en", "description_ja", "description_en"] as const;

type Field = (typeof FIELDS)[number];
export type Post = Record<Field, string> & { slug: string; date: string; ja: string; en: string };

// Bun's built-in Markdown renderer; its types are not part of this project's dependencies.
const markdown = (globalThis as any).Bun.markdown as {
  html(source: string, options?: Record<string, boolean>): string;
};

export function escapeHtml(text: string): string {
  return text
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

function render(source: string, name: string): string {
  // Raw HTML in a post is shown as text, never as markup.
  const html = markdown.html(source, { noHtmlBlocks: true, noHtmlSpans: true });
  for (const [, tag, url] of html.matchAll(/<(a|img)\b[^>]*?\s(?:href|src)="([^"]*)"/g)) {
    // The page CSP only loads images from the site itself.
    const allowed = tag === "img" ? /^\.\.?\// : /^(https:\/\/|\.\.?\/|#)/;
    if (!allowed.test(url)) throw new Error(`${name}: ${tag === "img" ? "image" : "link"} not allowed: ${url}`);
  }
  return html
    .replace(/<table>/g, '<div class="table-scroll"><table>')
    .replace(/<\/table>/g, "</table></div>");
}

export function parsePost(fileName: string, raw: string): Post {
  const name = basename(fileName, ".md");
  const date = name.match(/^(\d{4}-\d{2}-\d{2})-[a-z0-9]+(?:-[a-z0-9]+)*$/)?.[1];
  const parsed = date ? new Date(`${date}T00:00:00Z`) : null;
  if (!date || !parsed || Number.isNaN(+parsed) || parsed.toISOString().slice(0, 10) !== date) {
    throw new Error(`${fileName}: name must be YYYY-MM-DD-lowercase-words.md`);
  }

  const parts = raw
    .replace(/\r\n/g, "\n")
    .match(/^---\n([\s\S]*?)\n---\n\s*<!-- ja -->\n([\s\S]*?)\n<!-- en -->\n([\s\S]*)$/);
  if (!parts) throw new Error(`${fileName}: needs front matter, then <!-- ja --> and <!-- en --> sections`);

  const meta: Record<string, string> = {};
  for (const line of parts[1].split("\n")) {
    const colon = line.indexOf(":");
    if (colon > 0) meta[line.slice(0, colon).trim()] = line.slice(colon + 1).trim();
  }
  for (const field of FIELDS) {
    if (!meta[field]) throw new Error(`${fileName}: ${field} is missing`);
  }
  if (!parts[2].trim() || !parts[3].trim()) throw new Error(`${fileName}: both languages need a body`);

  return {
    ...(meta as Record<Field, string>),
    slug: name,
    date,
    ja: render(parts[2], fileName),
    en: render(parts[3], fileName),
  };
}

function both(ja: string, en: string): string {
  return `<span class="i18n-en">${en}</span><span class="i18n-ja">${ja}</span>`;
}

function dateHtml(date: string): string {
  const [y, m, d] = date.split("-").map(Number);
  const en = new Date(`${date}T00:00:00Z`).toLocaleDateString("en-US", {
    year: "numeric",
    month: "long",
    day: "numeric",
    timeZone: "UTC",
  });
  return `<time datetime="${date}">${both(`${y}年${m}月${d}日`, en)}</time>`;
}

type Page = Record<Field, string> & { depth: 1 | 2; main: string };

function page(template: string, p: Page): string {
  const start = template.indexOf("<body>");
  const mainStart = template.indexOf('<main id="main">');
  const mainEnd = template.indexOf("</main>");
  const current = '<a href="./" aria-current="page">';
  const blogLink = '<a href="../blog/">';
  if (start < 0 || mainStart < start || mainEnd < mainStart) throw new Error("site/models/index.html: layout changed");
  let top = template.slice(start, mainStart);
  if (!top.includes(current) || !top.includes(blogLink)) throw new Error("site/models/index.html: nav changed");
  top = top.replace(current, '<a href="../models/">').replace(blogLink, '<a href="../blog/" aria-current="page">');

  const csp = template.match(/<meta http-equiv="Content-Security-Policy"[^>]*>/)?.[0];
  if (!csp) throw new Error("site/models/index.html: Content-Security-Policy is missing");

  const t = {
    title_ja: escapeHtml(p.title_ja),
    title_en: escapeHtml(p.title_en),
    description_ja: escapeHtml(p.description_ja),
    description_en: escapeHtml(p.description_en),
  };
  const up = "../".repeat(p.depth);
  const deepen = (html: string) => (p.depth === 2 ? html.replace(/(href|src)="\.\.\//g, '$1="../../') : html);

  return `<!DOCTYPE html>
<html lang="en" data-lang="en">
<head>
  <meta charset="UTF-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1.0" />
  ${csp}
  <meta name="referrer" content="strict-origin-when-cross-origin" />
  <meta name="color-scheme" content="light dark" />
  <title>${t.title_en} — Noah's Ark</title>
  <meta name="description" content="${t.description_en}" />
  <meta name="x-title-en" content="${t.title_en} — Noah's Ark" />
  <meta name="x-title-ja" content="${t.title_ja} — Noah's Ark" />
  <meta name="x-description-en" content="${t.description_en}" />
  <meta name="x-description-ja" content="${t.description_ja}" />
  <meta property="og:title" content="${t.title_en}" />
  <meta property="og:description" content="${t.description_en}" />
  <meta property="og:type" content="${p.depth === 2 ? "article" : "website"}" />
  <meta property="og:image" content="${up}assets/logo.png" />
  <link rel="icon" type="image/svg+xml" href="${up}assets/icon.svg" />
  <link rel="alternate icon" type="image/png" href="${up}assets/favicon.png" />
  <link rel="stylesheet" href="${up}assets/styles.css" />
  <script src="${up}assets/site.js"></script>
</head>
${deepen(top)}<main id="main" class="blog">
${p.main}
  ${deepen(template.slice(mainEnd))}`;
}

export function build(
  postsDir = join(ROOT, "blog/posts"),
  outDir = join(ROOT, "site/blog"),
  template = readFileSync(join(ROOT, "site/models/index.html"), "utf8").replace(/\r\n/g, "\n"),
): Post[] {
  const posts = readdirSync(postsDir)
    .filter((f) => f.endsWith(".md"))
    .sort()
    .reverse()
    .map((f) => parsePost(f, readFileSync(join(postsDir, f), "utf8")));

  // Every page is rendered before anything is written, so a bad post cannot leave a half-built blog.
  const pages = new Map<string, string>();
  for (const post of posts) {
    pages.set(
      post.slug,
      page(template, {
        ...post,
        depth: 2,
        main: `    <article class="wrap-narrow">
      <header class="article-head">
        <h1 class="h2">${both(escapeHtml(post.title_ja), escapeHtml(post.title_en))}</h1>
        <p class="article-date">${dateHtml(post.date)}</p>
      </header>
      <div class="post-body i18n-ja">
${post.ja}      </div>
      <div class="post-body i18n-en">
${post.en}      </div>
      <p class="post-back"><a href="../" class="text-link">${both("ブログ一覧へ", "All posts")}</a></p>
    </article>`,
      }),
    );
  }
  const items = posts.map(
    (post) => `        <li>
          <p class="small">${dateHtml(post.date)}</p>
          <h2 class="h3"><a href="./${post.slug}/">${both(escapeHtml(post.title_ja), escapeHtml(post.title_en))}</a></h2>
          <p class="muted">${both(escapeHtml(post.description_ja), escapeHtml(post.description_en))}</p>
        </li>`,
  );
  pages.set(
    "",
    page(template, {
      depth: 1,
      title_ja: "ブログ",
      title_en: "Blog",
      description_ja: "Noah's Ark の開発メモと使い方。書くことがあるときに更新します。",
      description_en: "Development notes and tips for Noah's Ark. Updated when there is something to say.",
      main: `    <div class="wrap-narrow">
      <header class="article-head">
        <h1 class="display">${both("ブログ", "Blog")}</h1>
        <p class="lede">${both("開発メモと使い方。書くことがあるときに更新します。", "Development notes and tips. Updated when there is something to say.")}</p>
      </header>
      <ul class="post-list">
${items.join("\n")}
      </ul>
    </div>`,
    }),
  );

  rmSync(outDir, { recursive: true, force: true });
  for (const [path, html] of pages) {
    mkdirSync(join(outDir, path), { recursive: true });
    writeFileSync(join(outDir, path, "index.html"), html);
  }
  return posts;
}

if (import.meta.main) {
  console.log(`Built ${build().length} blog post(s) into site/blog/`);
}
