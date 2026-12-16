import { CheckCircle2, Info, X } from "lucide-react";
import { resolveLanguage, tr } from "../lib/i18n";
import { useChatStore } from "../store/chatStore";

/**
 * 操作結果（保存・コピー・接続・最適化等）をさりげなく伝えるフローティングトースト
 */
export function ToastBanner() {
  const toast = useChatStore((s) => s.toast);
  const dismissToast = useChatStore((s) => s.dismissToast);
  const lang = useChatStore((s) => resolveLanguage(s.config?.ui.language));

  if (!toast) return null;

  return (
    <div className="pointer-events-none fixed bottom-9 right-4 z-[60] flex justify-end">
      <div
        key={toast.message}
        role="status"
        aria-live="polite"
        className="animate-toast-in pointer-events-auto flex items-center gap-2 rounded-md border px-3 py-1.5 text-xs font-medium"
        style={{
          backgroundColor: "var(--bg-elevated)",
          borderColor: "var(--border-strong)",
          color: "var(--text-primary)",
          boxShadow: "0 8px 24px rgba(0, 0, 0, 0.35)",
        }}
      >
        {toast.tone === "success" ? (
          <CheckCircle2 className="h-3.5 w-3.5 shrink-0 text-emerald-400" />
        ) : (
          <Info
            className="h-3.5 w-3.5 shrink-0"
            style={{ color: "var(--accent)" }}
          />
        )}
        <span>{toast.message}</span>
        <button
          type="button"
          onClick={dismissToast}
          className="ml-1 rounded p-0.5 opacity-60 transition hover:opacity-100"
          aria-label={tr(lang, "通知を閉じる", "Dismiss notification")}
        >
          <X className="h-3 w-3" />
        </button>
      </div>
    </div>
  );
}
