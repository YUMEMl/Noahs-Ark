import {
  BookOpen,
  Bot,
  Camera,
  Check,
  FileText,
  Globe,
  Image as ImageIcon,
  Plus,
  Route,
} from "lucide-react";
import type { RefObject } from "react";
import { tr } from "../../lib/i18n";
import { useChatStore } from "../../store/chatStore";
import { DEFAULT_AUTO_ROUTER_CONFIG, type LanguageMode } from "../../types/llm";

interface PlusActionMenuProps {
  lang: LanguageMode;
  disabled: boolean;
  iconBtnCls: string;
  plusMenuOpen: boolean;
  setPlusMenuOpen: (v: boolean | ((prev: boolean) => boolean)) => void;
  setPermMenuOpen: (v: boolean) => void;
  plusMenuRef: RefObject<HTMLDivElement | null>;
  fileInputRef: RefObject<HTMLInputElement | null>;
  mediaInputRef: RefObject<HTMLInputElement | null>;
  onCaptureScreen?: () => void;
}

export function PlusActionMenu({
  lang,
  disabled,
  iconBtnCls,
  plusMenuOpen,
  setPlusMenuOpen,
  setPermMenuOpen,
  plusMenuRef,
  fileInputRef,
  mediaInputRef,
  onCaptureScreen,
}: PlusActionMenuProps) {
  const config = useChatStore((s) => s.config);
  const setRouterConfig = useChatStore((s) => s.setRouterConfig);
  const setAgentMode = useChatStore((s) => s.setAgentMode);
  const updateRagConfig = useChatStore((s) => s.updateRagConfig);
  const setWebSearchEnabled = useChatStore((s) => s.setWebSearchEnabled);

  const routerCfg = config?.router ?? DEFAULT_AUTO_ROUTER_CONFIG;
  const ragEnabled = config?.rag.enabled ?? false;

  return (
  <div ref={plusMenuRef} className="relative">
    <button
      type="button"
      onClick={() => {
        setPermMenuOpen(false);
        setPlusMenuOpen((o) => !o);
      }}
      disabled={disabled}
      className={iconBtnCls}
      title={tr(lang, "添付・モード切替", "Attach & Modes")}
      aria-label={tr(
        lang,
        "添付とモードメニュー",
        "Attachments and mode menu",
      )}
      aria-expanded={plusMenuOpen}
    >
      <Plus className="h-4 w-4" />
    </button>

    {plusMenuOpen && (
      <div className="ui-popover animate-popover-in absolute bottom-9 left-0 z-40 w-64 overflow-hidden p-1.5">
        <button
          type="button"
          onClick={() => {
            setPlusMenuOpen(false);
            fileInputRef.current?.click();
          }}
          className="flex w-full items-center gap-2.5 rounded-md px-2.5 py-1.5 text-left text-xs transition-colors duration-100 hover:bg-black/[0.05] dark:hover:bg-white/[0.05]"
        >
          <FileText
            className="h-3.5 w-3.5 shrink-0"
            style={{ color: "var(--text-muted)" }}
          />
          <span>
            {tr(lang, "ファイルを添付", "Attach files")}
          </span>
        </button>
        <button
          type="button"
          onClick={() => {
            setPlusMenuOpen(false);
            mediaInputRef.current?.click();
          }}
          className="flex w-full items-center gap-2.5 rounded-md px-2.5 py-1.5 text-left text-xs transition-colors duration-100 hover:bg-black/[0.05] dark:hover:bg-white/[0.05]"
        >
          <ImageIcon
            className="h-3.5 w-3.5 shrink-0"
            style={{ color: "var(--text-muted)" }}
          />
          <span>
            {tr(lang, "画像・動画を添付", "Attach images / video")}
          </span>
        </button>
        {onCaptureScreen && (
          <button
            type="button"
            onClick={() => {
              setPlusMenuOpen(false);
              onCaptureScreen();
            }}
            className="flex w-full items-center gap-2.5 rounded-md px-2.5 py-1.5 text-left text-xs transition-colors duration-100 hover:bg-black/[0.05] dark:hover:bg-white/[0.05]"
          >
            <Camera
              className="h-3.5 w-3.5 shrink-0"
              style={{ color: "var(--text-muted)" }}
            />
            <span>
              {tr(lang, "画面をキャプチャ", "Capture screen")}
            </span>
          </button>
        )}

        {config && (
          <>
            <div
              className="my-1 h-px"
              style={{ backgroundColor: "var(--border-subtle)" }}
            />
            <div
              className="px-2.5 py-1 text-[10px] font-medium"
              style={{ color: "var(--text-muted)" }}
            >
              {tr(lang, "モード切替", "Modes")}
            </div>

            {[
              {
                id: "auto",
                label: tr(lang, "自動振り分け", "Auto routing"),
                icon: Route,
                active: routerCfg.enabled,
                toggle: () =>
                  void setRouterConfig({
                    ...routerCfg,
                    enabled: !routerCfg.enabled,
                  }),
              },
              {
                id: "agent",
                label: tr(lang, "自律エージェント", "Agent Mode"),
                icon: Bot,
                active: config.agentMode,
                toggle: () => void setAgentMode(!config.agentMode),
              },
              {
                id: "rag",
                label: tr(lang, "ローカル RAG", "Local RAG"),
                icon: BookOpen,
                active: ragEnabled,
                toggle: () =>
                  void updateRagConfig({
                    ...config.rag,
                    enabled: !ragEnabled,
                  }),
              },
              {
                id: "web",
                label: tr(lang, "Web 検索", "Web Search"),
                icon: Globe,
                active: config.webSearchEnabled,
                toggle: () =>
                  void setWebSearchEnabled(!config.webSearchEnabled),
              },
            ].map((item) => {
              const Icon = item.icon;
              return (
                <button
                  key={item.id}
                  type="button"
                  onClick={item.toggle}
                  className="flex w-full items-center justify-between gap-2 rounded-md px-2.5 py-1.5 text-left text-xs transition-colors duration-100 hover:bg-black/[0.05] dark:hover:bg-white/[0.05]"
                >
                  <span className="flex items-center gap-2.5">
                    <Icon
                      className="h-3.5 w-3.5 shrink-0"
                      style={{
                        color: item.active
                          ? "var(--text-primary)"
                          : "var(--text-muted)",
                      }}
                    />
                    <span>{item.label}</span>
                  </span>
                  {item.active && (
                    <Check
                      className="h-3.5 w-3.5 shrink-0"
                      style={{ color: "var(--accent)" }}
                    />
                  )}
                </button>
              );
            })}
          </>
        )}
      </div>
    )}
  </div>
  );
}
