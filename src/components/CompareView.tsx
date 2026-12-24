import { ArrowUp, Brain, Gauge, Square } from "lucide-react";
import { useEffect, useState, type KeyboardEvent } from "react";
import ReactMarkdown from "react-markdown";
import rehypeSanitize from "rehype-sanitize";
import remarkGfm from "remark-gfm";
import { formatMetrics } from "../lib/exportMarkdown";
import { resolveLanguage, tr } from "../lib/i18n";
import {
  isAllowedMarkdownImageSrc,
  sanitizeMarkdownLinkHref,
} from "../lib/markdownSafety";
import { useChatStore } from "../store/chatStore";
import { SelectMenu } from "./ui/SelectMenu";

export function CompareView() {
  const config = useChatStore((s) => s.config);
  const models = useChatStore((s) => s.models);
  const compareResults = useChatStore((s) => s.compareResults);
  const runCompare = useChatStore((s) => s.runCompare);
  const abortCompare = useChatStore((s) => s.abortCompare);

  const isLight = config?.ui.theme === "light";
  const lang = resolveLanguage(config?.ui.language);
  const defaultModel = config?.defaultModel || models[0] || "";
  const defaultParams = config?.defaultParams ?? {
    temperature: 0.7,
    topP: 0.9,
    topK: null,
    minP: null,
    repeatPenalty: null,
    maxTokens: 2048,
    seed: null,
    grammar: null,
  };

  const [leftModel, setLeftModel] = useState(defaultModel);
  const [rightModel, setRightModel] = useState(models[1] || defaultModel);
  const [leftTemp, setLeftTemp] = useState(0.3);
  const [rightTemp, setRightTemp] = useState(0.9);
  const [leftSys, setLeftSys] = useState(config?.systemPrompt ?? "");
  const [rightSys, setRightSys] = useState(config?.systemPrompt ?? "");
  const [prompt, setPrompt] = useState("");

  useEffect(() => {
    if (!leftModel && defaultModel) {
      setLeftModel(defaultModel);
    }
    if (!rightModel && (models[1] || defaultModel)) {
      setRightModel(models[1] || defaultModel);
    }
  }, [defaultModel, models, leftModel, rightModel]);

  const sanitizeTemp = (raw: string, fallback: number): number => {
    const n = Number(raw);
    if (!Number.isFinite(n)) return fallback;
    return Math.min(2, Math.max(0, n));
  };

  const isRunning =
    compareResults.left.isStreaming || compareResults.right.isStreaming;

  const handleRun = async () => {
    const trimmed = prompt.trim();
    if (!trimmed || isRunning) return;
    await runCompare(trimmed, [], [
      {
        slot: "left",
        model: leftModel || defaultModel,
        params: { ...defaultParams, temperature: leftTemp },
        systemPrompt: leftSys,
      },
      {
        slot: "right",
        model: rightModel || defaultModel,
        params: { ...defaultParams, temperature: rightTemp },
        systemPrompt: rightSys,
      },
    ]);
  };

  const handleKeyDown = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    if (e.nativeEvent.isComposing) return;
    if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault();
      void handleRun();
    }
  };

  const inputCls =
    "rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-input)] px-2 py-1 text-xs text-[var(--text-primary)] outline-none transition focus:border-[var(--border-strong)]";

  const renderSlot = (
    slot: "left" | "right",
    label: string,
    modelVal: string,
    setModelVal: (v: string) => void,
    tempVal: number,
    setTempVal: (v: number) => void,
    sysVal: string,
    setSysVal: (v: string) => void,
  ) => {
    const res = compareResults[slot];
    const metricsStr = formatMetrics(res.metrics);

    return (
      <div
        className="flex min-w-0 flex-1 flex-col overflow-hidden rounded-lg border"
        style={{
          backgroundColor: "var(--bg-surface)",
          borderColor: "var(--border-subtle)",
        }}
      >
        <div
          className="space-y-2 border-b p-3"
          style={{ borderColor: "var(--border-subtle)" }}
        >
          <div className="flex items-center justify-between gap-2">
            <span
              className="text-xs font-semibold"
              style={{ color: "var(--text-primary)" }}
            >
              {label}
            </span>
            <div className="flex items-center gap-2">
              {models.length > 0 ? (
                <SelectMenu
                  value={modelVal}
                  onChange={setModelVal}
                  size="sm"
                  className="w-[180px]"
                  options={models.map((m) => ({ value: m, label: m }))}
                  ariaLabel={tr(lang, `${label} のモデル`, `Model for ${label}`)}
                />
              ) : (
                <input
                  type="text"
                  value={modelVal}
                  onChange={(e) => setModelVal(e.target.value)}
                  placeholder={tr(lang, "モデル名", "Model name")}
                  className={`${inputCls} w-36`}
                />
              )}
              <label className="flex items-center gap-1 text-[11px] text-slate-400">
                {tr(lang, "温度", "Temp")}
                <input
                  type="number"
                  min={0}
                  max={2}
                  step={0.1}
                  value={tempVal}
                  onChange={(e) =>
                    setTempVal(sanitizeTemp(e.target.value, tempVal))
                  }
                  className={`${inputCls} w-14`}
                />
              </label>
            </div>
          </div>
          <input
            type="text"
            value={sysVal}
            onChange={(e) => setSysVal(e.target.value)}
            placeholder={tr(
              lang,
              "システムプロンプト（こちら側だけに適用）",
              "System prompt (this side only)",
            )}
            className={`${inputCls} w-full`}
          />
        </div>

        <div className="flex-1 overflow-y-auto p-4 text-sm">
          {res.error && (
            <p className="rounded-lg border border-[var(--danger-border)] bg-[var(--danger-soft)] p-2.5 text-xs text-[var(--danger)]">
              {res.error}
            </p>
          )}
          {res.reasoning && (
            <details className="mb-2.5 rounded-lg border border-slate-700/70 bg-slate-900/50 px-3 py-2 text-xs text-slate-400">
              <summary className="flex cursor-pointer items-center gap-1.5 font-medium text-slate-300">
                <Brain className="h-3.5 w-3.5 text-indigo-400" />
                {tr(lang, "思考プロセス", "Thinking")}
              </summary>
              <div className="mt-2 whitespace-pre-wrap">{res.reasoning}</div>
            </details>
          )}
          {res.content.trim() ? (
            <div className="markdown-body">
              <ReactMarkdown
                remarkPlugins={[remarkGfm]}
                rehypePlugins={[rehypeSanitize]}
                components={{
                  a({ href, children }) {
                    const safeHref = sanitizeMarkdownLinkHref(href);
                    if (!safeHref) return <span>{children}</span>;
                    return (
                      <a
                        href={safeHref}
                        rel="noopener noreferrer"
                        onClick={(e) => {
                          e.preventDefault();
                          void navigator.clipboard
                            ?.writeText(safeHref)
                            .catch(() => {});
                        }}
                        title={tr(
                          lang,
                          `クリックで URL をコピー: ${safeHref}`,
                          `Click to copy URL: ${safeHref}`,
                        )}
                        className="cursor-pointer underline decoration-sky-400/60 underline-offset-2"
                      >
                        {children}
                      </a>
                    );
                  },
                  img({ src, alt }) {
                    if (!isAllowedMarkdownImageSrc(src)) {
                      return (
                        <span className="inline-block rounded border border-white/10 px-2 py-0.5 font-mono text-[11px] text-zinc-400">
                          {tr(
                            lang,
                            `[外部画像をブロック: ${alt || "image"}]`,
                            `[External image blocked: ${alt || "image"}]`,
                          )}
                        </span>
                      );
                    }
                    return (
                      <img
                        src={src}
                        alt={alt ?? "image"}
                        className="my-2 max-h-64 rounded-xl"
                      />
                    );
                  },
                }}
              >
                {res.content}
              </ReactMarkdown>
            </div>
          ) : res.isStreaming ? (
            <span
              className="streaming-caret"
              aria-label={tr(lang, "生成中", "Streaming")}
            />
          ) : (
            <p className="text-xs text-slate-500">
              {res.reasoning
                ? tr(lang, "回答の本文がありません。", "There is no answer text.")
                : tr(
                    lang,
                    "プロンプトを入力して並列比較を実行してください",
                    "Enter a prompt to run a side-by-side comparison",
                  )}
            </p>
          )}
        </div>

        {metricsStr && (
          <div
            className="flex items-center justify-end gap-1 border-t px-3 py-1.5 font-mono text-[11px] text-slate-400"
            style={{ borderColor: "var(--border-subtle)" }}
          >
            <Gauge className="h-3 w-3 text-indigo-400" />
            {metricsStr}
          </div>
        )}
      </div>
    );
  };

  return (
    <div className="flex flex-1 flex-col overflow-hidden">
      <div className="flex flex-1 gap-3 overflow-hidden p-3">
        {renderSlot(
          "left",
          "A",
          leftModel,
          setLeftModel,
          leftTemp,
          setLeftTemp,
          leftSys,
          setLeftSys,
        )}
        {renderSlot(
          "right",
          "B",
          rightModel,
          setRightModel,
          rightTemp,
          setRightTemp,
          rightSys,
          setRightSys,
        )}
      </div>

      <div className="px-4 pb-4 pt-1">
        <div className="ui-composer-shell mx-auto flex max-w-4xl items-end gap-2 p-2">
          <textarea
            value={prompt}
            onChange={(e) => setPrompt(e.target.value)}
            onKeyDown={handleKeyDown}
            rows={2}
            disabled={isRunning}
            placeholder={tr(
              lang,
              "両方のモデルに送信",
              "Message both models",
            )}
            className={`min-h-[44px] flex-1 resize-none bg-transparent px-2.5 py-2 text-sm outline-none disabled:opacity-50 ${
              isLight
                ? "text-zinc-900 placeholder-zinc-400"
                : "text-zinc-100 placeholder-zinc-500"
            }`}
          />
          {isRunning ? (
            <button
              type="button"
              onClick={() => void abortCompare()}
              className="flex h-9 w-9 shrink-0 items-center justify-center rounded-full bg-zinc-200 text-zinc-950 hover:bg-white"
              title={tr(lang, "両方を停止 (Esc)", "Stop both (Esc)")}
              aria-label={tr(lang, "両方を停止", "Stop both")}
            >
              <Square className="h-3.5 w-3.5 fill-current" />
            </button>
          ) : (
            <button
              type="button"
              onClick={() => void handleRun()}
              disabled={!prompt.trim()}
              className="flex h-9 w-9 shrink-0 items-center justify-center rounded-full transition-opacity duration-100 hover:opacity-90 disabled:opacity-30"
              style={{
                backgroundColor: "var(--accent)",
                color: "var(--accent-fg)",
              }}
              title={tr(lang, "比較する (Enter)", "Compare (Enter)")}
              aria-label={tr(lang, "比較する", "Compare")}
            >
              <ArrowUp className="h-4 w-4 stroke-[2.2]" />
            </button>
          )}
        </div>
      </div>
    </div>
  );
}
