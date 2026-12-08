import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  AlertCircle,
  ArrowLeft,
  Check,
  ChevronLeft,
  ChevronRight,
  Command,
  Copy,
  Download,
  Eraser,
  Minus,
  PanelLeft,
  PanelRight,
  Square,
  SquarePen,
  X,
} from "lucide-react";
import { lazy, Suspense, useCallback, useEffect, useRef, useState } from "react";
import { ChatView } from "./components/ChatView";
import { Sidebar } from "./components/Sidebar";
import { StatusBar } from "./components/StatusBar";
import { ToastBanner } from "./components/Toast";
import { SETTINGS_NAV_ENTRIES, type SettingsTab } from "./lib/settingsNav";

const ArtifactPreview = lazy(() =>
  import("./components/ArtifactPreview").then((m) => ({
    default: m.ArtifactPreview,
  })),
);
const CommandPalette = lazy(() =>
  import("./components/CommandPalette").then((m) => ({
    default: m.CommandPalette,
  })),
);
const CompareView = lazy(() =>
  import("./components/CompareView").then((m) => ({
    default: m.CompareView,
  })),
);
const QuickAskModal = lazy(() =>
  import("./components/QuickAskModal").then((m) => ({
    default: m.QuickAskModal,
  })),
);
const RightDrawer = lazy(() =>
  import("./components/RightDrawer").then((m) => ({
    default: m.RightDrawer,
  })),
);
const SettingsModal = lazy(() =>
  import("./components/SettingsModal").then((m) => ({
    default: m.SettingsModal,
  })),
);
import {
  formatSessionAsMarkdown,
  triggerTextDownload,
} from "./lib/exportMarkdown";
import { resolveLanguage, tr } from "./lib/i18n";
import {
  createSettingsHistory,
  goBackSettingsHistory,
  goForwardSettingsHistory,
  pushSettingsHistory,
  type SettingsHistoryState,
} from "./lib/settingsUtils";
import { matchesCtrlShortcut } from "./lib/shortcuts";
import { tauriApi } from "./lib/tauri";
import { useChatStore } from "./store/chatStore";
import { DEFAULT_SHORTCUTS } from "./types/llm";

export default function App() {
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [settingsHistory, setSettingsHistory] = useState<
    SettingsHistoryState<SettingsTab>
  >(() => createSettingsHistory("general"));
  const [savedIndicator, setSavedIndicator] = useState(false);
  const savedTimerRef = useRef<number | null>(null);
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [quickAskOpen, setQuickAskOpen] = useState(false);
  const [exported, setExported] = useState(false);

  const activeSettingsTab =
    settingsHistory.stack[settingsHistory.index] ?? "general";

  const openSettingsAt = useCallback((tab: SettingsTab = "general") => {
    setSettingsHistory(createSettingsHistory(tab));
    setSettingsOpen(true);
  }, []);

  const navigateSettings = useCallback((next: SettingsTab) => {
    setSettingsHistory((prev) => pushSettingsHistory(prev, next));
  }, []);

  const triggerSavedPulse = useCallback(() => {
    setSavedIndicator(true);
    if (savedTimerRef.current !== null) {
      window.clearTimeout(savedTimerRef.current);
    }
    savedTimerRef.current = window.setTimeout(() => {
      setSavedIndicator(false);
      savedTimerRef.current = null;
    }, 1500);
  }, []);

  const init = useChatStore((s) => s.init);
  const config = useChatStore((s) => s.config);
  const lang = resolveLanguage(config?.ui.language);
  const currentSession = useChatStore((s) => s.currentSession);
  const streamingMessages = useChatStore((s) => s.streamingMessages);
  const connectionStatus = useChatStore((s) => s.connectionStatus);
  const lastLatencyMs = useChatStore((s) => s.lastLatencyMs);
  const gpuTelemetry = useChatStore((s) => s.gpuTelemetry);
  const lastError = useChatStore((s) => s.lastError);
  const refreshModels = useChatStore((s) => s.refreshModels);
  const refreshGpuTelemetry = useChatStore((s) => s.refreshGpuTelemetry);
  const createSession = useChatStore((s) => s.createSession);
  const clearCurrentSession = useChatStore((s) => s.clearCurrentSession);
  const abortCurrentSession = useChatStore((s) => s.abortCurrentSession);
  const toggleSidebar = useChatStore((s) => s.toggleSidebar);
  const toggleRightDrawer = useChatStore((s) => s.toggleRightDrawer);
  const openRightDrawerTab = useChatStore((s) => s.openRightDrawerTab);
  const compareMode = useChatStore((s) => s.compareMode);
  const setCompareMode = useChatStore((s) => s.setCompareMode);
  const compareResults = useChatStore((s) => s.compareResults);
  const activeArtifact = useChatStore((s) => s.activeArtifact);
  const abortCompare = useChatStore((s) => s.abortCompare);
  const clearError = useChatStore((s) => s.clearError);
  const showToast = useChatStore((s) => s.showToast);

  const themeMode = config?.ui.theme ?? "dark";
  const accentMode = config?.ui.accent ?? "blue";
  const isLight = themeMode === "light";
  const sidebarCollapsed = config?.ui.sidebarCollapsed ?? false;
  const rightDrawerOpen = config?.ui.rightDrawerOpen ?? false;
  const shortcuts = { ...DEFAULT_SHORTCUTS, ...(config?.ui.shortcuts ?? {}) };
  const isStreaming = Boolean(
    currentSession &&
      (currentSession.isStreaming || streamingMessages[currentSession.id]),
  );
  const isCompareRunning =
    compareResults.left.isStreaming || compareResults.right.isStreaming;

  useEffect(() => {
    const root = document.documentElement;
    root.classList.toggle("light", themeMode === "light");
    root.classList.toggle("midnight", themeMode === "midnight");
    root.classList.toggle("dark", themeMode !== "light");
    root.dataset.accent = accentMode;
  }, [themeMode, accentMode]);

  useEffect(() => {
    let cleanup: (() => void) | undefined;
    let active = true;

    void init().then((unlisten) => {
      if (active) {
        cleanup = unlisten;
      } else {
        unlisten();
      }
    });

    return () => {
      active = false;
      cleanup?.();
    };
  }, [init]);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    void tauriApi
      .onQuickAsk(() => {
        setSettingsOpen(false);
        setQuickAskOpen(true);
      })
      .then((fn) => {
        unlisten = fn;
      })
      .catch(() => {});
    return () => {
      unlisten?.();
    };
  }, []);

  useEffect(() => {
    const timer = window.setInterval(() => {
      if (!document.hidden) {
        void refreshGpuTelemetry();
      }
    }, 6000);
    return () => window.clearInterval(timer);
  }, [refreshGpuTelemetry]);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.ctrlKey || e.metaKey) {
        if (matchesCtrlShortcut(e, shortcuts.palette)) {
          e.preventDefault();
          setPaletteOpen((prev) => !prev);
          return;
        }
        if (matchesCtrlShortcut(e, shortcuts.newChat)) {
          e.preventDefault();
          setSettingsOpen(false);
          setCompareMode(false);
          void createSession();
          return;
        }
        if (matchesCtrlShortcut(e, shortcuts.toggleSidebar)) {
          e.preventDefault();
          if (!settingsOpen) void toggleSidebar();
          return;
        }
        if (matchesCtrlShortcut(e, shortcuts.toggleInspector)) {
          e.preventDefault();
          if (!settingsOpen) void toggleRightDrawer();
          return;
        }
        if (matchesCtrlShortcut(e, shortcuts.openSettings)) {
          e.preventDefault();
          setSettingsOpen((prev) => {
            if (!prev) setSettingsHistory(createSettingsHistory("general"));
            return !prev;
          });
          return;
        }
      } else if (e.key === "Escape") {
        if (paletteOpen) {
          setPaletteOpen(false);
        } else if (settingsOpen) {
          setSettingsOpen(false);
        } else if (compareMode && isCompareRunning) {
          void abortCompare();
        } else if (isStreaming) {
          void abortCurrentSession();
        }
      }
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, [
    shortcuts.palette,
    shortcuts.newChat,
    shortcuts.toggleSidebar,
    shortcuts.toggleInspector,
    shortcuts.openSettings,
    paletteOpen,
    settingsOpen,
    compareMode,
    isCompareRunning,
    isStreaming,
    setCompareMode,
    createSession,
    toggleSidebar,
    toggleRightDrawer,
    abortCompare,
    abortCurrentSession,
  ]);

  const handleWindowAction = (action: "min" | "max" | "close") => {
    try {
      const win = getCurrentWindow();
      if (action === "min") void win.minimize();
      else if (action === "max") void win.toggleMaximize();
      else void win.close();
    } catch {
      // 非 Tauri 環境は無視
    }
  };

  const handleCopyMarkdown = async () => {
    if (!currentSession || currentSession.messages.length === 0) return;
    try {
      await navigator.clipboard.writeText(
        formatSessionAsMarkdown(currentSession),
      );
      setExported(true);
      showToast(
        tr(
          lang,
          "会話を Markdown 形式でコピーしました",
          "Conversation copied as Markdown",
        ),
      );
      setTimeout(() => setExported(false), 1500);
    } catch {
      // クリップボード権限拒否時は無視
    }
  };

  const handleDownloadJson = () => {
    if (!currentSession) return;
    const safeName =
      currentSession.title.replace(/[^\w\u3040-\u9fff-]+/g, "_").slice(0, 40) ||
      "chat";
    triggerTextDownload(
      `${safeName}.json`,
      JSON.stringify(currentSession, null, 2),
      "application/json",
    );
  };

  const ghostIconCls = `flex h-7 w-7 items-center justify-center rounded-md transition-colors duration-100 ${
    isLight
      ? "text-zinc-500 hover:bg-black/[0.06] hover:text-zinc-900"
      : "text-zinc-400 hover:bg-white/[0.07] hover:text-zinc-100"
  }`;

  const winCtrlCls = `flex h-full w-11 items-center justify-center transition-colors duration-100 ${
    isLight
      ? "text-zinc-600 hover:bg-black/[0.07] hover:text-zinc-950"
      : "text-zinc-400 hover:bg-white/[0.08] hover:text-white"
  }`;

  const currentSettingsNav =
    SETTINGS_NAV_ENTRIES.find((n) => n.id === activeSettingsTab) ??
    SETTINGS_NAV_ENTRIES[0];
  const canGoBack = settingsHistory.index > 0;
  const canGoForward =
    settingsHistory.index < settingsHistory.stack.length - 1;

  return (
    <div
      className="flex h-screen w-screen flex-col overflow-hidden select-none"
      style={{
        backgroundColor: "var(--bg-app)",
        color: "var(--text-primary)",
      }}
    >
      {/* Seamless 44px native frameless titlebar */}
      <header
        data-tauri-drag-region
        onDoubleClick={() => handleWindowAction("max")}
        className="flex h-11 shrink-0 items-center justify-between border-b"
        style={{
          backgroundColor: settingsOpen ? "var(--bg-sidebar)" : "var(--bg-app)",
          borderColor: "var(--border-subtle)",
        }}
      >
        {settingsOpen ? (
          <>
            <div
              data-tauri-drag-region
              className="flex h-full w-[240px] shrink-0 items-center border-r px-2.5"
              style={{ borderColor: "var(--border-subtle)" }}
            >
              <button
                type="button"
                onClick={() => setSettingsOpen(false)}
                className="inline-flex items-center gap-1.5 rounded-md border px-2.5 py-1 text-xs font-medium transition-colors duration-100 hover:bg-black/[0.05] dark:hover:bg-white/[0.06]"
                style={{
                  backgroundColor: "var(--bg-surface)",
                  borderColor: "var(--border-subtle)",
                  color: "var(--text-primary)",
                }}
                title={tr(lang, "アプリに戻る (Esc)", "Back to App (Esc)")}
              >
                <ArrowLeft className="h-3.5 w-3.5" />
                {tr(lang, "アプリに戻る", "Back to App")}
              </button>
            </div>

            <div
              data-tauri-drag-region
              className="flex min-w-0 flex-1 items-center gap-1.5 px-4"
            >
              <button
                type="button"
                onClick={() =>
                  setSettingsHistory((prev) => goBackSettingsHistory(prev))
                }
                disabled={!canGoBack}
                className="rounded-md p-1 transition-colors duration-100 hover:bg-black/[0.05] disabled:opacity-25 dark:hover:bg-white/[0.06]"
                style={{ color: "var(--text-secondary)" }}
                aria-label={tr(lang, "前のページに戻る", "Go back")}
              >
                <ChevronLeft className="h-4 w-4" />
              </button>
              <button
                type="button"
                onClick={() =>
                  setSettingsHistory((prev) => goForwardSettingsHistory(prev))
                }
                disabled={!canGoForward}
                className="rounded-md p-1 transition-colors duration-100 hover:bg-black/[0.05] disabled:opacity-25 dark:hover:bg-white/[0.06]"
                style={{ color: "var(--text-secondary)" }}
                aria-label={tr(lang, "次のページに進む", "Go forward")}
              >
                <ChevronRight className="h-4 w-4" />
              </button>

              <span
                data-tauri-drag-region
                className="ml-1 truncate text-[13px] font-semibold tracking-tight"
              >
                {lang === "en"
                  ? currentSettingsNav.labelEn
                  : currentSettingsNav.label}
              </span>

              {savedIndicator && (
                <span
                  className="ml-2 inline-flex items-center gap-1 font-mono text-[10.5px]"
                  style={{ color: "var(--text-muted)" }}
                >
                  <Check className="h-3 w-3 text-emerald-400" />
                  {tr(lang, "保存済", "Saved")}
                </span>
              )}
            </div>

            <div className="flex h-full shrink-0 items-center">
              <button
                type="button"
                onClick={() => handleWindowAction("min")}
                className={winCtrlCls}
                title={tr(lang, "最小化", "Minimize")}
                aria-label="Minimize"
              >
                <Minus className="h-3.5 w-3.5" />
              </button>
              <button
                type="button"
                onClick={() => handleWindowAction("max")}
                className={winCtrlCls}
                title={tr(lang, "最大化 / 元に戻す", "Maximize / Restore")}
                aria-label="Toggle Maximize"
              >
                <Square className="h-3 w-3" />
              </button>
              <button
                type="button"
                onClick={() => handleWindowAction("close")}
                className="flex h-full w-11 items-center justify-center text-zinc-400 transition-colors duration-100 hover:bg-rose-600 hover:text-white"
                title={tr(lang, "閉じる", "Close")}
                aria-label="Close"
              >
                <X className="h-4 w-4" />
              </button>
            </div>
          </>
        ) : (
          <>
            <div
              data-tauri-drag-region
              className={`flex h-full shrink-0 items-center gap-1 pl-2.5 ${
                sidebarCollapsed ? "pr-2" : "w-[240px] border-r pr-2.5"
              }`}
              style={
                sidebarCollapsed
                  ? undefined
                  : {
                      backgroundColor: "var(--bg-sidebar)",
                      borderColor: "var(--border-subtle)",
                    }
              }
            >
              <button
                type="button"
                onClick={() => void toggleSidebar()}
                className={ghostIconCls}
                title={tr(
                  lang,
                  `サイドバー切替 (Ctrl+${shortcuts.toggleSidebar.toUpperCase()})`,
                  `Toggle Sidebar (Ctrl+${shortcuts.toggleSidebar.toUpperCase()})`,
                )}
                aria-label="Toggle Sidebar"
              >
                <PanelLeft className="h-4 w-4" />
              </button>
              {!sidebarCollapsed && (
                <span
                  data-tauri-drag-region
                  className="ml-1 truncate text-[12.5px] font-semibold tracking-tight"
                  style={{ color: "var(--text-primary)" }}
                >
                  Noah&apos;s Ark
                </span>
              )}
              <button
                type="button"
                onClick={() => {
                  setCompareMode(false);
                  void createSession();
                }}
                className={`${ghostIconCls} ml-auto`}
                title={tr(
                  lang,
                  `新規チャット (Ctrl+${shortcuts.newChat.toUpperCase()})`,
                  `New Chat (Ctrl+${shortcuts.newChat.toUpperCase()})`,
                )}
                aria-label="New Chat"
              >
                <SquarePen className="h-3.5 w-3.5" />
              </button>
            </div>

            <div
              data-tauri-drag-region
              className="flex min-w-0 flex-1 items-center gap-2.5 px-4"
            >
              <span
                data-tauri-drag-region
                className="truncate text-[13px] font-medium tracking-tight"
              >
                {compareMode
                  ? tr(lang, "並列比較", "Compare")
                  : currentSession?.title ?? "Noah's Ark"}
              </span>

              {currentSession?.temporary && !compareMode && (
                <span className="shrink-0 rounded-full border border-amber-500/35 bg-amber-500/10 px-2 py-0.5 text-[10px] font-medium text-amber-300">
                  {tr(lang, "一時チャット", "Temporary")}
                </span>
              )}

              <button
                type="button"
                onClick={() => void refreshModels()}
                className={`flex shrink-0 items-center gap-1.5 rounded-full border px-2 py-0.5 text-[10.5px] font-medium transition-colors duration-100 ${
                  connectionStatus === "connected"
                    ? "border-emerald-500/20 bg-emerald-500/[0.08] text-emerald-400 hover:bg-emerald-500/[0.14]"
                    : connectionStatus === "error"
                      ? "border-rose-500/20 bg-rose-500/[0.08] text-rose-400 hover:bg-rose-500/[0.14]"
                      : isLight
                        ? "border-black/10 bg-black/[0.04] text-zinc-500 hover:bg-black/[0.07]"
                        : "border-white/10 bg-white/[0.04] text-zinc-400 hover:bg-white/[0.08]"
                }`}
                title={tr(
                  lang,
                  "クリックで再接続テスト",
                  "Click to test connection",
                )}
              >
                <span
                  className={`h-1.5 w-1.5 rounded-full ${
                    connectionStatus === "connected"
                      ? "bg-emerald-400"
                      : connectionStatus === "error"
                        ? "bg-rose-400"
                        : "bg-zinc-500"
                  }`}
                />
                {connectionStatus === "connected"
                  ? `${lastLatencyMs ?? 0}ms`
                  : connectionStatus === "error"
                    ? tr(lang, "未接続", "Offline")
                    : tr(lang, "待機", "Idle")}
              </button>
            </div>

            <div className="flex h-full shrink-0 items-center">
              <div className="flex items-center gap-0.5 pr-1.5">
                {!compareMode &&
                  currentSession &&
                  currentSession.messages.length > 0 && (
                    <>
                      <button
                        type="button"
                        onClick={() => void handleCopyMarkdown()}
                        className={ghostIconCls}
                        title={tr(
                          lang,
                          "Markdown 形式でコピー",
                          "Copy chat as Markdown",
                        )}
                        aria-label="Copy chat as Markdown"
                      >
                        {exported ? (
                          <Check className="h-3.5 w-3.5 text-emerald-400" />
                        ) : (
                          <Copy className="h-3.5 w-3.5" />
                        )}
                      </button>
                      <button
                        type="button"
                        onClick={handleDownloadJson}
                        className={ghostIconCls}
                        title={tr(
                          lang,
                          "セッション JSON を保存",
                          "Export session JSON",
                        )}
                        aria-label="Export Session JSON"
                      >
                        <Download className="h-3.5 w-3.5" />
                      </button>
                      <button
                        type="button"
                        onClick={() => void clearCurrentSession()}
                        className={`${ghostIconCls} hover:!text-rose-400`}
                        title={tr(
                          lang,
                          "メッセージをクリア",
                          "Clear messages",
                        )}
                        aria-label="Clear messages"
                      >
                        <Eraser className="h-3.5 w-3.5" />
                      </button>
                    </>
                  )}

                {gpuTelemetry &&
                  !rightDrawerOpen &&
                  config?.ui.showStatusBar !== true && (
                    <button
                      type="button"
                      onClick={() => void openRightDrawerTab("params")}
                      className={`hidden items-center gap-1 rounded-md px-2 py-1 font-mono text-[10.5px] transition-colors duration-100 md:flex ${
                        isLight
                          ? "text-zinc-500 hover:bg-black/[0.05] hover:text-zinc-900"
                          : "text-zinc-400 hover:bg-white/[0.06] hover:text-zinc-100"
                      }`}
                      title={`${gpuTelemetry.name} · ${gpuTelemetry.temperatureC}°C`}
                    >
                      VRAM {(gpuTelemetry.vramUsedMb / 1024).toFixed(1)}/
                      {(gpuTelemetry.vramTotalMb / 1024).toFixed(0)}GB
                    </button>
                  )}

                <button
                  type="button"
                  onClick={() => setPaletteOpen(true)}
                  className={ghostIconCls}
                  title={tr(
                    lang,
                    "コマンドパレット (Ctrl+K)",
                    "Command Palette (Ctrl+K)",
                  )}
                  aria-label="Command Palette"
                >
                  <Command className="h-3.5 w-3.5" />
                </button>

                <button
                  type="button"
                  onClick={() => void toggleRightDrawer()}
                  className={`${ghostIconCls} ${
                    rightDrawerOpen
                      ? isLight
                        ? "!bg-black/[0.08] !text-zinc-950"
                        : "!bg-white/[0.12] !text-white"
                      : ""
                  }`}
                  title={tr(
                    lang,
                    "右インスペクター開閉 (Ctrl+.)",
                    "Toggle Inspector Drawer (Ctrl+.)",
                  )}
                  aria-label="Toggle Inspector Drawer"
                >
                  <PanelRight className="h-4 w-4" />
                </button>
              </div>

              <div
                className="h-4 w-px"
                style={{ backgroundColor: "var(--border-subtle)" }}
              />

              <button
                type="button"
                onClick={() => handleWindowAction("min")}
                className={winCtrlCls}
                title={tr(lang, "最小化", "Minimize")}
                aria-label="Minimize"
              >
                <Minus className="h-3.5 w-3.5" />
              </button>
              <button
                type="button"
                onClick={() => handleWindowAction("max")}
                className={winCtrlCls}
                title={tr(lang, "最大化 / 元に戻す", "Maximize / Restore")}
                aria-label="Toggle Maximize"
              >
                <Square className="h-3 w-3" />
              </button>
              <button
                type="button"
                onClick={() => handleWindowAction("close")}
                className="flex h-full w-11 items-center justify-center text-zinc-400 transition-colors duration-100 hover:bg-rose-600 hover:text-white"
                title={tr(lang, "閉じる", "Close")}
                aria-label="Close"
              >
                <X className="h-4 w-4" />
              </button>
            </div>
          </>
        )}
      </header>

      {/* メインワークスペース または 全画面設定ビュー */}
      {settingsOpen ? (
        <div className="flex min-h-0 flex-1 overflow-hidden select-text">
          <Suspense fallback={<div className="flex-1" />}>
            <SettingsModal
              tab={activeSettingsTab}
              onNavigate={navigateSettings}
              onSavedPulse={triggerSavedPulse}
            />
          </Suspense>
        </div>
      ) : (
        <>
          <div className="animate-view-in flex min-h-0 flex-1 overflow-hidden select-text">
            {!sidebarCollapsed && (
              <Sidebar onOpenSettings={() => openSettingsAt("general")} />
            )}

            <main className="flex min-w-0 flex-1 flex-col">
              {lastError && (
                <div className="mx-auto mt-2.5 w-full max-w-[740px] px-4">
                  <div
                    className={`flex items-center justify-between gap-2 rounded-lg border px-3 py-2 text-xs ${
                      isLight
                        ? "border-rose-200 bg-rose-50 text-rose-700"
                        : "border-rose-500/25 bg-rose-500/10 text-rose-200"
                    }`}
                  >
                    <span className="flex min-w-0 items-center gap-2">
                      <AlertCircle className="h-3.5 w-3.5 shrink-0 text-rose-400" />
                      <span className="truncate">{lastError}</span>
                    </span>
                    <button
                      type="button"
                      onClick={clearError}
                      className="rounded p-0.5 hover:bg-rose-500/20"
                      aria-label="Dismiss error"
                    >
                      <X className="h-3.5 w-3.5" />
                    </button>
                  </div>
                </div>
              )}

              {compareMode ? (
                <Suspense fallback={<div className="flex-1" />}>
                  <CompareView />
                </Suspense>
              ) : (
                <ChatView onOpenSettings={openSettingsAt} />
              )}
            </main>

            {activeArtifact && (
              <Suspense fallback={null}>
                <ArtifactPreview />
              </Suspense>
            )}
            {rightDrawerOpen && (
              <Suspense fallback={null}>
                <RightDrawer />
              </Suspense>
            )}
          </div>

          <StatusBar
            onOpenPalette={() => setPaletteOpen(true)}
            onOpenSettings={(t) => {
              const mapped: SettingsTab =
                t === "connection" ||
                t === "params" ||
                t === "agent" ||
                t === "runtime" ||
                t === "sessions" ||
                t === "memory" ||
                t === "keybindings"
                  ? t
                  : "general";
              openSettingsAt(mapped);
            }}
          />
        </>
      )}

      {paletteOpen && (
        <Suspense fallback={null}>
          <CommandPalette
            open={paletteOpen}
            onClose={() => setPaletteOpen(false)}
            onOpenSettings={() => openSettingsAt("general")}
          />
        </Suspense>
      )}
      {quickAskOpen && (
        <Suspense fallback={null}>
          <QuickAskModal
            open={quickAskOpen}
            onClose={() => setQuickAskOpen(false)}
          />
        </Suspense>
      )}
      <ToastBanner />
    </div>
  );
}
