import { AlertCircle, CheckCircle2, Info, X } from "lucide-react";
import { resolveLanguage, tr } from "../lib/i18n";
import { useChatStore } from "../store/chatStore";

/** 画面右下に 1 件だけ出す通知。エラーは長めに残し、Undo などの操作ボタンも持てる。 */
export function ToastBanner() {
  const toast = useChatStore((s) => s.toast);
  const dismissToast = useChatStore((s) => s.dismissToast);
  const lang = useChatStore((s) => resolveLanguage(s.config?.ui.language));

  if (!toast) return null;
  const isError = toast.tone === "error";

  return (
    <div className="pointer-events-none fixed bottom-9 right-4 z-[60] flex max-w-[min(480px,calc(100vw-2rem))] justify-end">
      <div
        key={toast.id}
        role={isError ? "alert" : "status"}
        aria-live={isError ? "assertive" : "polite"}
        className="animate-toast-in pointer-events-auto flex items-start gap-2 rounded-md border px-3 py-1.5 text-xs font-medium"
        style={{
          backgroundColor: "var(--bg-elevated)",
          borderColor: isError ? "var(--status-error)" : "var(--border-strong)",
          color: "var(--text-primary)",
          boxShadow: "0 8px 24px rgba(0, 0, 0, 0.35)",
        }}
      >
        {toast.tone === "success" ? (
          <CheckCircle2 className="mt-px h-3.5 w-3.5 shrink-0 text-[var(--success)]" />
        ) : isError ? (
          <AlertCircle
            className="mt-px h-3.5 w-3.5 shrink-0"
            style={{ color: "var(--status-error)" }}
          />
        ) : (
          <Info
            className="mt-px h-3.5 w-3.5 shrink-0"
            style={{ color: "var(--accent)" }}
          />
        )}
        <span className="min-w-0 break-words">{toast.message}</span>
        {toast.action && (
          <button
            type="button"
            onClick={() => {
              toast.action?.run();
              dismissToast();
            }}
            className="ml-1 shrink-0 rounded px-1.5 font-semibold underline-offset-2 hover:underline"
            style={{ color: "var(--accent)" }}
          >
            {toast.action.label}
          </button>
        )}
        <button
          type="button"
          onClick={dismissToast}
          className="ml-1 shrink-0 rounded p-0.5 opacity-60 transition hover:opacity-100"
          aria-label={tr(lang, "通知を閉じる", "Dismiss notification")}
        >
          <X className="h-3 w-3" />
        </button>
      </div>
    </div>
  );
}
