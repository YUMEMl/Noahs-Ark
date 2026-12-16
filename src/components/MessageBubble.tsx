import {
  BookOpen,
  Brain,
  Activity,
  Check,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  ChevronUp,
  Copy,
  Eye,
  Gauge,
  GitFork,
  Hash,
  MoreHorizontal,
  Pencil,
  Play,
  RotateCcw,
  Send,
  ShieldAlert,
  Trash2,
  Volume2,
  VolumeX,
  WrapText,
} from "lucide-react";
import { memo, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import ReactMarkdown from "react-markdown";
import rehypeSanitize from "rehype-sanitize";
import remarkGfm from "remark-gfm";
import { formatMetrics } from "../lib/exportMarkdown";
import {
  formatCommandForApproval,
  hasInvisibleOrSpoofChars,
} from "../lib/commandDisplay";
import { resolveLanguage, tr } from "../lib/i18n";
import {
  isAllowedMarkdownImageSrc,
  sanitizeMarkdownLinkHref,
} from "../lib/markdownSafety";
import { tokenizeCodeLine } from "../lib/syntaxHighlight";
import { setMessageMarkdown } from "../lib/contextMenu";
import { tauriApi } from "../lib/tauri";
import { splitThinkBlocks } from "../lib/thinkParser";
import { useChatStore } from "../store/chatStore";
import { openImageLightbox } from "./ImageLightbox";
import { ConfirmButton } from "./ui/ConfirmButton";
import { TaskProgressCard } from "./TaskProgressCard";
import type {
  ChatMessage,
  CommandRisk,
  LanguageMode,
  PermissionLevel,
  ShellExecResult,
  ToolCallRecord,
} from "../types/llm";

interface MessageBubbleProps {
  message: ChatMessage;
  isLight: boolean;
  permissionLevel?: PermissionLevel;
  isStreaming?: boolean;
  canRegenerate?: boolean;
  onRegenerate?: () => void;
  onEditResend?: (messageId: string, newContent: string) => void;
  onDelete?: (messageId: string) => void;
  onFork?: (messageId: string) => void;
  onSwitchBranch?: (targetMessageId: string) => void;
  onSendCommandOutput?: (formattedOutput: string) => void;
}

function BranchNav({
  message,
  disabled,
  isLight,
  lang,
  onSwitchBranch,
}: {
  message: ChatMessage;
  disabled: boolean;
  isLight: boolean;
  lang: LanguageMode;
  onSwitchBranch?: (targetId: string) => void;
}) {
  if (message.siblingCount <= 1 || !onSwitchBranch) return null;
  const idx = message.siblingIndex;
  const total = message.siblingCount;
  const prevId = idx > 0 ? message.siblingIds[idx - 1] : null;
  const nextId = idx + 1 < total ? message.siblingIds[idx + 1] : null;

  return (
    <span
      className="inline-flex items-center gap-0.5 text-[11px] tabular-nums"
      style={{ color: "var(--text-secondary)" }}
    >
      <button
        type="button"
        disabled={disabled || !prevId}
        onClick={() => prevId && onSwitchBranch(prevId)}
        className={`rounded p-0.5 disabled:opacity-30 ${
          isLight ? "hover:text-zinc-900" : "hover:text-zinc-100"
        }`}
        title={tr(lang, "前の回答", "Previous response")}
        aria-label={tr(lang, "前の回答", "Previous response")}
      >
        <ChevronLeft className="h-3 w-3" />
      </button>
      <span className="px-0.5">
        {idx + 1}/{total}
      </span>
      <button
        type="button"
        disabled={disabled || !nextId}
        onClick={() => nextId && onSwitchBranch(nextId)}
        className={`rounded p-0.5 disabled:opacity-30 ${
          isLight ? "hover:text-zinc-900" : "hover:text-zinc-100"
        }`}
        title={tr(lang, "次の回答", "Next response")}
        aria-label={tr(lang, "次の回答", "Next response")}
      >
        <ChevronRight className="h-3 w-3" />
      </button>
    </span>
  );
}

const SHELL_LANGS = new Set([
  "powershell",
  "ps1",
  "pwsh",
  "bash",
  "sh",
  "shell",
  "zsh",
  "cmd",
  "bat",
]);

function CodeBlock({
  language,
  code,
  lang = "ja",
  permissionLevel = "off",
  defaultLineNumbers = false,
  onSendCommandOutput,
}: {
  language: string;
  code: string;
  lang?: LanguageMode;
  permissionLevel?: PermissionLevel;
  defaultLineNumbers?: boolean;
  onSendCommandOutput?: (formattedOutput: string) => void;
}) {
  const [copied, setCopied] = useState(false);
  const [wrap, setWrap] = useState(false);
  const [showLineNumbers, setShowLineNumbers] = useState(defaultLineNumbers);
  const [collapsed, setCollapsed] = useState(false);
  const [menuOpen, setMenuOpen] = useState(false);
  const menuRef = useRef<HTMLDivElement | null>(null);
  const [running, setRunning] = useState(false);
  const [pendingConfirm, setPendingConfirm] = useState<CommandRisk | null>(null);
  const [execResult, setExecResult] = useState<ShellExecResult | null>(null);
  const [execError, setExecError] = useState<string | null>(null);

  useEffect(() => {
    setShowLineNumbers(defaultLineNumbers);
  }, [defaultLineNumbers]);

  useEffect(() => {
    if (!menuOpen) return;
    const onPointer = (e: PointerEvent) => {
      if (!menuRef.current?.contains(e.target as Node)) setMenuOpen(false);
    };
    // Esc はメニューを閉じるだけ（生成停止などアプリ側の Esc には渡さない）
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.preventDefault();
      setMenuOpen(false);
    };
    window.addEventListener("pointerdown", onPointer, true);
    window.addEventListener("keydown", onKey, true);
    return () => {
      window.removeEventListener("pointerdown", onPointer, true);
      window.removeEventListener("keydown", onKey, true);
    };
  }, [menuOpen]);

  const lines = useMemo(() => code.split("\n"), [code]);
  const lineCount = lines.length;
  const isFoldable = lineCount > 24;
  const effectiveCollapsed = collapsed && pendingConfirm === null;
  const effectiveWrap = wrap || pendingConfirm !== null;
  const visibleLines = effectiveCollapsed ? lines.slice(0, 12) : lines;
  const tokenizedLines = useMemo(
    () => visibleLines.map((line) => tokenizeCodeLine(line, language)),
    [visibleLines, language],
  );
  const langLower = language.toLowerCase();
  const isShell = SHELL_LANGS.has(langLower);
  const canRun = isShell && permissionLevel !== "off" && code.trim().length > 0;
  // Trojan Source / Unicode BiDi 制御文字・ゼロ幅文字・非 ASCII 空白等の視覚偽装を検知
  const hasBidiOrInvisible = useMemo(
    () => hasInvisibleOrSpoofChars(code, isShell),
    [code, isShell],
  );
  const confirmPreview = useMemo(
    () => (pendingConfirm ? formatCommandForApproval(code) : null),
    [pendingConfirm, code],
  );
  const canPreview =
    code.trim().length > 0 &&
    (langLower === "html" ||
      langLower === "htm" ||
      langLower === "svg" ||
      (langLower === "xml" && code.trim().startsWith("<svg")));

  const handleCopy = async () => {
    try {
      await navigator.clipboard.writeText(code);
      setCopied(true);
      setTimeout(() => setCopied(false), 1500);
    } catch {
      // クリップボード権限拒否時は無視
    }
  };

  const runNow = async (approvedByUser: boolean) => {
    setRunning(true);
    setExecError(null);
    setPendingConfirm(null);
    try {
      const res = await tauriApi.executeShellCommand(code, approvedByUser);
      setExecResult(res);
    } catch (err) {
      setExecError(err instanceof Error ? err.message : String(err));
    } finally {
      setRunning(false);
    }
  };

  const handleRunClick = async () => {
    if (running || !canRun) return;
    setExecError(null);
    if (permissionLevel === "allow_all") {
      await runNow(true);
      return;
    }
    if (permissionLevel === "ask") {
      setPendingConfirm("needs_approval");
      return;
    }
    // auto_review: 静的リスク分類を先に確認
    try {
      const risk = await tauriApi.classifyShellCommand(code);
      if (risk === "safe_read_only") {
        await runNow(false);
      } else {
        setPendingConfirm(risk);
      }
    } catch (err) {
      setExecError(err instanceof Error ? err.message : String(err));
    }
  };

  return (
    <div
      // 「…」メニューがはみ出せるよう overflow は切らない。角は先頭と末尾の要素で丸める
      className="code-block my-3 rounded-lg border"
      style={{
        backgroundColor: "var(--code-bg)",
        borderColor: "var(--code-border)",
        color: "var(--text-primary)",
      }}
    >
      <div
        className="flex items-center justify-between rounded-t-lg border-b px-3 py-1.5 text-[11px]"
        style={{
          backgroundColor: "var(--code-header)",
          borderColor: "var(--code-border)",
          color: "var(--text-secondary)",
        }}
      >
        <span className="flex min-w-0 items-center gap-2 font-mono">
          <span style={{ color: "var(--text-primary)" }}>
            {language || "plain"}
          </span>
          {hasBidiOrInvisible && (
            <span
              className="rounded bg-[var(--danger-soft)] px-1.5 py-0.5 font-sans text-[10px] text-[var(--danger)]"
              title={tr(
                lang,
                "不可視文字または Unicode BiDi 制御文字が含まれています。表示と実際の実行内容が異なる可能性があります。",
                "Contains invisible or Unicode BiDi control characters; displayed text may differ from executed content.",
              )}
            >
              {tr(lang, "⚠ 不可視/BiDi文字", "⚠ Invisible/BiDi chars")}
            </span>
          )}
        </span>
        {/* 常に見せるのはコピーだけ。プレビュー・実行・表示の切り替えは「…」にまとめる */}
        <div className="flex items-center gap-0.5">
          <button
            type="button"
            onClick={() => void handleCopy()}
            className="flex items-center gap-1 rounded px-1.5 py-0.5 transition hover:opacity-100"
            style={{ color: "var(--text-secondary)" }}
          >
            {copied ? (
              <>
                <Check className="h-3 w-3 text-[var(--success)]" />
                {tr(lang, "コピーしました", "Copied")}
              </>
            ) : (
              <>
                <Copy className="h-3 w-3" />
                {tr(lang, "コピー", "Copy")}
              </>
            )}
          </button>
          <div ref={menuRef} className="relative">
            <button
              type="button"
              onClick={() => setMenuOpen((v) => !v)}
              className="flex items-center rounded px-1 py-0.5 transition hover:bg-black/10 dark:hover:bg-white/[0.08]"
              style={{ color: "var(--text-secondary)" }}
              aria-haspopup="menu"
              aria-expanded={menuOpen}
              aria-label={tr(lang, "コードの操作", "Code actions")}
              title={tr(lang, "コードの操作", "Code actions")}
            >
              <MoreHorizontal className="h-3.5 w-3.5" />
            </button>
            {menuOpen && (
              <div
                role="menu"
                className="header-more-popover code-more-popover ui-popover"
              >
                {canPreview && (
                  <button
                    type="button"
                    role="menuitem"
                    onClick={() => {
                      setMenuOpen(false);
                      useChatStore.getState().setActiveArtifact({
                        title:
                          langLower === "svg" || langLower === "xml"
                            ? tr(lang, "SVG のプレビュー", "SVG preview")
                            : tr(lang, "HTML のプレビュー", "HTML preview"),
                        language: langLower === "xml" ? "svg" : langLower,
                        code,
                      });
                    }}
                  >
                    <Eye className="h-3.5 w-3.5" />
                    {tr(lang, "プレビュー", "Preview")}
                  </button>
                )}
                {canRun && (
                  <button
                    type="button"
                    role="menuitem"
                    disabled={running}
                    onClick={() => {
                      setMenuOpen(false);
                      void handleRunClick();
                    }}
                    title={tr(
                      lang,
                      "今のコマンド実行権限の設定に従って実行します",
                      "Runs under your current command permission setting",
                    )}
                  >
                    <Play className="h-3.5 w-3.5" />
                    {running ? tr(lang, "実行中…", "Running…") : tr(lang, "実行", "Run")}
                  </button>
                )}
                {isFoldable && (
                  <button
                    type="button"
                    role="menuitem"
                    onClick={() => {
                      setMenuOpen(false);
                      setCollapsed((c) => !c);
                    }}
                  >
                    {collapsed ? (
                      <ChevronDown className="h-3.5 w-3.5" />
                    ) : (
                      <ChevronUp className="h-3.5 w-3.5" />
                    )}
                    {collapsed
                      ? tr(lang, `すべて表示（${lineCount} 行）`, `Show all ${lineCount} lines`)
                      : tr(lang, "折りたたむ", "Collapse")}
                  </button>
                )}
                <button
                  type="button"
                  role="menuitemcheckbox"
                  aria-checked={showLineNumbers}
                  onClick={() => setShowLineNumbers((v) => !v)}
                >
                  <Hash className="h-3.5 w-3.5" />
                  <span className="flex-1">{tr(lang, "行番号", "Line numbers")}</span>
                  {showLineNumbers && <Check className="h-3.5 w-3.5" />}
                </button>
                <button
                  type="button"
                  role="menuitemcheckbox"
                  aria-checked={wrap}
                  onClick={() => setWrap((w) => !w)}
                >
                  <WrapText className="h-3.5 w-3.5" />
                  <span className="flex-1">{tr(lang, "折り返し", "Wrap lines")}</span>
                  {wrap && <Check className="h-3.5 w-3.5" />}
                </button>
              </div>
            )}
          </div>
        </div>
      </div>

      <pre
        className={`!my-0 !rounded-none !border-0 !bg-transparent py-2.5 text-xs leading-[1.6] ${
          effectiveWrap ? "whitespace-pre-wrap break-all" : "overflow-x-auto"
        }`}
      >
        <code className="block min-w-full">
          {tokenizedLines.map((toks, idx) => (
            <div key={idx} className="flex px-3">
              {showLineNumbers && (
                <span
                  className="mr-3.5 inline-block w-7 shrink-0 select-none text-right font-mono text-[10.5px]"
                  style={{ color: "var(--code-gutter)" }}
                >
                  {idx + 1}
                </span>
              )}
              <span className="flex-1">
                {toks.length === 0 ? (
                  "\n"
                ) : (
                  toks.map((t, ti) =>
                    t.kind === "plain" ? (
                      <span key={ti}>{t.text}</span>
                    ) : (
                      <span key={ti} className={`syn-${t.kind}`}>
                        {t.text}
                      </span>
                    ),
                  )
                )}
              </span>
            </div>
          ))}
        </code>
      </pre>

      {effectiveCollapsed && isFoldable && (
        <button
          type="button"
          onClick={() => setCollapsed(false)}
          className="flex w-full items-center justify-center gap-1 border-t py-1.5 text-[11px] font-medium transition hover:opacity-90"
          style={{
            backgroundColor: "var(--code-header)",
            borderColor: "var(--code-border)",
            color: "var(--text-secondary)",
          }}
        >
          <ChevronDown className="h-3 w-3" />
          {tr(
            lang,
            `残り ${lineCount - 12} 行を展開`,
            `Expand ${lineCount - 12} more lines`,
          )}
        </button>
      )}

      {pendingConfirm && confirmPreview && (
        <div
          className={`space-y-2 border-t px-3.5 py-2.5 text-xs ${
            pendingConfirm === "high_risk"
              ? "border-[var(--danger-border)] bg-[var(--danger-soft)] text-[var(--danger)]"
              : "border-[var(--warning-border)] bg-[var(--warning-soft)] text-[var(--warning)]"
          }`}
        >
          <div className="flex flex-wrap items-center justify-between gap-2">
            <span className="flex flex-wrap items-center gap-1.5">
              <ShieldAlert className="h-3.5 w-3.5 shrink-0" />
              {pendingConfirm === "high_risk"
                ? tr(
                    lang,
                    "自動レビュー警告: 破壊的操作または高リスクコマンドです。本当に実行しますか？",
                    "AutoReview warning: destructive or high-risk command. Execute anyway?",
                  )
                : tr(
                    lang,
                    "このコマンドの実行を承認しますか？（全文折り返し表示）",
                    "Approve executing this command? (full wrapped view)",
                  )}
              {confirmPreview.hasHiddenChars && (
                <span className="rounded bg-[var(--danger-soft)] px-1.5 py-0.5 text-[10px] text-[var(--danger)]">
                  {tr(
                    lang,
                    "⚠ 不可視文字を可視化済み",
                    "⚠ Invisible chars revealed",
                  )}
                </span>
              )}
            </span>
            <div className="flex items-center gap-1.5">
              <button
                type="button"
                onClick={() => setPendingConfirm(null)}
                className="rounded-md border px-2.5 py-1 text-[11px] transition"
                style={{
                  borderColor: "var(--border-strong)",
                  color: "var(--text-secondary)",
                }}
              >
                {tr(lang, "キャンセル", "Cancel")}
              </button>
              <button
                type="button"
                onClick={() => void runNow(true)}
                className="rounded-md px-2.5 py-1 text-[11px] font-medium transition"
                style={
                  pendingConfirm === "high_risk"
                    ? { backgroundColor: "var(--danger)", color: "#ffffff" }
                    : {
                        backgroundColor: "var(--accent)",
                        color: "var(--accent-fg)",
                      }
                }
              >
                {tr(lang, "承認して実行", "Approve & run")}
              </button>
            </div>
          </div>
          <pre
            className="max-h-56 overflow-auto whitespace-pre-wrap break-all rounded border px-2.5 py-1.5 font-mono text-[11px]"
            style={{
              backgroundColor: "var(--bg-base)",
              borderColor: "var(--border-subtle)",
              color: "var(--text-primary)",
            }}
          >
            {confirmPreview.display}
          </pre>
        </div>
      )}

      {execError && (
        <div className="border-t border-[var(--danger-border)] bg-[var(--danger-soft)] px-3.5 py-2 text-xs text-[var(--danger)]">
          {execError}
        </div>
      )}

      {execResult && (
        <div
          className="border-t px-3.5 py-2 font-mono text-[11px]"
          style={{
            borderColor: "var(--code-border)",
            backgroundColor: "var(--bg-statusbar)",
          }}
        >
          <div
            className="mb-1 flex items-center justify-between"
            style={{ color: "var(--text-secondary)" }}
          >
            <span>
              {tr(lang, "終了コード", "Exit code")}: {execResult.exitCode}
              {execResult.timedOut ? tr(lang, "（タイムアウト）", " (timed out)") : ""}
            </span>
            <div className="flex items-center gap-2">
              {onSendCommandOutput && (
                <button
                  type="button"
                  onClick={() => {
                    const parts = [
                      `${tr(lang, "実行コマンド", "Executed command")}:\n\`\`\`${language || "shell"}\n${execResult.command}\n\`\`\``,
                      `${tr(lang, "終了コード", "Exit code")}: ${execResult.exitCode}${execResult.timedOut ? " (timeout)" : ""}`,
                      execResult.stdout.trim()
                        ? `stdout:\n\`\`\`text\n${execResult.stdout.trim()}\n\`\`\``
                        : null,
                      execResult.stderr.trim()
                        ? `stderr:\n\`\`\`text\n${execResult.stderr.trim()}\n\`\`\``
                        : null,
                    ].filter(Boolean);
                    onSendCommandOutput(parts.join("\n\n"));
                  }}
                  className="flex items-center gap-1 rounded px-2 py-0.5 text-[10px] font-medium transition"
                  style={{
                    backgroundColor: "var(--accent-soft)",
                    color: "var(--text-primary)",
                  }}
                >
                  <Send className="h-2.5 w-2.5" />
                  {tr(lang, "結果を AI へ送信", "Send output to AI")}
                </button>
              )}
              <button
                type="button"
                onClick={() => setExecResult(null)}
                className="text-[10px] hover:opacity-100"
              >
                {tr(lang, "閉じる", "Close")}
              </button>
            </div>
          </div>
          {execResult.stdout && (
            <pre
              className="!my-0 max-h-48 overflow-auto whitespace-pre-wrap"
              style={{ color: "var(--text-primary)" }}
            >
              {execResult.stdout}
            </pre>
          )}
          {execResult.stderr && (
            <pre
              className="!my-1 max-h-36 overflow-auto whitespace-pre-wrap"
              style={{ color: "var(--activity-error)" }}
            >
              {execResult.stderr}
            </pre>
          )}
        </div>
      )}
    </div>
  );
}

// Argument keys used by the agent & MCP tools (src-tauri/src/tools): path, subdir, query, command, focus, url.
const TOOL_SUMMARY_KEYS = ["path", "subdir", "query", "command", "focus", "url"] as const;

/** One-line summary shown after the tool name, e.g. `"setApiUrl"` or `src/lib/endpoint.ts`. */
function toolCallSummary(tc: ToolCallRecord): string {
  if (tc.filePath) return formatCommandForApproval(tc.filePath).display;
  let args: unknown = null;
  try {
    args = JSON.parse(tc.arguments);
  } catch {
    // Not JSON: fall back to the raw argument text below.
  }
  if (args && typeof args === "object") {
    const record = args as Record<string, unknown>;
    for (const key of TOOL_SUMMARY_KEYS) {
      const value = record[key];
      if (typeof value === "string" && value.trim()) {
        const text = formatCommandForApproval(value.trim().replace(/\s+/g, " ")).display;
        return key === "query" ? `"${text}"` : text;
      }
    }
    if (Array.isArray(record.steps) && record.steps.length > 0) {
      const first = record.steps[0] as Record<string, unknown> | null;
      if (first && typeof first.title === "string" && first.title.trim()) {
        return formatCommandForApproval(first.title.trim().replace(/\s+/g, " ")).display;
      }
    }
  }
  const raw = tc.arguments.trim().replace(/\s+/g, " ");
  return raw === "{}" ? "" : formatCommandForApproval(raw).display;
}

/** Target file from a unified diff header (`+++ b/<path>`), used when the record has no filePath. */
function diffTargetPath(diff: string): string | null {
  const match = /^\+\+\+ b\/(.+)$/m.exec(diff);
  return match ? match[1].replace(/\s+\(.*\)$/, "").trim() : null;
}

function extractText(children: ReactNode): string {
  if (typeof children === "string") return children;
  if (Array.isArray(children)) return children.map(extractText).join("");
  return "";
}

function MessageBubbleInner({
  message,
  isLight,
  permissionLevel = "off",
  isStreaming = false,
  canRegenerate = false,
  onRegenerate,
  onEditResend,
  onDelete,
  onFork,
  onSwitchBranch,
  onSendCommandOutput,
}: MessageBubbleProps) {
  // メッセージ下のアイコンボタンの色（ユーザー側・回答側で共通）
  const iconBtnTone = isLight
    ? "text-zinc-500 hover:bg-black/[0.05] hover:text-zinc-900"
    : "text-zinc-400 hover:bg-white/[0.07] hover:text-zinc-100";
  const [copied, setCopied] = useState(false);
  const [editing, setEditing] = useState(false);
  const [speaking, setSpeaking] = useState(false);
  const [draft, setDraft] = useState(message.content);
  const [toolsOpen, setToolsOpen] = useState(
    isStreaming || (message.toolCalls ?? []).some((t) => Boolean(t.diff)),
  );
  const [ragOpen, setRagOpen] = useState(false);
  const [thinkOpen, setThinkOpen] = useState(isStreaming);
  const [thinkLiveMs, setThinkLiveMs] = useState<number | null>(null);
  const [revertingId, setRevertingId] = useState<string | null>(null);
  const [openToolDetails, setOpenToolDetails] = useState<Record<number, boolean>>({});
  const uiPrefs = useChatStore((s) => s.config?.ui);
  const revertFileCheckpoint = useChatStore((s) => s.revertFileCheckpoint);
  const lang = resolveLanguage(uiPrefs?.language);
  const isUser = message.role === "user";

  const parsed = useMemo(
    () => splitThinkBlocks(message.content, message.reasoning),
    [message.content, message.reasoning],
  );

  // Right-click "Copy as Markdown": the user's text as typed, or the answer without thinking.
  const rootRef = useRef<HTMLDivElement>(null);
  const markdownSource = isUser ? message.content : parsed.content;
  useEffect(() => {
    if (rootRef.current) setMessageMarkdown(rootRef.current, markdownSource);
  });

  useEffect(() => {
    if (!(isStreaming && parsed.isThinkingOpen)) {
      return;
    }
    const started = Date.now();
    setThinkLiveMs(0);
    const id = window.setInterval(() => {
      setThinkLiveMs(Date.now() - started);
    }, 200);
    return () => window.clearInterval(id);
  }, [isStreaming, parsed.isThinkingOpen]);

  const effectiveThinkingMs =
    message.metrics?.thinkingMs ?? (isStreaming ? thinkLiveMs : null);
  const thinkingDurationLabel =
    typeof effectiveThinkingMs === "number" && effectiveThinkingMs >= 0
      ? effectiveThinkingMs < 1000 && !isStreaming
        ? tr(lang, "一瞬", "a moment")
        : `${(effectiveThinkingMs / 1000).toFixed(1)}${tr(lang, " 秒", "s")}`
      : null;

  useEffect(() => {
    if (isStreaming && parsed.isThinkingOpen) {
      setThinkOpen(true);
    } else if (!isStreaming && uiPrefs?.autoCollapseThink !== false) {
      setThinkOpen(false);
    }
  }, [isStreaming, parsed.isThinkingOpen, uiPrefs?.autoCollapseThink]);

  useEffect(() => {
    const hasDiff = (message.toolCalls ?? []).some((t) => Boolean(t.diff));
    if (!isStreaming && !hasDiff) {
      setToolsOpen(false);
    } else if (hasDiff) {
      setToolsOpen(true);
    }
  }, [isStreaming, message.toolCalls]);

  useEffect(() => {
    return () => {
      if (speaking && typeof window !== "undefined" && "speechSynthesis" in window) {
        window.speechSynthesis.cancel();
      }
    };
  }, [speaking]);

  const toggleSpeak = (textToSpeak: string) => {
    if (typeof window === "undefined" || !("speechSynthesis" in window)) return;
    if (speaking) {
      window.speechSynthesis.cancel();
      setSpeaking(false);
      return;
    }
    const clean = textToSpeak
      .replace(/```[\s\S]*?```/g, tr(lang, " コードブロック ", " code block "))
      .trim();
    if (!clean) return;
    window.speechSynthesis.cancel();
    const utterance = new SpeechSynthesisUtterance(clean);
    utterance.lang = lang === "en" ? "en-US" : "ja-JP";
    utterance.onend = () => setSpeaking(false);
    utterance.onerror = () => setSpeaking(false);
    setSpeaking(true);
    window.speechSynthesis.speak(utterance);
  };

  const handleCopy = async () => {
    try {
      await navigator.clipboard.writeText(message.content);
      setCopied(true);
      setTimeout(() => setCopied(false), 1500);
    } catch {
      // クリップボード権限拒否時は無視
    }
  };

  const handleSubmitEdit = () => {
    const trimmed = draft.trim();
    if (!trimmed || !onEditResend) return;
    setEditing(false);
    onEditResend(message.id, trimmed);
  };

  if (isUser) {
    return (
      <div ref={rootRef} className="group flex flex-col items-end">
        {editing ? (
          <div
            className="w-full max-w-[85%] rounded-lg border border-[var(--border-strong)] bg-[var(--bg-elevated)] p-3"
          >
            <textarea
              value={draft}
              onChange={(e) => setDraft(e.target.value)}
              rows={3}
              autoFocus
              className="w-full resize-y rounded-md border border-[var(--border-subtle)] bg-[var(--bg-input)] p-2.5 text-sm text-[var(--text-primary)] outline-none focus:border-[var(--border-strong)]"
            />
            <div className="mt-2 flex justify-end gap-2">
              <button
                type="button"
                onClick={() => {
                  setEditing(false);
                  setDraft(message.content);
                }}
                className={`rounded-md border px-3 py-1 text-xs transition-colors duration-75 ${
                  isLight
                    ? "border-black/10 text-zinc-700 hover:bg-zinc-100"
                    : "border-white/10 text-zinc-300 hover:bg-white/[0.06]"
                }`}
              >
                {tr(lang, "キャンセル", "Cancel")}
              </button>
                <button
                  type="button"
                  onClick={handleSubmitEdit}
                  className="rounded-md px-3 py-1 text-xs font-medium transition-opacity duration-75 hover:opacity-90"
                  style={{
                    backgroundColor: "var(--accent)",
                    color: "var(--accent-fg)",
                  }}
                >
                  {tr(lang, "送信", "Send")}
                </button>
            </div>
          </div>
        ) : (
          <>
            {message.images && message.images.length > 0 && (
              <div className="mb-1.5 flex flex-wrap justify-end gap-1.5">
                {message.images.map((img, i, all) => (
                  <button
                    key={`${img.name}-${i}`}
                    type="button"
                    onClick={() =>
                      openImageLightbox(
                        all.map((it) => ({ src: it.dataUrl, alt: it.name })),
                        i,
                      )
                    }
                    className="zoomable-thumb block rounded-lg"
                    aria-label={tr(lang, `${img.name} を拡大表示`, `View ${img.name}`)}
                  >
                    <img
                      src={img.dataUrl}
                      alt={img.name}
                      className="max-h-44 max-w-[220px] rounded-lg border border-white/10 object-cover"
                    />
                  </button>
                ))}
              </div>
            )}
            {message.content && (
              <div
                className="user-message-bubble whitespace-pre-wrap break-words px-4 py-2.5 leading-relaxed"
                style={{
                  backgroundColor: "var(--user-bubble)",
                  color: "var(--text-primary)",
                }}
              >
                {message.content}
              </div>
            )}
            {/* 回答側と同じアイコンボタンにそろえる（名前はツールチップと読み上げ用ラベルで伝える） */}
            {!isStreaming && (
              <div className="mt-1 flex items-center gap-0.5 opacity-0 transition group-hover:opacity-100 group-focus-within:opacity-100">
                <BranchNav
                  message={message}
                  disabled={isStreaming}
                  isLight={isLight}
                  lang={lang}
                  onSwitchBranch={onSwitchBranch}
                />
                <button
                  type="button"
                  onClick={() => void handleCopy()}
                  className={`flex h-7 w-7 items-center justify-center rounded-lg transition-colors duration-100 ${iconBtnTone}`}
                  title={copied ? tr(lang, "コピーしました", "Copied") : tr(lang, "コピー", "Copy")}
                  aria-label={tr(lang, "メッセージをコピー", "Copy message")}
                >
                  {copied ? (
                    <Check className="h-3.5 w-3.5 text-[var(--success)]" />
                  ) : (
                    <Copy className="h-3.5 w-3.5" />
                  )}
                </button>
                {onEditResend && (
                  <button
                    type="button"
                    onClick={() => {
                      setDraft(message.content);
                      setEditing(true);
                    }}
                    className={`flex h-7 w-7 items-center justify-center rounded-lg transition-colors duration-100 ${iconBtnTone}`}
                    title={tr(lang, "編集", "Edit")}
                    aria-label={tr(lang, "メッセージを編集", "Edit message")}
                  >
                    <Pencil className="h-3.5 w-3.5" />
                  </button>
                )}
                {onDelete && (
                  <ConfirmButton
                    onConfirm={() => onDelete(message.id)}
                    className={`flex h-7 w-7 items-center justify-center rounded-lg transition-colors duration-100 ${iconBtnTone} hover:!text-[var(--danger)]`}
                    armedClassName="flex h-7 items-center gap-1 rounded-lg bg-[var(--danger-soft)] px-2 text-[11.5px] font-medium"
                    armedStyle={{ color: "var(--status-error)" }}
                    title={tr(lang, "削除", "Delete")}
                    aria-label={tr(lang, "メッセージを削除", "Delete message")}
                    confirmTitle={tr(
                      lang,
                      "もう一度押すと、このメッセージと以降の回答を削除します",
                      "Click again to delete this message and the replies after it",
                    )}
                    confirmLabel={
                      <>
                        <Trash2 className="h-3.5 w-3.5" />
                        {tr(lang, "削除する", "Delete")}
                      </>
                    }
                  >
                    <Trash2 className="h-3.5 w-3.5" />
                  </ConfirmButton>
                )}
              </div>
            )}
          </>
        )}
      </div>
    );
  }

  const metricsText = formatMetrics(message.metrics);
  // 普段は速度だけ。TTFT・トークン数・KV キャッシュ率などはツールチップに入れる
  const metricsShort =
    message.metrics?.tokensPerSecond != null && message.metrics.tokensPerSecond > 0
      ? `${message.metrics.tokensPerSecond.toFixed(1)} tok/s`
      : message.metrics
        ? `${(message.metrics.durationMs / 1000).toFixed(1)}s`
        : "";
  const onlyThinking =
    !message.taskProgress &&
    (message.toolCalls ?? []).length === 0 &&
    (message.ragSources ?? []).length === 0;
  const ragSources = message.ragSources ?? [];
  const toolCalls = message.toolCalls ?? [];

  // フラットなリーディングカラム＋1行モノスペースアコーディオン
  return (
    <div ref={rootRef} className="assistant-message group flex flex-col">
      {/* 自動振り分けの結果は 1 行の補足だけ。判定時間や調整内容はツールチップに入れる */}
      {message.routeDecision && (
        <div
          className="mb-1.5 text-[11px]"
          style={{ color: "var(--text-muted)" }}
          title={[
            message.routeDecision.route === "fallback" && message.routeDecision.fallbackReason
              ? message.routeDecision.fallbackReason
              : `${message.routeDecision.latencyMs}ms`,
            ...message.routeDecision.appliedOverrides,
          ].join(" · ")}
        >
          {message.routeDecision.route === "fallback"
            ? tr(lang, "自動振り分けできなかったため、主力モデルで回答しました", "Couldn't route automatically, so the main model answered")
            : tr(
                lang,
                `自動振り分け: ${message.routeDecision.route}`,
                `Routed to ${message.routeDecision.route}`,
              )}
        </div>
      )}

      {(message.taskProgress || toolCalls.length > 0 || ragSources.length > 0 || parsed.reasoning) && (
        <section
          className={`assistant-activity-card${onlyThinking ? " is-plain" : ""}`}
          aria-label={tr(lang, "アクティビティ", "Activity")}
        >
          {/* 考えただけの回答は見出しも枠も付けず、「〇秒考えました」の 1 行にする */}
          {!onlyThinking && (
          <div className="assistant-activity-heading">
            <span className="flex items-center gap-2">
              <Activity className="h-3.5 w-3.5" />
              {tr(lang, "アクティビティ", "Activity")}
            </span>
            {/* 終わったことはツールや作業の行で分かるので、「完了」は出さない */}
            {isStreaming && (
              <span className="assistant-activity-state">
                {tr(lang, "実行中", "In progress")}
              </span>
            )}
          </div>
          )}

      {message.taskProgress && (
        <TaskProgressCard
          progress={message.taskProgress}
          isStreaming={isStreaming}
        />
      )}

      {toolCalls.length > 0 && (
        <div className="assistant-activity-group text-xs">
          <button
            type="button"
            onClick={() => setToolsOpen((v) => !v)}
            className="assistant-activity-toggle inline-flex w-full items-center gap-1.5 rounded-lg px-2 py-1 text-[12px] transition-colors duration-100"
            style={{ color: "var(--text-secondary)" }}
            aria-expanded={toolsOpen}
          >
            {toolsOpen ? (
              <ChevronDown
                className="h-3.5 w-3.5 shrink-0"
                style={{ color: "var(--text-muted)" }}
              />
            ) : (
              <ChevronRight
                className="h-3.5 w-3.5 shrink-0"
                style={{ color: "var(--text-muted)" }}
              />
            )}
            <span>{tr(lang, "ツール実行", "Tool calls")}</span>
            <span style={{ color: "var(--text-muted)" }}>
              ({toolCalls.length})
            </span>
          </button>
          <div className="accordion-grid" data-open={toolsOpen}>
            <div className="accordion-inner">
              <ul className="assistant-tool-call-list">
                {toolCalls.map((tc, idx) => {
                  const detailOpen = openToolDetails[idx] === true;
                  const hasDetail = Boolean(tc.result);
                  return (
                    <li key={`${tc.name}-${idx}`} className="assistant-tool-call">
                      <button
                        type="button"
                        className="assistant-tool-call-row"
                        onClick={() =>
                          hasDetail &&
                          setOpenToolDetails((prev) => ({ ...prev, [idx]: !prev[idx] }))
                        }
                        aria-expanded={hasDetail ? detailOpen : undefined}
                        disabled={!hasDetail}
                        title={formatCommandForApproval(tc.arguments || tc.name).display}
                      >
                        <span
                          className={`assistant-tool-call-mark ${tc.ok ? "is-ok" : "is-error"}`}
                          aria-label={tc.ok ? "ok" : "error"}
                        >
                          {tc.ok ? "✓" : "✗"}
                        </span>
                        <span className="assistant-tool-call-name">{tc.name}</span>
                        <span className="assistant-tool-call-summary">
                          {toolCallSummary(tc)}
                        </span>
                      </button>
                      {hasDetail && detailOpen && (
                        <pre className="activity-tool-result">{tc.result}</pre>
                      )}
                    </li>
                  );
                })}
              </ul>
            </div>
          </div>
        </div>
      )}

      {ragSources.length > 0 && (
        <div className="assistant-activity-group text-xs">
          <button
            type="button"
            onClick={() => setRagOpen((v) => !v)}
            className="assistant-activity-toggle flex items-center gap-1.5 rounded-lg px-2 py-1 text-[12px] transition-colors duration-100"
            style={{ color: "var(--text-secondary)" }}
            aria-expanded={ragOpen}
          >
            {ragOpen ? (
              <ChevronDown
                className="h-3.5 w-3.5 shrink-0"
                style={{ color: "var(--text-muted)" }}
              />
            ) : (
              <ChevronRight
                className="h-3.5 w-3.5 shrink-0"
                style={{ color: "var(--text-muted)" }}
              />
            )}
            <BookOpen
              className="h-3 w-3 shrink-0"
              style={{ color: "var(--text-muted)" }}
            />
            <span>
              {tr(lang, "参照ドキュメント", "Referenced documents")} (
              {ragSources.length})
            </span>
          </button>
          <div className="accordion-grid" data-open={ragOpen}>
            <div className="accordion-inner">
              <div
                className="assistant-activity-detail ml-1.5 mt-1.5 space-y-2 border-l pl-3.5 py-1"
                style={{ borderColor: "var(--border-strong)" }}
              >
                {ragSources.map((src) => (
                  <div
                    key={`${src.docPath}#${src.chunkIndex}`}
                    className="text-[11px]"
                  >
                    <div className="flex justify-between font-mono">
                      <span
                        className="truncate font-medium"
                        style={{ color: "var(--text-primary)" }}
                      >
                        {src.docName} #{src.chunkIndex}
                      </span>
                      <span style={{ color: "var(--text-muted)" }}>
                        {src.score.toFixed(2)}
                      </span>
                    </div>
                    <p
                      className="mt-0.5 line-clamp-2"
                      style={{ color: "var(--text-muted)" }}
                    >
                      {src.snippet}
                    </p>
                  </div>
                ))}
              </div>
            </div>
          </div>
        </div>
      )}

      {parsed.reasoning && (
        <div className="assistant-activity-group text-xs">
          <button
            type="button"
            onClick={() => setThinkOpen((v) => !v)}
            className="assistant-activity-toggle inline-flex w-full items-center gap-1.5 rounded-lg px-2 py-1 text-[12px] font-medium transition-colors duration-100"
            style={{ color: "var(--text-secondary)" }}
            aria-expanded={thinkOpen}
          >
            {thinkOpen ? (
              <ChevronDown
                className="h-3.5 w-3.5 shrink-0"
                style={{ color: "var(--text-muted)" }}
              />
            ) : (
              <ChevronRight
                className="h-3.5 w-3.5 shrink-0"
                style={{ color: "var(--text-muted)" }}
              />
            )}
            <Brain
              className="h-3 w-3 shrink-0"
              style={{ color: "var(--text-muted)" }}
            />
            <span>
              {isStreaming && parsed.isThinkingOpen
                ? tr(lang, "思考中…", "Thinking…")
                : thinkingDurationLabel
                  ? tr(
                      lang,
                      `${thinkingDurationLabel}考えました`,
                      `Thought for ${thinkingDurationLabel}`,
                    )
                  : tr(lang, "思考プロセス", "Thinking")}
            </span>
            {isStreaming && parsed.isThinkingOpen && thinkingDurationLabel && (
              <span
                className="text-[10.5px] tabular-nums"
                style={{ color: "var(--text-muted)" }}
              >
                {thinkingDurationLabel}
              </span>
            )}
          </button>
          <div className="accordion-grid" data-open={thinkOpen}>
            <div className="accordion-inner">
              <div
                className="assistant-thinking-content ml-1.5 mt-2 whitespace-pre-wrap break-words border-l pl-4 py-1 text-[12.5px] leading-relaxed"
                style={{
                  borderColor: "var(--border-strong)",
                  color: "var(--text-secondary)",
                }}
              >
                {parsed.reasoning}
              </div>
            </div>
          </div>
        </div>
      )}
        </section>
      )}

      {toolCalls.some((tc) => Boolean(tc.diff)) && (
        <div className="activity-file-diffs">
          {toolCalls.map((tc, idx) => {
            if (!tc.diff) return null;
            const path = tc.filePath || diffTargetPath(tc.diff) || tc.name;
            return (
              <section
                key={`diff-${tc.id || idx}`}
                className="activity-file-diff"
                aria-label={tr(lang, `${path} の変更`, `Changes to ${path}`)}
              >
                <div className="activity-file-diff-head">
                  <span className="activity-file-diff-path" title={path}>
                    {path}
                  </span>
                  {tc.checkpointId &&
                    (tc.reverted ? (
                      <span className="activity-file-diff-action is-done">
                        {tr(lang, "復元済み", "Reverted")}
                      </span>
                    ) : (
                      <button
                        type="button"
                        className="activity-file-diff-action"
                        disabled={isStreaming || revertingId === tc.checkpointId}
                        onClick={() => {
                          const cid = tc.checkpointId;
                          if (!cid) return;
                          setRevertingId(cid);
                          void revertFileCheckpoint(cid).finally(() =>
                            setRevertingId(null),
                          );
                        }}
                        title={tr(
                          lang,
                          "このファイル変更を直前の状態へ戻す",
                          "Revert this file edit back to pre-write checkpoint",
                        )}
                      >
                        {revertingId === tc.checkpointId
                          ? tr(lang, "復元中…", "Reverting…")
                          : tr(lang, "元に戻す", "Revert")}
                      </button>
                    ))}
                </div>
                <div className="activity-diff">
                  {tc.diff
                    .split("\n")
                    .filter((line) => !line.startsWith("--- ") && !line.startsWith("+++ "))
                    .map((line, li) => {
                      const kind =
                        line.startsWith("@@")
                          ? "activity-diff-hunk"
                          : line.startsWith("+")
                            ? "activity-diff-add"
                            : line.startsWith("-")
                              ? "activity-diff-delete"
                              : "activity-diff-context";
                      return (
                        <div key={li} className={kind}>
                          {line || " "}
                        </div>
                      );
                    })}
                </div>
              </section>
            );
          })}
        </div>
      )}

      <div className="assistant-message-content markdown-body break-words leading-7">
        {parsed.content ? (
          <ReactMarkdown
            remarkPlugins={[remarkGfm]}
            rehypePlugins={[rehypeSanitize]}
            components={{
              code({ className, children, ...rest }) {
                const match = /language-([\w-]+)/.exec(className || "");
                const raw = extractText(children).replace(/\n$/, "");
                const isBlock = Boolean(match) || raw.includes("\n");
                if (isBlock) {
                  return (
                    <CodeBlock
                      language={match?.[1] ?? ""}
                      code={raw}
                      lang={lang}
                      permissionLevel={permissionLevel}
                      defaultLineNumbers={
                        uiPrefs?.showCodeLineNumbers ?? false
                      }
                      onSendCommandOutput={onSendCommandOutput}
                    />
                  );
                }
                return (
                  <code className={className} {...rest}>
                    {children}
                  </code>
                );
              },
              pre({ children }) {
                return <>{children}</>;
              },
              a({ href, children }) {
                const safeHref = sanitizeMarkdownLinkHref(href);
                if (!safeHref) {
                  return <span className="text-zinc-400">{children}</span>;
                }
                return (
                  <a
                    href={safeHref}
                    rel="noopener noreferrer"
                    onClick={(e) => {
                      // Tauri WebView ウィンドウ自体の遷移を防ぎ、Rust 側の厳格検証 (`http`/`https` 限定) 経由で OS 既定ブラウザを開く
                      e.preventDefault();
                      void tauriApi.openExternalUrl(safeHref).catch(() => {
                        void navigator.clipboard?.writeText(safeHref).catch(() => {});
                      });
                    }}
                    title={tr(
                      lang,
                      `外部ブラウザで開く: ${safeHref}`,
                      `Open in browser: ${safeHref}`,
                    )}
                    className="cursor-pointer underline decoration-sky-400/60 underline-offset-2 hover:text-sky-300"
                  >
                    {children}
                  </a>
                );
              },
              img({ src, alt }) {
                // 外部画像タグによる会話内容のクエリ流出 (![x](https://attacker/leak?...)) を React 層でも遮断
                if (!isAllowedMarkdownImageSrc(src)) {
                  return (
                    <span className="inline-block rounded border border-white/10 bg-white/[0.04] px-2 py-0.5 font-mono text-[11px] text-zinc-400">
                      {tr(
                        lang,
                        `[外部画像をブロック: ${alt || "image"}]`,
                        `[External image blocked: ${alt || "image"}]`,
                      )}
                    </span>
                  );
                }
                return (
                  <button
                    type="button"
                    onClick={() => {
                      if (typeof src === "string") {
                        openImageLightbox([{ src, alt: alt || "image" }]);
                      }
                    }}
                    className="zoomable-thumb my-2 inline-block max-w-full rounded-xl align-middle"
                    aria-label={tr(
                      lang,
                      `${alt || "画像"} を拡大表示`,
                      `View ${alt || "image"}`,
                    )}
                  >
                    <img
                      src={src}
                      alt={alt ?? "image"}
                      className="max-h-80 rounded-xl border border-white/10"
                    />
                  </button>
                );
              },
            }}
          >
            {parsed.content}
          </ReactMarkdown>
        ) : isStreaming ? (
          <span
            className="streaming-caret"
            aria-label={tr(lang, "生成中", "Streaming")}
          />
        ) : null}
      </div>

      {!isStreaming &&
        (message.content || metricsText || message.siblingCount > 1) && (
          <div
            className={`mt-2 flex flex-wrap items-center justify-between gap-2 transition-opacity duration-150 ${
              canRegenerate
                ? "opacity-75 hover:opacity-100"
                : "opacity-0 group-hover:opacity-100 focus-within:opacity-100"
            }`}
          >
            <div className="flex items-center gap-0.5">
              <BranchNav
                message={message}
                disabled={isStreaming}
                isLight={isLight}
                lang={lang}
                onSwitchBranch={onSwitchBranch}
              />

              {message.content && (
                <button
                  type="button"
                  onClick={() => void handleCopy()}
                  className={`flex h-7 w-7 items-center justify-center rounded-lg transition-colors duration-100 ${
                    isLight
                      ? "text-zinc-500 hover:bg-black/[0.05] hover:text-zinc-900"
                      : "text-zinc-400 hover:bg-white/[0.07] hover:text-zinc-100"
                  }`}
                  title={
                    copied
                      ? tr(lang, "コピーしました", "Copied")
                      : tr(lang, "回答をコピー", "Copy response")
                  }
                  aria-label={tr(lang, "回答をコピー", "Copy response")}
                >
                  {copied ? (
                    <Check className="h-3.5 w-3.5 text-[var(--success)]" />
                  ) : (
                    <Copy className="h-3.5 w-3.5" />
                  )}
                </button>
              )}

              {parsed.content && (
                <button
                  type="button"
                  onClick={() => toggleSpeak(parsed.content)}
                  className={`flex h-7 w-7 items-center justify-center rounded-lg transition-colors duration-100 ${
                    speaking
                      ? "bg-sky-500/15 text-sky-400"
                      : isLight
                        ? "text-zinc-500 hover:bg-black/[0.05] hover:text-zinc-900"
                        : "text-zinc-400 hover:bg-white/[0.07] hover:text-zinc-100"
                  }`}
                  title={
                    speaking
                      ? tr(lang, "読み上げを停止", "Stop reading aloud")
                      : tr(
                          lang,
                          "音声で読み上げ (Web Speech TTS)",
                          "Read aloud (Web Speech API)",
                        )
                  }
                  aria-label={tr(lang, "読み上げ", "Read aloud")}
                >
                  {speaking ? (
                    <VolumeX className="h-3.5 w-3.5" />
                  ) : (
                    <Volume2 className="h-3.5 w-3.5" />
                  )}
                </button>
              )}

              {canRegenerate && onRegenerate && (
                <button
                  type="button"
                  onClick={onRegenerate}
                  className={`flex h-7 w-7 items-center justify-center rounded-lg transition-colors duration-100 ${
                    isLight
                      ? "text-zinc-500 hover:bg-black/[0.05] hover:text-zinc-900"
                      : "text-zinc-400 hover:bg-white/[0.07] hover:text-zinc-100"
                  }`}
                  title={tr(
                    lang,
                    "再生成（前の回答は 1/2 の切り替えで見られます）",
                    "Regenerate (the previous reply stays available)",
                  )}
                  aria-label={tr(lang, "再生成", "Regenerate")}
                >
                  <RotateCcw className="h-3.5 w-3.5" />
                </button>
              )}

              {onFork && (
                <button
                  type="button"
                  onClick={() => onFork(message.id)}
                  className={`flex h-7 w-7 items-center justify-center rounded-lg transition-colors duration-100 ${
                    isLight
                      ? "text-zinc-500 hover:bg-black/[0.05] hover:text-zinc-900"
                      : "text-zinc-400 hover:bg-white/[0.07] hover:text-zinc-100"
                  }`}
                  title={tr(
                    lang,
                    "ここまでの会話を新しいチャットとして複製",
                    "Fork conversation up to this message into a new chat",
                  )}
                  aria-label={tr(lang, "ここから新しいチャットに分ける", "Fork into a new chat")}
                >
                  <GitFork className="h-3.5 w-3.5" />
                </button>
              )}

              {onDelete && (
                <ConfirmButton
                  onConfirm={() => onDelete(message.id)}
                  className={`flex h-7 w-7 items-center justify-center rounded-lg transition-colors duration-100 ${
                    isLight
                      ? "text-zinc-500 hover:bg-[var(--danger-soft)] hover:text-[var(--danger)]"
                      : "text-zinc-400 hover:bg-[var(--danger-soft)] hover:text-[var(--danger)]"
                  }`}
                  armedClassName="flex h-7 items-center gap-1 rounded-lg bg-[var(--danger-soft)] px-2 text-[11.5px] font-medium"
                  armedStyle={{ color: "var(--status-error)" }}
                  title={tr(lang, "この回答を削除", "Delete this response")}
                  aria-label={tr(lang, "この回答を削除", "Delete this response")}
                  confirmTitle={tr(
                    lang,
                    "もう一度押すと、この回答を削除します",
                    "Click again to delete this response",
                  )}
                  confirmLabel={
                    <>
                      <Trash2 className="h-3.5 w-3.5" />
                      {tr(lang, "削除する", "Delete")}
                    </>
                  }
                >
                  <Trash2 className="h-3.5 w-3.5" />
                </ConfirmButton>
              )}
            </div>

            {metricsText && (
              <span
                className="assistant-message-metrics flex items-center gap-1 text-[10.5px] tabular-nums"
                title={metricsText}
                aria-label={metricsText}
              >
                <Gauge className="h-3 w-3 opacity-70" aria-hidden="true" />
                {metricsShort}
              </span>
            )}
          </div>
        )}
    </div>
  );
}

export const MessageBubble = memo(MessageBubbleInner);
