import { Code2, Download, Eye, RotateCw, X } from "lucide-react";
import { useState } from "react";
import { triggerTextDownload } from "../lib/exportMarkdown";
import { resolveLanguage, tr } from "../lib/i18n";
import { useChatStore } from "../store/chatStore";

/**
 * 回答内の HTML / SVG をその場で表示するプレビューパネル。
 * iframe は `sandbox="allow-scripts"` のみ付与（`allow-same-origin` なし）のため
 * 親アプリの Tauri IPC や DOM / ストレージへ一切アクセスできない。
 */
export function ArtifactPreview() {
  const artifact = useChatStore((s) => s.activeArtifact);
  const setActiveArtifact = useChatStore((s) => s.setActiveArtifact);
  const isLight = useChatStore((s) => s.config?.ui.theme === "light");
  const lang = useChatStore((s) => resolveLanguage(s.config?.ui.language));
  const [view, setView] = useState<"preview" | "code">("preview");
  const [reloadKey, setReloadKey] = useState(0);

  if (!artifact) return null;

  const isSvg = artifact.language.toLowerCase() === "svg";
  const hasInlineScript = !isSvg && /<script[\s>]/i.test(artifact.code);
  // プレビューからの通信（127.0.0.1 の推論サーバーを含む）、<base> の差し替え、meta refresh を CSP で止める
  const STRICT_ARTIFACT_CSP =
    '<meta http-equiv="Content-Security-Policy" content="default-src \'none\'; style-src \'unsafe-inline\'; img-src data: blob:; font-src data:; base-uri \'none\'; form-action \'none\';"/>';
  const sanitizeHtmlForPreview = (raw: string): string => {
    const stripped = raw
      .replace(/<meta[^>]*http-equiv\s*=\s*["']?refresh["']?[^>]*>/gi, "")
      .replace(/<base\b[^>]*>/gi, "");
    if (/<head[\s>]/i.test(stripped)) {
      return stripped.replace(/<head([\s>])/i, `<head$1${STRICT_ARTIFACT_CSP}`);
    }
    return `<!doctype html><html><head><meta charset="utf-8"/>${STRICT_ARTIFACT_CSP}</head><body>${stripped}</body></html>`;
  };
  const srcDoc = isSvg
    ? `<!doctype html><html><head><meta charset="utf-8"/>${STRICT_ARTIFACT_CSP}<style>body{margin:0;min-height:100vh;display:flex;align-items:center;justify-content:center;background:#141416;color:#ececed;font-family:system-ui,sans-serif;}svg{max-width:100%;max-height:95vh;}</style></head><body>${artifact.code}</body></html>`
    : sanitizeHtmlForPreview(artifact.code);

  const handleDownload = () => {
    const ext = isSvg ? "svg" : "html";
    triggerTextDownload(
      `artifact.${ext}`,
      artifact.code,
      isSvg ? "image/svg+xml" : "text/html",
    );
  };

  return (
    <section
      className="flex h-full w-[42%] min-w-[260px] max-w-[680px] shrink-0 flex-col border-l"
      style={{
        backgroundColor: "var(--bg-sidebar)",
        borderColor: "var(--border-subtle)",
      }}
    >
      <div
        className="flex h-11 shrink-0 items-center justify-between border-b px-3"
        style={{ borderColor: "var(--border-subtle)" }}
      >
        <div className="flex min-w-0 items-center gap-2">
          <span className="truncate text-xs font-semibold">
            {artifact.title}
          </span>
          <span className="rounded bg-white/[0.08] px-1.5 py-0.5 font-mono text-[10px] uppercase text-zinc-400">
            {artifact.language}
          </span>
        </div>

        <div className="flex items-center gap-1">
          <div
            className={`flex rounded-lg p-0.5 text-[11px] ${
              isLight ? "bg-black/[0.05]" : "bg-white/[0.06]"
            }`}
          >
            <button
              type="button"
              onClick={() => setView("preview")}
              className={`flex items-center gap-1 rounded-md px-2 py-0.5 transition ${
                view === "preview"
                  ? isLight
                    ? "bg-white text-zinc-900 shadow-sm"
                    : "bg-white/[0.14] text-white"
                  : isLight
                    ? "text-zinc-600 hover:text-zinc-900"
                    : "text-zinc-400 hover:text-zinc-200"
              }`}
            >
              <Eye className="h-3 w-3" />
              {tr(lang, "プレビュー", "Preview")}
            </button>
            <button
              type="button"
              onClick={() => setView("code")}
              className={`flex items-center gap-1 rounded-md px-2 py-0.5 transition ${
                view === "code"
                  ? isLight
                    ? "bg-white text-zinc-900 shadow-sm"
                    : "bg-white/[0.14] text-white"
                  : isLight
                    ? "text-zinc-600 hover:text-zinc-900"
                    : "text-zinc-400 hover:text-zinc-200"
              }`}
            >
              <Code2 className="h-3 w-3" />
              {tr(lang, "コード", "Code")}
            </button>
          </div>

          <button
            type="button"
            onClick={() => setReloadKey((k) => k + 1)}
            className={`rounded-md p-1.5 ${
              isLight
                ? "text-zinc-500 hover:bg-black/[0.06] hover:text-zinc-900"
                : "text-zinc-400 hover:bg-white/[0.08] hover:text-zinc-100"
            }`}
            title={tr(lang, "プレビューを再読込", "Reload preview")}
            aria-label={tr(lang, "プレビューを再読込", "Reload preview")}
          >
            <RotateCw className="h-3.5 w-3.5" />
          </button>
          <button
            type="button"
            onClick={handleDownload}
            className={`rounded-md p-1.5 ${
              isLight
                ? "text-zinc-500 hover:bg-black/[0.06] hover:text-zinc-900"
                : "text-zinc-400 hover:bg-white/[0.08] hover:text-zinc-100"
            }`}
            title={tr(lang, "ファイルとして保存", "Save as file")}
            aria-label={tr(lang, "ファイルとして保存", "Download artifact")}
          >
            <Download className="h-3.5 w-3.5" />
          </button>
          <button
            type="button"
            onClick={() => setActiveArtifact(null)}
            className={`rounded-md p-1.5 ${
              isLight
                ? "text-zinc-500 hover:bg-black/[0.06] hover:text-zinc-900"
                : "text-zinc-400 hover:bg-white/[0.08] hover:text-zinc-100"
            }`}
            title={tr(lang, "プレビューを閉じる", "Close preview")}
            aria-label={tr(lang, "プレビューを閉じる", "Close preview")}
          >
            <X className="h-3.5 w-3.5" />
          </button>
        </div>
      </div>

      {view === "preview" && hasInlineScript && (
        <div
          className={`flex items-center justify-between gap-2 border-b px-3 py-1.5 text-[11px] ${
            isLight
              ? "border-amber-500/20 bg-amber-500/10 text-amber-800"
              : "border-amber-500/20 bg-amber-500/10 text-amber-200"
          }`}
        >
          <span>
            {tr(
              lang,
              "CSP 保護によりプレビュー内の <script> 実行は制限されます（JS 実行は保存してブラウザで開いてください）。",
              "Inline <script> execution is restricted by CSP sandbox (save and open in your browser to run JS).",
            )}
          </span>
        </div>
      )}

      <div className="min-h-0 flex-1 overflow-hidden">
        {view === "preview" ? (
          <iframe
            key={reloadKey}
            title={artifact.title}
            sandbox="allow-scripts"
            referrerPolicy="no-referrer"
            srcDoc={srcDoc}
            className="h-full w-full border-0 bg-white"
          />
        ) : (
          <pre className="h-full overflow-auto bg-[#121214] p-4 font-mono text-xs leading-relaxed text-zinc-200">
            <code>{artifact.code}</code>
          </pre>
        )}
      </div>
    </section>
  );
}
