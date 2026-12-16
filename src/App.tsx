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
  MoreHorizontal,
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
import { ConfirmButton } from "./components/ui/ConfirmButton";
import { ImageLightbox } from "./components/ImageLightbox";
import { NativeContextMenu } from "./components/NativeContextMenu";
import { LanguageSetupScreen } from "./components/LanguageSetupScreen";
import { SETTINGS_NAV_ENTRIES, type SettingsTab } from "./lib/settingsNav";

const ArtifactPreview = lazy(() =>
  import("./components/ArtifactPreview").then((m) => ({
    default: m.ArtifactPreview,
  })),
);
// Loaders are kept as named functions so the same import can be warmed up
// during idle time (see the preload effect in App) before the user opens it.
const loadCommandPalette = () =>
  import("./components/CommandPalette").then((m) => ({
    default: m.CommandPalette,
  }));
const loadRightDrawer = () =>
  import("./components/RightDrawer").then((m) => ({
    default: m.RightDrawer,
  }));
const loadSettingsModal = () =>
  import("./components/SettingsModal").then((m) => ({
    default: m.SettingsModal,
  }));
const CommandPalette = lazy(loadCommandPalette);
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
const RightDrawer = lazy(loadRightDrawer);
const SettingsModal = lazy(loadSettingsModal);
import { DrawerFallback, SettingsFallback } from "./components/LazyFallbacks";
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

const SIDEBAR_WIDTH_KEY = "noahs-ark.sidebar-width";
const INSPECTOR_WIDTH_KEY = "noahs-ark.inspector-width";
const SIDEBAR_WIDTH_DEFAULT = 240;
const INSPECTOR_WIDTH_DEFAULT = 288;
const SIDEBAR_WIDTH_MIN = 200;
const SIDEBAR_WIDTH_MAX = 420;
const INSPECTOR_WIDTH_MIN = 220;
const INSPECTOR_WIDTH_MAX = 480;
const PANEL_COLLAPSE_MS = 220;

function clampPanelWidth(value: number, min: number, max: number): number {
  return Math.round(Math.min(Math.max(value, min), Math.max(min, max)));
}

function readPanelWidth(key: string, fallback: number, min: number, max: number) {
  if (typeof window === "undefined") return fallback;
  try {
    const saved = Number(window.localStorage.getItem(key));
    return Number.isFinite(saved) && saved > 0
      ? clampPanelWidth(saved, min, max)
      : fallback;
  } catch {
    return fallback;
  }
}

interface ResizeHandleProps {
  side: "left" | "right";
  value: number;
  min: number;
  max: number;
  lang: "ja" | "en";
  /** Live drag: called at most once per animation frame. */
  onResize: (clientX: number) => void;
  /** Drag finished: commit the width to React state. */
  onResizeEnd: () => void;
  onNudge: (delta: number) => void;
  onReset: () => void;
}

function ResizeHandle({
  side,
  value,
  min,
  max,
  lang,
  onResize,
  onResizeEnd,
  onNudge,
  onReset,
}: ResizeHandleProps) {
  const frameRef = useRef<number | null>(null);
  const pendingXRef = useRef(0);

  const finishDrag = (target: HTMLDivElement, pointerId: number) => {
    if (!target.hasPointerCapture(pointerId)) return;
    target.releasePointerCapture(pointerId);
    if (frameRef.current !== null) {
      cancelAnimationFrame(frameRef.current);
      frameRef.current = null;
      onResize(pendingXRef.current);
    }
    document.documentElement.classList.remove("is-panel-resizing");
    onResizeEnd();
  };

  return (
    <div
      className={`panel-resize-handle panel-resize-handle-${side}`}
      role="separator"
      aria-orientation="vertical"
      aria-valuenow={value}
      aria-valuemin={min}
      aria-valuemax={max}
      aria-label={tr(
        lang,
        side === "left" ? "左サイドバーの幅" : "右サイドバーの幅",
        side === "left" ? "Left sidebar width" : "Right sidebar width",
      )}
      tabIndex={0}
      title={tr(lang, "ドラッグして幅を調整・ダブルクリックで初期化", "Drag to resize · double-click to reset")}
      onPointerDown={(event) => {
        if (event.button !== 0) return;
        event.preventDefault();
        event.currentTarget.setPointerCapture(event.pointerId);
        // Width transitions, text selection and per-element cursors all fight a drag.
        document.documentElement.classList.add("is-panel-resizing");
      }}
      onPointerMove={(event) => {
        if (!event.currentTarget.hasPointerCapture(event.pointerId)) return;
        pendingXRef.current = event.clientX;
        if (frameRef.current === null) {
          frameRef.current = requestAnimationFrame(() => {
            frameRef.current = null;
            onResize(pendingXRef.current);
          });
        }
      }}
      onPointerUp={(event) => finishDrag(event.currentTarget, event.pointerId)}
      onPointerCancel={(event) => finishDrag(event.currentTarget, event.pointerId)}
      onKeyDown={(event) => {
        if (event.key === "ArrowLeft" || event.key === "ArrowRight") {
          event.preventDefault();
          const direction = event.key === "ArrowRight" ? 1 : -1;
          onNudge(side === "left" ? direction * 12 : direction * -12);
        }
        if (event.key === "Home") {
          onNudge(min - value);
        }
        if (event.key === "End") {
          onNudge(max - value);
        }
      }}
      onDoubleClick={onReset}
    />
  );
}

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
  const [sidebarWidth, setSidebarWidth] = useState(() =>
    readPanelWidth(
      SIDEBAR_WIDTH_KEY,
      SIDEBAR_WIDTH_DEFAULT,
      SIDEBAR_WIDTH_MIN,
      SIDEBAR_WIDTH_MAX,
    ),
  );
  const [inspectorWidth, setInspectorWidth] = useState(() =>
    readPanelWidth(
      INSPECTOR_WIDTH_KEY,
      INSPECTOR_WIDTH_DEFAULT,
      INSPECTOR_WIDTH_MIN,
      INSPECTOR_WIDTH_MAX,
    ),
  );
  const [inspectorMounted, setInspectorMounted] = useState(false);
  const inspectorCloseTimerRef = useRef<number | null>(null);
  const headerMoreRef = useRef<HTMLDetailsElement | null>(null);
  const closeHeaderMore = () => {
    if (headerMoreRef.current) headerMoreRef.current.open = false;
  };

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
  const serverIsSleeping = useChatStore((s) => s.serverIsSleeping);
  const lastError = useChatStore((s) => s.lastError);
  const refreshModels = useChatStore((s) => s.refreshModels);
  const refreshGpuTelemetry = useChatStore((s) => s.refreshGpuTelemetry);
  const createSession = useChatStore((s) => s.createSession);
  const clearCurrentSession = useChatStore((s) => s.clearCurrentSession);
  const abortCurrentSession = useChatStore((s) => s.abortCurrentSession);
  const toggleSidebar = useChatStore((s) => s.toggleSidebar);
  const toggleRightDrawer = useChatStore((s) => s.toggleRightDrawer);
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

  // While a panel edge is dragged, its width is written straight to the DOM so the
  // chat (which re-renders with App) is not rebuilt on every pointer move. React state
  // and localStorage take the final width once, when the drag ends.
  const sidebarShellRef = useRef<HTMLDivElement>(null);
  const sidebarTitlebarRef = useRef<HTMLDivElement>(null);
  const inspectorShellRef = useRef<HTMLDivElement>(null);
  const liveSidebarWidthRef = useRef<number | null>(null);
  const liveInspectorWidthRef = useRef<number | null>(null);

  const resizeSidebarTo = (clientX: number) => {
    const max = Math.min(
      SIDEBAR_WIDTH_MAX,
      window.innerWidth - (rightDrawerOpen ? INSPECTOR_WIDTH_MIN : 0) - 340,
    );
    const width = clampPanelWidth(clientX, SIDEBAR_WIDTH_MIN, max);
    liveSidebarWidthRef.current = width;
    const px = `${width}px`;
    const shell = sidebarShellRef.current;
    if (shell) {
      shell.style.width = px;
      const aside = shell.querySelector<HTMLElement>(".app-sidebar");
      if (aside) aside.style.width = px;
    }
    if (sidebarTitlebarRef.current) sidebarTitlebarRef.current.style.width = px;
  };
  const commitSidebarWidth = () => {
    const width = liveSidebarWidthRef.current;
    liveSidebarWidthRef.current = null;
    if (width !== null) setSidebarWidth(width);
  };
  const resizeInspectorTo = (clientX: number) => {
    const viewportWidth = window.innerWidth;
    const available = viewportWidth - (sidebarCollapsed ? 80 : sidebarWidth) - 340;
    const max =
      viewportWidth <= 720
        ? Math.min(INSPECTOR_WIDTH_MAX, viewportWidth * 0.82)
        : Math.min(INSPECTOR_WIDTH_MAX, available);
    const width = clampPanelWidth(viewportWidth - clientX, INSPECTOR_WIDTH_MIN, max);
    liveInspectorWidthRef.current = width;
    if (inspectorShellRef.current) inspectorShellRef.current.style.width = `${width}px`;
  };
  const commitInspectorWidth = () => {
    const width = liveInspectorWidthRef.current;
    liveInspectorWidthRef.current = null;
    if (width !== null) setInspectorWidth(width);
  };

  // Warm up the lazily loaded panels once the UI is idle, so the first open of
  // the inspector / settings / command palette does not wait on chunk evaluation.
  useEffect(() => {
    const preload = () => {
      void loadRightDrawer();
      void loadSettingsModal();
      void loadCommandPalette();
    };
    if (typeof window.requestIdleCallback === "function") {
      const id = window.requestIdleCallback(preload, { timeout: 2500 });
      return () => window.cancelIdleCallback(id);
    }
    const timer = window.setTimeout(preload, 1200);
    return () => window.clearTimeout(timer);
  }, []);

  useEffect(() => {
    try {
      window.localStorage.setItem(SIDEBAR_WIDTH_KEY, String(sidebarWidth));
    } catch {
      // Storage may be unavailable in restricted WebView environments.
    }
  }, [sidebarWidth]);

  useEffect(() => {
    try {
      window.localStorage.setItem(INSPECTOR_WIDTH_KEY, String(inspectorWidth));
    } catch {
      // Storage may be unavailable in restricted WebView environments.
    }
  }, [inspectorWidth]);

  useEffect(() => {
    const fitWidths = () => {
      const viewportWidth = window.innerWidth;
      const inspectorUsesLayout = rightDrawerOpen && viewportWidth > 720;
      const maxSidebar = Math.max(
        SIDEBAR_WIDTH_MIN,
        Math.min(
          SIDEBAR_WIDTH_MAX,
          viewportWidth - (inspectorUsesLayout ? INSPECTOR_WIDTH_MIN : 0) - 340,
        ),
      );
      setSidebarWidth((width) => clampPanelWidth(width, SIDEBAR_WIDTH_MIN, maxSidebar));
      const maxInspector =
        viewportWidth <= 720
          ? Math.min(INSPECTOR_WIDTH_MAX, viewportWidth * 0.82)
          : Math.min(
              INSPECTOR_WIDTH_MAX,
              viewportWidth - (sidebarCollapsed ? 80 : sidebarWidth) - 340,
            );
      setInspectorWidth((width) =>
        clampPanelWidth(width, INSPECTOR_WIDTH_MIN, maxInspector),
      );
    };
    fitWidths();
    window.addEventListener("resize", fitWidths);
    return () => window.removeEventListener("resize", fitWidths);
  }, [rightDrawerOpen, sidebarCollapsed, sidebarWidth]);

  useEffect(() => {
    if (rightDrawerOpen) {
      if (inspectorCloseTimerRef.current !== null) {
        window.clearTimeout(inspectorCloseTimerRef.current);
        inspectorCloseTimerRef.current = null;
      }
      setInspectorMounted(true);
      return;
    }
    if (!inspectorMounted) return;
    inspectorCloseTimerRef.current = window.setTimeout(() => {
      setInspectorMounted(false);
      inspectorCloseTimerRef.current = null;
    }, PANEL_COLLAPSE_MS);
    return () => {
      if (inspectorCloseTimerRef.current !== null) {
        window.clearTimeout(inspectorCloseTimerRef.current);
        inspectorCloseTimerRef.current = null;
      }
    };
  }, [rightDrawerOpen, inspectorMounted]);

  useEffect(() => {
    const onMouseDown = (event: MouseEvent) => {
      const el = headerMoreRef.current;
      if (el?.open && !el.contains(event.target as Node)) {
        el.open = false;
      }
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape" && headerMoreRef.current?.open) {
        event.preventDefault();
        headerMoreRef.current.open = false;
      }
    };
    window.addEventListener("mousedown", onMouseDown);
    // capture: Esc の生成停止（bubble）より先にメニューを閉じる
    window.addEventListener("keydown", onKeyDown, true);
    return () => {
      window.removeEventListener("mousedown", onMouseDown);
      window.removeEventListener("keydown", onKeyDown, true);
    };
  }, []);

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
        if (useChatStore.getState().config?.ui.languageConfigured === false) {
          return;
        }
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

  const needsLanguageSetup = config?.ui.languageConfigured === false;

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (needsLanguageSetup) return;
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
      }
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, [
    needsLanguageSetup,
    shortcuts.palette,
    shortcuts.newChat,
    shortcuts.toggleSidebar,
    shortcuts.toggleInspector,
    shortcuts.openSettings,
    settingsOpen,
    setCompareMode,
    createSession,
    toggleSidebar,
    toggleRightDrawer,
  ]);

  // Esc は bubble フェーズで最後に受け取る。メニュー・候補・ライトボックス・会話内検索などが
  // Esc を使った場合は preventDefault() しているので、ここでは何もしない。
  useEffect(() => {
    const onEscape = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || e.defaultPrevented || needsLanguageSetup) return;
      if (e.isComposing) return;
      if (paletteOpen) {
        setPaletteOpen(false);
      } else if (settingsOpen) {
        setSettingsOpen(false);
      } else if (compareMode && isCompareRunning) {
        void abortCompare();
      } else if (isStreaming) {
        void abortCurrentSession();
      }
    };
    window.addEventListener("keydown", onEscape);
    return () => window.removeEventListener("keydown", onEscape);
  }, [
    needsLanguageSetup,
    paletteOpen,
    settingsOpen,
    compareMode,
    isCompareRunning,
    isStreaming,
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
      {/* フレームなしウィンドウ用の自前タイトルバー（ドラッグ領域とウィンドウ操作） */}
      <header
        data-tauri-drag-region
        onDoubleClick={() => handleWindowAction("max")}
        className={`flex h-12 shrink-0 items-center justify-between ${
          settingsOpen ? "border-b" : ""
        }`}
        style={{
          backgroundColor: settingsOpen ? "var(--bg-sidebar)" : "var(--bg-app)",
          borderColor: "var(--border-subtle)",
        }}
      >
        {needsLanguageSetup ? (
          <>
            <div
              data-tauri-drag-region
              className="flex min-w-0 flex-1 items-center px-4"
            >
              <span
                data-tauri-drag-region
                className="truncate text-[13.5px] font-semibold tracking-[-0.015em]"
                style={{ color: "var(--text-primary)" }}
              >
                Noah&apos;s Ark
              </span>
            </div>
            <div className="flex h-full shrink-0 items-center">
              <button
                type="button"
                onClick={() => handleWindowAction("min")}
                className={winCtrlCls}
                title={tr(lang, "最小化", "Minimize")}
                aria-label={tr(lang, "最小化", "Minimize")}
              >
                <Minus className="h-3.5 w-3.5" />
              </button>
              <button
                type="button"
                onClick={() => handleWindowAction("max")}
                className={winCtrlCls}
                title={tr(lang, "最大化 / 元に戻す", "Maximize / Restore")}
                aria-label={tr(lang, "最大化 / 元に戻す", "Maximize / Restore")}
              >
                <Square className="h-3 w-3" />
              </button>
              <button
                type="button"
                onClick={() => handleWindowAction("close")}
                className="flex h-full w-11 items-center justify-center text-zinc-400 transition-colors duration-100 hover:bg-rose-600 hover:text-white"
                title={tr(lang, "閉じる", "Close")}
                aria-label={tr(lang, "閉じる", "Close")}
              >
                <X className="h-4 w-4" />
              </button>
            </div>
          </>
        ) : settingsOpen ? (
          <>
            <div
              data-tauri-drag-region
              className="titlebar-settings-sidebar flex h-full w-[240px] shrink-0 items-center border-r px-2.5"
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
                  role="status"
                  className="ml-2 inline-flex items-center gap-1 text-[11px]"
                  style={{ color: "var(--text-muted)" }}
                >
                  <Check className="h-3 w-3 text-emerald-400" />
                  {tr(lang, "保存しました", "Saved")}
                </span>
              )}
            </div>

            <div className="flex h-full shrink-0 items-center">
              <button
                type="button"
                onClick={() => handleWindowAction("min")}
                className={winCtrlCls}
                title={tr(lang, "最小化", "Minimize")}
                aria-label={tr(lang, "最小化", "Minimize")}
              >
                <Minus className="h-3.5 w-3.5" />
              </button>
              <button
                type="button"
                onClick={() => handleWindowAction("max")}
                className={winCtrlCls}
                title={tr(lang, "最大化 / 元に戻す", "Maximize / Restore")}
                aria-label={tr(lang, "最大化 / 元に戻す", "Maximize / Restore")}
              >
                <Square className="h-3 w-3" />
              </button>
              <button
                type="button"
                onClick={() => handleWindowAction("close")}
                className="flex h-full w-11 items-center justify-center text-zinc-400 transition-colors duration-100 hover:bg-rose-600 hover:text-white"
                title={tr(lang, "閉じる", "Close")}
                aria-label={tr(lang, "閉じる", "Close")}
              >
                <X className="h-4 w-4" />
              </button>
            </div>
          </>
        ) : (
          <>
            <div
              ref={sidebarTitlebarRef}
              data-tauri-drag-region
              className="titlebar-app-sidebar flex h-full shrink-0 items-center gap-1.5 overflow-hidden px-3"
              style={
                {
                  width: sidebarCollapsed ? 82 : sidebarWidth,
                  backgroundColor: sidebarCollapsed ? undefined : "var(--bg-sidebar)",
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
                aria-label={tr(
                  lang,
                  `サイドバー切替 (Ctrl+${shortcuts.toggleSidebar.toUpperCase()})`,
                  `Toggle Sidebar (Ctrl+${shortcuts.toggleSidebar.toUpperCase()})`,
                )}
              >
                <PanelLeft className="h-[18px] w-[18px]" />
              </button>
              {sidebarCollapsed && (
                <button
                  type="button"
                  onClick={() => {
                    setCompareMode(false);
                    void createSession();
                  }}
                  className={ghostIconCls}
                  title={tr(
                    lang,
                    `新規チャット (Ctrl+${shortcuts.newChat.toUpperCase()})`,
                    `New Chat (Ctrl+${shortcuts.newChat.toUpperCase()})`,
                  )}
                  aria-label={tr(
                    lang,
                    `新規チャット (Ctrl+${shortcuts.newChat.toUpperCase()})`,
                    `New Chat (Ctrl+${shortcuts.newChat.toUpperCase()})`,
                  )}
                >
                  <SquarePen className="h-[17px] w-[17px]" />
                </button>
              )}
            </div>

            <div
              data-tauri-drag-region
              className="flex min-w-0 flex-1 items-center gap-2.5 px-4"
            >
              <span
                data-tauri-drag-region
                className="truncate text-[14.5px] font-semibold tracking-[-0.015em]"
                style={{ color: "var(--text-primary)" }}
              >
                {compareMode
                  ? tr(lang, "並列比較", "Compare")
                  : (currentSession?.messages.length ?? 0) > 0
                    ? currentSession?.title ?? "Noah's Ark"
                    : "Noah's Ark"}
              </span>

              {currentSession?.temporary && !compareMode && (
                <span
                  className="shrink-0 rounded-full px-2.5 py-0.5 text-[11px] font-medium"
                  style={{
                    backgroundColor: "var(--nav-active-bg)",
                    color: "var(--text-secondary)",
                  }}
                >
                  {tr(lang, "一時チャット", "Temporary")}
                </span>
              )}

              {config?.offlineMode && (
                <span
                  className="shrink-0 rounded-full px-2 py-0.5 text-[10.5px] font-medium text-amber-400"
                  style={{ backgroundColor: "var(--nav-active-bg)" }}
                  title={tr(
                    lang,
                    "オフラインロック中：localhost 以外への通信を止めています",
                    "Offline Lock on: all non-localhost traffic is blocked",
                  )}
                >
                  {tr(lang, "オフラインロック", "Offline Lock")}
                </span>
              )}

              <button
                type="button"
                onClick={() => void refreshModels()}
                className="flex shrink-0 items-center gap-1.5 rounded-full px-2 py-1 text-[11px] font-medium transition-colors duration-100 hover:bg-black/[0.05] dark:hover:bg-white/[0.07]"
                style={{ color: "var(--text-muted)" }}
                title={tr(
                  lang,
                  "クリックで再接続テスト",
                  "Click to test connection",
                )}
              >
                <span
                  className={`h-1.5 w-1.5 rounded-full ${
                    connectionStatus === "connected"
                      ? serverIsSleeping
                        ? "bg-amber-400"
                        : "bg-emerald-400"
                      : connectionStatus === "error"
                        ? "bg-rose-400"
                        : "bg-zinc-500"
                  }`}
                />
                {connectionStatus === "connected"
                  ? serverIsSleeping
                    ? tr(lang, "スリープ中", "Sleeping")
                    : `${lastLatencyMs ?? 0}ms`
                  : connectionStatus === "error"
                    ? tr(lang, "未接続", "Not connected")
                    : tr(lang, "待機", "Idle")}
              </button>
            </div>

              <div className="flex h-full shrink-0 items-center">
              <div className="header-actions flex items-center gap-1 px-2">
                <details ref={headerMoreRef} className="header-more-menu">
                  <summary
                    className={ghostIconCls}
                    title={tr(lang, "その他の操作", "More actions")}
                    aria-label={tr(lang, "その他の操作", "More actions")}
                  >
                    <MoreHorizontal className="h-4 w-4" />
                  </summary>
                  <div className="header-more-popover ui-popover">
                    {!compareMode && currentSession && currentSession.messages.length > 0 && (
                      <>
                        <button
                          type="button"
                          onClick={() => {
                            closeHeaderMore();
                            void handleCopyMarkdown();
                          }}
                        >
                          {exported ? <Check className="h-3.5 w-3.5" /> : <Copy className="h-3.5 w-3.5" />}
                          {tr(lang, "Markdown 形式でコピー", "Copy chat as Markdown")}
                        </button>
                        <button
                          type="button"
                          onClick={() => {
                            closeHeaderMore();
                            handleDownloadJson();
                          }}
                        >
                          <Download className="h-3.5 w-3.5" />
                          {tr(lang, "セッション JSON を保存", "Export session JSON")}
                        </button>
                        <ConfirmButton
                          onConfirm={() => {
                            closeHeaderMore();
                            void clearCurrentSession();
                          }}
                          armedStyle={{ color: "var(--status-error)" }}
                          confirmTitle={tr(
                            lang,
                            "もう一度押すと、このチャットのメッセージをすべて削除します",
                            "Click again to delete every message in this chat",
                          )}
                          confirmLabel={
                            <>
                              <Eraser className="h-3.5 w-3.5" />
                              {tr(lang, "もう一度押して削除", "Click again to clear")}
                            </>
                          }
                        >
                          <Eraser className="h-3.5 w-3.5" />
                          {tr(lang, "メッセージをクリア", "Clear messages")}
                        </ConfirmButton>
                      </>
                    )}
                    <button
                      type="button"
                      onClick={() => {
                        closeHeaderMore();
                        setPaletteOpen(true);
                      }}
                    >
                      <Command className="h-3.5 w-3.5" />
                      {tr(lang, "コマンドパレット", "Command Palette")}
                      <kbd className="ui-kbd ml-auto">Ctrl+K</kbd>
                    </button>
                  </div>
                </details>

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
                  aria-label={tr(
                    lang,
                    "右インスペクターを切り替え (Ctrl+.)",
                    "Toggle Inspector Drawer (Ctrl+.)",
                  )}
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
                aria-label={tr(lang, "最小化", "Minimize")}
              >
                <Minus className="h-3.5 w-3.5" />
              </button>
              <button
                type="button"
                onClick={() => handleWindowAction("max")}
                className={winCtrlCls}
                title={tr(lang, "最大化 / 元に戻す", "Maximize / Restore")}
                aria-label={tr(lang, "最大化 / 元に戻す", "Maximize / Restore")}
              >
                <Square className="h-3 w-3" />
              </button>
              <button
                type="button"
                onClick={() => handleWindowAction("close")}
                className="flex h-full w-11 items-center justify-center text-zinc-400 transition-colors duration-100 hover:bg-rose-600 hover:text-white"
                title={tr(lang, "閉じる", "Close")}
                aria-label={tr(lang, "閉じる", "Close")}
              >
                <X className="h-4 w-4" />
              </button>
            </div>
          </>
        )}
      </header>

      {/* 初回言語選択 または メインワークスペース / 全画面設定ビュー */}
      {needsLanguageSetup ? (
        <LanguageSetupScreen />
      ) : settingsOpen ? (
        <div className="flex min-h-0 flex-1 overflow-hidden select-text">
          <Suspense fallback={<SettingsFallback />}>
            <SettingsModal
              tab={activeSettingsTab}
              onNavigate={navigateSettings}
              onSavedPulse={triggerSavedPulse}
            />
          </Suspense>
        </div>
      ) : (
        <>
          <div className="workspace-layout animate-view-in flex min-h-0 flex-1 overflow-hidden select-text">
            <div
              ref={sidebarShellRef}
              className={`app-sidebar-shell${sidebarCollapsed ? " is-collapsed" : ""}`}
              style={{
                width: sidebarCollapsed ? 0 : sidebarWidth,
                opacity: sidebarCollapsed ? 0 : 1,
                pointerEvents: sidebarCollapsed ? "none" : undefined,
              }}
              aria-hidden={sidebarCollapsed}
              inert={sidebarCollapsed}
            >
              <Sidebar
                width={sidebarWidth}
                onOpenSettings={() => openSettingsAt("general")}
              />
              {!sidebarCollapsed && (
                <ResizeHandle
                  side="left"
                  value={sidebarWidth}
                  min={SIDEBAR_WIDTH_MIN}
                  max={Math.max(
                    SIDEBAR_WIDTH_MIN,
                    Math.min(
                      SIDEBAR_WIDTH_MAX,
                      (typeof window === "undefined" ? 1280 : window.innerWidth) -
                        (rightDrawerOpen ? INSPECTOR_WIDTH_MIN : 0) -
                        340,
                    ),
                  )}
                  lang={lang}
                  onResize={resizeSidebarTo}
                  onResizeEnd={commitSidebarWidth}
                  onNudge={(delta) =>
                    setSidebarWidth((width) =>
                      clampPanelWidth(
                        width + delta,
                        SIDEBAR_WIDTH_MIN,
                        window.innerWidth -
                          (rightDrawerOpen ? INSPECTOR_WIDTH_MIN : 0) -
                          340,
                      ),
                    )
                  }
                  onReset={() => setSidebarWidth(SIDEBAR_WIDTH_DEFAULT)}
                />
              )}
            </div>

            <main className="flex min-w-0 flex-1 flex-col">
              {lastError && (compareMode || !currentSession?.messages.length) && (
                <div className="mx-auto mt-2 w-full max-w-[768px] px-4">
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
                      aria-label={tr(lang, "エラーを閉じる", "Dismiss error")}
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
            <div
              ref={inspectorShellRef}
              className={`right-drawer-shell${rightDrawerOpen ? " is-open" : ""}`}
              style={{
                width: rightDrawerOpen ? inspectorWidth : 0,
                opacity: rightDrawerOpen ? 1 : 0,
                pointerEvents: rightDrawerOpen ? undefined : "none",
              }}
              aria-hidden={!rightDrawerOpen}
              inert={!rightDrawerOpen}
            >
              {inspectorMounted && (
                <Suspense fallback={<DrawerFallback />}>
                  <RightDrawer />
                </Suspense>
              )}
              {rightDrawerOpen && (
                <ResizeHandle
                  side="right"
                  value={inspectorWidth}
                  min={INSPECTOR_WIDTH_MIN}
                  max={Math.max(
                    INSPECTOR_WIDTH_MIN,
                    (typeof window === "undefined" ? 1280 : window.innerWidth) <= 720
                      ? Math.min(
                          INSPECTOR_WIDTH_MAX,
                          (typeof window === "undefined" ? 1280 : window.innerWidth) * 0.82,
                        )
                      : Math.min(
                          INSPECTOR_WIDTH_MAX,
                          (typeof window === "undefined" ? 1280 : window.innerWidth) -
                            (sidebarCollapsed ? 80 : sidebarWidth) -
                            340,
                        ),
                  )}
                  lang={lang}
                  onResize={resizeInspectorTo}
                  onResizeEnd={commitInspectorWidth}
                  onNudge={(delta) =>
                    setInspectorWidth((width) =>
                      clampPanelWidth(
                        width + delta,
                        INSPECTOR_WIDTH_MIN,
                        window.innerWidth <= 720
                          ? Math.min(INSPECTOR_WIDTH_MAX, window.innerWidth * 0.82)
                          : window.innerWidth -
                              (sidebarCollapsed ? 80 : sidebarWidth) -
                              340,
                      ),
                    )
                  }
                  onReset={() => setInspectorWidth(INSPECTOR_WIDTH_DEFAULT)}
                />
              )}
            </div>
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
      <ImageLightbox />
      <NativeContextMenu />
    </div>
  );
}
