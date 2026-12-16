/**
 * アーティファクト（モデルが書いた HTML）をプレビュー用の文書にする。
 *
 * CSP は必ず文書の先頭に置く。モデルの HTML の中から <head> を探して差し込むと、
 * コメントや属性値の中の "<head>" に入って効かなくなるため、探さない。
 * 後ろに続くモデル側の <html> / <head> / <body> は、HTML パーサが先頭の文書にまとめる。
 */
export const STRICT_ARTIFACT_CSP =
  "<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'; img-src data: blob:; font-src data:; base-uri 'none'; form-action 'none';\"/>";

const PREVIEW_HEAD = `<!doctype html><html><head><meta charset="utf-8"/>${STRICT_ARTIFACT_CSP}`;

export function sanitizeHtmlForPreview(raw: string): string {
  // 補助的な除去（主な防御は上の CSP とサンドボックス）。属性の順番や引用符の有無に関わらず落とす
  const stripped = raw
    .replace(/<meta\b[^>]*http-equiv\s*=\s*["']?\s*refresh\b[^>]*>/gi, "")
    .replace(/<base\b[^>]*>/gi, "")
    .replace(/<!doctype[^>]*>/gi, "");
  return `${PREVIEW_HEAD}</head><body>${stripped}</body></html>`;
}

export function svgPreviewDocument(svg: string, isLight: boolean): string {
  const background = isLight ? "#ffffff" : "#141416";
  const color = isLight ? "#0d0d0d" : "#ececed";
  return `${PREVIEW_HEAD}<style>body{margin:0;min-height:100vh;display:flex;align-items:center;justify-content:center;background:${background};color:${color};font-family:system-ui,sans-serif;}svg{max-width:100%;max-height:95vh;}</style></head><body>${svg}</body></html>`;
}
