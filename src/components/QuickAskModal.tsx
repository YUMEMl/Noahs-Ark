import { ArrowUp, Camera, ClipboardPaste, Sparkles, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { resolveLanguage, tr } from "../lib/i18n";
import { tauriApi } from "../lib/tauri";
import { useChatStore } from "../store/chatStore";
import type { ImageAttachment } from "../types/llm";

const TEMP_CHAT_PREF_KEY = "noahs_ark_quick_ask_temp_chat";

/**
 * クリップボードの文を入力欄に足す。入力中の文は消さない。
 * - プリセット（prefix あり）: 「指示文 + 貼り付けた内容」の後ろに、入力中の文を残す
 * - 通常の貼り付け: カーソル位置（なければ末尾）に挿入する
 */
export function mergeClipboardIntoPrompt(
  prev: string,
  clip: string,
  prefix: string,
  cursor: number | null,
): { text: string; cursor: number } {
  if (prefix) {
    const head = `${prefix}${clip}`;
    const text = prev.trim() ? `${head}\n\n${prev}` : head;
    return { text, cursor: head.length };
  }
  if (!clip) return { text: prev, cursor: cursor ?? prev.length };
  const at = cursor === null ? prev.length : Math.min(Math.max(cursor, 0), prev.length);
  const text = `${prev.slice(0, at)}${clip}${prev.slice(at)}`;
  return { text, cursor: at + clip.length };
}

function readTempChatPref(): boolean {
  try {
    return window.localStorage.getItem(TEMP_CHAT_PREF_KEY) !== "0";
  } catch {
    return true;
  }
}

interface QuickAskModalProps {
  open: boolean;
  onClose: () => void;
}

export function QuickAskModal({ open, onClose }: QuickAskModalProps) {
  const [prompt, setPrompt] = useState("");
  // どこからでも呼べる機能なので、既定では開いている会話に混ぜず一時チャットで聞く（選択は記憶する）
  const [useTempChat, setUseTempChat] = useState(readTempChatPref);
  const [capturedImage, setCapturedImage] = useState<ImageAttachment | null>(null);
  const [capturing, setCapturing] = useState(false);
  const inputRef = useRef<HTMLTextAreaElement | null>(null);

  const config = useChatStore((s) => s.config);
  const lang = resolveLanguage(config?.ui.language);
  const sendMessage = useChatStore((s) => s.sendMessage);
  const createTemporarySession = useChatStore((s) => s.createTemporarySession);

  useEffect(() => {
    if (!open) return;
    const t = window.setTimeout(() => {
      inputRef.current?.focus();
    }, 30);
    return () => window.clearTimeout(t);
  }, [open]);

  if (!open) return null;

  const presets = [
    {
      label: tr(lang, "要約", "Summarize"),
      prefix: tr(
        lang,
        "以下の内容を重要な要点ごとに簡潔に要約してください:\n\n",
        "Summarize the following text into concise bullet points:\n\n",
      ),
    },
    {
      label: tr(lang, "日英翻訳", "Translate JP↔EN"),
      prefix: tr(
        lang,
        "以下を自然な日本語（日本語の場合は自然な英語）に翻訳してください:\n\n",
        "Translate the following into natural English (or Japanese if already English):\n\n",
      ),
    },
    {
      label: tr(lang, "コードレビュー", "Review Code"),
      prefix: tr(
        lang,
        "以下のコードのバグ・エッジケース・改善案を簡潔に指摘してください:\n\n",
        "Identify bugs, edge cases, and concrete improvements in this code:\n\n",
      ),
    },
  ];

  const pasteClipboard = async (prefix = "") => {
    let clip = "";
    try {
      clip = await navigator.clipboard.readText();
    } catch {
      // 読み取れないときはプリセットの指示文だけを足す
    }
    const el = inputRef.current;
    const cursor = el && document.activeElement === el ? el.selectionStart : null;
    const next = mergeClipboardIntoPrompt(prompt, clip, prefix, cursor);
    setPrompt(next.text);
    window.requestAnimationFrame(() => {
      const input = inputRef.current;
      if (!input) return;
      input.focus();
      input.setSelectionRange(next.cursor, next.cursor);
    });
  };

  const handleCaptureScreen = async () => {
    if (capturing) return;
    setCapturing(true);
    try {
      const img = await tauriApi.captureScreenImage(true);
      setCapturedImage(img);
      inputRef.current?.focus();
    } catch (err) {
      useChatStore
        .getState()
        .showError("画面をキャプチャできませんでした", "Couldn't capture the screen", err);
    } finally {
      setCapturing(false);
    }
  };

  const handleSubmit = async () => {
    const trimmed = prompt.trim();
    if (!trimmed && !capturedImage) return;
    const effectivePrompt =
      trimmed ||
      tr(
        lang,
        "この画面の内容を確認して分かりやすく説明してください。",
        "Analyze and explain the contents of this screen capture.",
      );
    const attached = capturedImage ? [capturedImage] : [];
    setPrompt("");
    setCapturedImage(null);
    onClose();
    if (useTempChat) {
      await createTemporarySession();
    }
    await sendMessage(effectivePrompt, attached);
  };

  return (
    <div
      className="fixed inset-0 z-50 flex items-start justify-center bg-black/55 px-4 pt-24 backdrop-blur-[2px]"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
      onKeyDown={(e) => {
        // ボタンなどテキスト欄以外にフォーカスがあっても Esc で閉じる（生成は止めない）
        if (e.key === "Escape" && !e.defaultPrevented) {
          e.preventDefault();
          onClose();
        }
      }}
    >
      <div
        className="w-full max-w-[600px] overflow-hidden rounded-xl border shadow-[var(--shadow-lg)]"
        style={{
          backgroundColor: "var(--bg-elevated)",
          borderColor: "var(--border-strong)",
          color: "var(--text-primary)",
        }}
      >
        <div
          className="flex items-center justify-between border-b px-3.5 py-2.5"
          style={{ borderColor: "var(--border-subtle)" }}
        >
          <div className="flex items-center gap-2 text-xs font-medium">
            <Sparkles className="h-3.5 w-3.5" style={{ color: "var(--accent)" }} />
            <span>{tr(lang, "クイック質問", "Quick Ask")}</span>
            <span
              className="rounded px-1.5 py-0.5 font-mono text-[10px]"
              style={{
                backgroundColor: "var(--bg-input)",
                color: "var(--text-muted)",
              }}
            >
              Alt+Shift+Space
            </span>
          </div>
          <button
            type="button"
            onClick={onClose}
            className="rounded p-1 transition hover:bg-black/10 dark:hover:bg-white/10"
            aria-label={tr(lang, "閉じる", "Close")}
          >
            <X className="h-3.5 w-3.5" />
          </button>
        </div>

        <div className="p-3.5">
          {capturedImage && (
            <div className="mb-2.5 flex items-center gap-2.5 rounded-lg border p-2" style={{ borderColor: "var(--border-subtle)", backgroundColor: "var(--bg-input)" }}>
              <img
                src={capturedImage.dataUrl}
                alt={capturedImage.name}
                className="h-12 w-20 rounded object-cover"
              />
              <div className="min-w-0 flex-1 text-xs">
                <div className="truncate font-mono text-[11px]">{capturedImage.name}</div>
                <div className="text-[10.5px]" style={{ color: "var(--text-muted)" }}>
                  {tr(lang, "画面キャプチャ添付済", "Screen capture attached")}
                </div>
              </div>
              <button
                type="button"
                onClick={() => setCapturedImage(null)}
                className="rounded p-1 transition hover:bg-black/10 dark:hover:bg-white/10"
                aria-label={tr(lang, "キャプチャを削除", "Remove screen capture")}
              >
                <X className="h-3.5 w-3.5" />
              </button>
            </div>
          )}
          <textarea
            ref={inputRef}
            rows={4}
            value={prompt}
            onChange={(e) => setPrompt(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Escape") {
                e.preventDefault();
                onClose();
              } else if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
                e.preventDefault();
                void handleSubmit();
              }
            }}
            placeholder={tr(
              lang,
              "質問を入力",
              "Ask a question",
            )}
            className="w-full resize-none rounded-md border p-2.5 text-sm outline-none focus:border-[var(--accent)]"
            style={{
              backgroundColor: "var(--bg-input)",
              borderColor: "var(--border-subtle)",
              color: "var(--text-primary)",
            }}
          />

          <div className="mt-2.5 flex flex-wrap items-center justify-between gap-2">
            <div className="flex flex-wrap items-center gap-1.5">
              <button
                type="button"
                onClick={() => void pasteClipboard()}
                className="inline-flex items-center gap-1 rounded-md border px-2 py-1 text-[11px] transition hover:bg-black/5 dark:hover:bg-white/5"
                style={{
                  borderColor: "var(--border-subtle)",
                  color: "var(--text-secondary)",
                }}
              >
                <ClipboardPaste className="h-3 w-3" />
                {tr(lang, "クリップボードから貼り付け", "Paste from clipboard")}
              </button>
              <button
                type="button"
                disabled={capturing}
                onClick={() => void handleCaptureScreen()}
                className="inline-flex items-center gap-1 rounded-md border px-2 py-1 text-[11px] transition hover:bg-black/5 dark:hover:bg-white/5 disabled:opacity-40"
                style={{
                  borderColor: "var(--border-subtle)",
                  color: "var(--text-secondary)",
                }}
              >
                <Camera className="h-3 w-3" />
                {capturing
                  ? tr(lang, "撮影中...", "Capturing...")
                  : tr(lang, "画面をキャプチャ", "Capture screen")}
              </button>
              {presets.map((p) => (
                <button
                  key={p.label}
                  type="button"
                  onClick={() => void pasteClipboard(p.prefix)}
                  className="rounded-md border px-2 py-1 text-[11px] transition hover:bg-black/5 dark:hover:bg-white/5"
                  style={{
                    borderColor: "var(--border-subtle)",
                    color: "var(--text-secondary)",
                  }}
                >
                  {p.label}
                </button>
              ))}
            </div>

            <div className="flex items-center gap-2.5">
              <label
                className="flex cursor-pointer items-center gap-1.5 text-[11px]"
                style={{ color: "var(--text-muted)" }}
              >
                <input
                  type="checkbox"
                  checked={useTempChat}
                  onChange={(e) => {
                    setUseTempChat(e.target.checked);
                    try {
                      window.localStorage.setItem(
                        TEMP_CHAT_PREF_KEY,
                        e.target.checked ? "1" : "0",
                      );
                    } catch {
                      // 保存できなくても今回の選択は有効
                    }
                  }}
                />
                {useTempChat
                  ? tr(lang, "一時チャットで聞く", "Ask in a temporary chat")
                  : tr(lang, "今のチャットに送る", "Send to the current chat")}
              </label>
              <button
                type="button"
                onClick={() => void handleSubmit()}
                disabled={!prompt.trim() && !capturedImage}
                className="inline-flex items-center gap-1 rounded-md px-3 py-1.5 text-xs font-medium transition hover:opacity-90 disabled:opacity-40"
                style={{
                  backgroundColor: "var(--accent)",
                  color: "var(--accent-fg)",
                }}
              >
                <ArrowUp className="h-3.5 w-3.5" />
                {tr(lang, "送信", "Send")}
              </button>
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}
