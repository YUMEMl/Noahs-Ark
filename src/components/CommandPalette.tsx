import { open as openDialog } from "@tauri-apps/plugin-dialog";
import {
  BookOpen,
  Columns2,
  Cpu,
  EyeOff,
  FolderOpen,
  MessageSquare,
  Minimize2,
  Moon,
  Plus,
  Radar,
  RefreshCw,
  Route,
  Search,
  Settings,
  Sun,
} from "lucide-react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { filterSessions } from "../lib/exportMarkdown";
import { resolveLanguage, tr } from "../lib/i18n";
import { useChatStore } from "../store/chatStore";
import { DEFAULT_AUTO_ROUTER_CONFIG } from "../types/llm";

interface CommandPaletteProps {
  open: boolean;
  onClose: () => void;
  onOpenSettings: () => void;
}

interface PaletteEntry {
  id: string;
  section: "Actions" | "Models" | "Sessions";
  label: string;
  meta?: string;
  icon: ReactNode;
  run: () => void;
}

export function CommandPalette({
  open,
  onClose,
  onOpenSettings,
}: CommandPaletteProps) {
  const [query, setQuery] = useState("");
  const [activeIndex, setActiveIndex] = useState(0);

  const sessions = useChatStore((s) => s.sessions);
  const models = useChatStore((s) => s.models);
  const config = useChatStore((s) => s.config);
  const compareMode = useChatStore((s) => s.compareMode);
  const createSession = useChatStore((s) => s.createSession);
  const createTemporarySession = useChatStore((s) => s.createTemporarySession);
  const switchSession = useChatStore((s) => s.switchSession);
  const setModel = useChatStore((s) => s.setModel);
  const refreshModels = useChatStore((s) => s.refreshModels);
  const updateUiPreferences = useChatStore((s) => s.updateUiPreferences);
  const updateRagConfig = useChatStore((s) => s.updateRagConfig);
  const setRouterConfig = useChatStore((s) => s.setRouterConfig);
  const setCompareMode = useChatStore((s) => s.setCompareMode);
  const setWorkspaceDir = useChatStore((s) => s.setWorkspaceDir);
  const openRightDrawerTab = useChatStore((s) => s.openRightDrawerTab);
  const autoDiscoverAndConnect = useChatStore((s) => s.autoDiscoverAndConnect);
  const compactSession = useChatStore((s) => s.compactSession);
  const currentSession = useChatStore((s) => s.currentSession);

  useEffect(() => {
    if (open) {
      setQuery("");
      setActiveIndex(0);
    }
  }, [open]);

  // 矢印キーで動かした選択が、一覧の外に出たら追いかけてスクロールする
  // （マウスで項目に乗ったときは動かさない。キー操作と入力のときだけ）
  const listRef = useRef<HTMLDivElement>(null);
  const followSelectionRef = useRef(false);
  useEffect(() => {
    const list = listRef.current;
    if (!open || !list || !followSelectionRef.current) return;
    followSelectionRef.current = false;
    if (activeIndex === 0) {
      list.scrollTop = 0; // 先頭のときは見出しも見せる
      return;
    }
    list
      .querySelector<HTMLElement>(`[data-index="${activeIndex}"]`)
      ?.scrollIntoView({ block: "nearest" });
  }, [open, activeIndex, query]);

  if (!open) return null;

  const isLight = config?.ui.theme === "light";
  const lang = resolveLanguage(config?.ui.language);
  const q = query.trim().toLowerCase();

  const runAndClose = (fn: () => void) => {
    setQuery("");
    onClose();
    fn();
  };

  const baseActions: PaletteEntry[] = [
    {
      id: "act-new",
      section: "Actions",
      label: tr(lang, "新規チャットを作成", "New chat"),
      meta: "Ctrl+N",
      icon: <Plus className="h-4 w-4 text-zinc-400" />,
      run: () => {
        setCompareMode(false);
        void createSession();
      },
    },
    {
      id: "act-temp",
      section: "Actions",
      label: tr(lang, "一時チャットを開く（履歴に残らない）", "Open a temporary chat (not saved)"),
      icon: <EyeOff className="h-4 w-4 text-zinc-400" />,
      run: () => {
        setCompareMode(false);
        void createTemporarySession();
      },
    },
    ...(currentSession && currentSession.messages.length >= 4
      ? [
          {
            id: "act-compact",
            section: "Actions" as const,
            label: tr(
              lang,
              "会話コンテキストを圧縮 (要約)",
              "Compact conversation context (summarize)",
            ),
            meta: tr(
              lang,
              `${currentSession.messages.length} 件`,
              `${currentSession.messages.length} messages`,
            ),
            icon: <Minimize2 className="h-4 w-4 text-zinc-400" />,
            run: () => void compactSession(4),
          },
        ]
      : []),
    {
      id: "act-discover",
      section: "Actions",
      label: tr(
        lang,
        "起動中のローカルサーバーを探して接続",
        "Find and connect to a running local server",
      ),
      icon: <Radar className="h-4 w-4 text-[var(--success)]" />,
      run: () => void autoDiscoverAndConnect(),
    },
    {
      id: "act-auto-router",
      section: "Actions",
      label: tr(
        lang,
        `自動振り分けを${config?.router?.enabled ? "オフ" : "オン"}にする`,
        `Turn auto routing ${config?.router?.enabled ? "off" : "on"}`,
      ),
      meta: config?.router?.model ?? DEFAULT_AUTO_ROUTER_CONFIG.model,
      icon: <Route className="h-4 w-4 text-zinc-400" />,
      run: () => {
        if (!config) return;
        const cur = config.router ?? DEFAULT_AUTO_ROUTER_CONFIG;
        void setRouterConfig({ ...cur, enabled: !cur.enabled });
      },
    },
    {
      id: "act-workspace",
      section: "Actions",
      label: tr(
        lang,
        "プロジェクト作業フォルダを選択",
        "Select project workspace folder",
      ),
      meta: config?.workspaceDir
        ? tr(lang, "変更", "Change")
        : tr(lang, "未設定", "Not set"),
      icon: <FolderOpen className="h-4 w-4 text-zinc-400" />,
      run: () => {
        void openDialog({ directory: true, multiple: false })
          .then((dir) => {
            if (typeof dir === "string" && dir) void setWorkspaceDir(dir);
          })
          .catch(() => {});
      },
    },
    {
      id: "act-rag",
      section: "Actions",
      label: tr(
        lang,
        `RAG を${config?.rag.enabled ? "オフ" : "オン"}にする`,
        `Turn RAG ${config?.rag.enabled ? "off" : "on"}`,
      ),
      icon: <BookOpen className="h-4 w-4 text-zinc-400" />,
      run: () => {
        if (!config) return;
        void updateRagConfig({ ...config.rag, enabled: !config.rag.enabled });
      },
    },
    {
      id: "act-compare",
      section: "Actions",
      label: compareMode
        ? tr(lang, "通常チャットへ戻る", "Return to normal chat")
        : tr(lang, "並列比較を開く", "Open compare"),
      icon: <Columns2 className="h-4 w-4 text-zinc-400" />,
      run: () => setCompareMode(!compareMode),
    },
    {
      id: "act-server",
      section: "Actions",
      label: tr(lang, "インスペクターのサーバータブを開く", "Open the inspector's server tab"),
      icon: <Cpu className="h-4 w-4 text-zinc-400" />,
      run: () => void openRightDrawerTab("server"),
    },
    {
      id: "act-models",
      section: "Actions",
      label: tr(
        lang,
        "モデル一覧を更新",
        "Refresh models",
      ),
      icon: <RefreshCw className="h-4 w-4 text-zinc-400" />,
      run: () => void refreshModels(),
    },
    {
      id: "act-theme",
      section: "Actions",
      label: tr(
        lang,
        `テーマを切り替える（現在: ${config?.ui.theme === "midnight" ? "ミッドナイト" : isLight ? "ライト" : "ダーク"}）`,
        `Switch theme (current: ${config?.ui.theme === "midnight" ? "Midnight" : isLight ? "Light" : "Dark"})`,
      ),
      icon: isLight ? (
        <Moon className="h-4 w-4 text-zinc-500" />
      ) : (
        <Sun className="h-4 w-4 text-zinc-400" />
      ),
      run: () => {
        if (!config) return;
        const nextTheme =
          config.ui.theme === "dark"
            ? "midnight"
            : config.ui.theme === "midnight"
              ? "light"
              : "dark";
        void updateUiPreferences({
          ...config.ui,
          theme: nextTheme,
        });
      },
    },
    {
      id: "act-settings",
      section: "Actions",
      label: tr(
        lang,
        "設定を開く",
        "Open settings",
      ),
      meta: "Ctrl+,",
      icon: <Settings className="h-4 w-4 text-zinc-400" />,
      run: onOpenSettings,
    },
  ];
  const actions = baseActions.filter((a) => !q || a.label.toLowerCase().includes(q));

  const modelEntries: PaletteEntry[] = models
    .filter((m) => !q || m.toLowerCase().includes(q))
    .slice(0, 6)
    .map((m) => ({
      id: `model-${m}`,
      section: "Models",
      label: m,
      meta: tr(lang, "モデル切替", "Switch model"),
      icon: <Cpu className="h-3.5 w-3.5 text-zinc-400" />,
      run: () => void setModel(m),
    }));

  const sessionEntries: PaletteEntry[] = filterSessions(sessions, query)
    .slice(0, 8)
    .map((s) => ({
      id: `sess-${s.id}`,
      section: "Sessions",
      label: s.title,
      meta: tr(lang, `${s.messageCount} 件`, `${s.messageCount} messages`),
      icon: <MessageSquare className="h-3.5 w-3.5 text-zinc-500" />,
      run: () => {
        setCompareMode(false);
        void switchSession(s.id);
      },
    }));

  const allEntries = [...actions, ...modelEntries, ...sessionEntries];
  const clampedIdx = Math.min(activeIndex, Math.max(0, allEntries.length - 1));

  const handleKeyDown = (e: React.KeyboardEvent<HTMLInputElement>) => {
    if (e.key === "ArrowDown" && allEntries.length > 0) {
      e.preventDefault();
      followSelectionRef.current = true;
      setActiveIndex((i) => (i + 1) % allEntries.length);
    } else if (e.key === "ArrowUp" && allEntries.length > 0) {
      e.preventDefault();
      followSelectionRef.current = true;
      setActiveIndex((i) => (i - 1 + allEntries.length) % allEntries.length);
    } else if (e.key === "Enter" && allEntries[clampedIdx]) {
      e.preventDefault();
      runAndClose(allEntries[clampedIdx].run);
    }
  };

  let lastSection = "";

  return (
    <div
      className="fixed inset-0 z-50 flex items-start justify-center bg-black/55 pt-20"
      onClick={onClose}
    >
      <div
        className="animate-popover-top w-full max-w-lg overflow-hidden rounded-lg border"
        style={{
          backgroundColor: "var(--bg-elevated)",
          borderColor: "var(--border-strong)",
          color: "var(--text-primary)",
        }}
        onClick={(e) => e.stopPropagation()}
      >
        <div
          className="flex items-center gap-2 border-b px-4 py-3"
          style={{ borderColor: "var(--border-subtle)" }}
        >
          <Search className="h-4 w-4 text-zinc-400" />
          <input
            type="text"
            value={query}
            onChange={(e) => {
              setQuery(e.target.value);
              setActiveIndex(0);
              followSelectionRef.current = true;
            }}
            onKeyDown={handleKeyDown}
            role="combobox"
            aria-expanded="true"
            aria-controls="command-palette-list"
            aria-activedescendant={
              allEntries[clampedIdx] ? `cmd-${allEntries[clampedIdx].id}` : undefined
            }
            placeholder={tr(
              lang,
              "コマンドやチャットを検索",
              "Search commands and chats",
            )}
            autoFocus
            className="flex-1 bg-transparent text-sm placeholder-zinc-500 outline-none"
          />
          <span
            className={`rounded px-1.5 py-0.5 font-mono text-[10px] ${
              isLight
                ? "bg-zinc-100 text-zinc-500"
                : "bg-white/[0.07] text-zinc-400"
            }`}
          >
            ESC
          </span>
        </div>

        <div
          ref={listRef}
          id="command-palette-list"
          role="listbox"
          className="max-h-96 overflow-y-auto p-2 text-xs"
        >
          {allEntries.length === 0 ? (
            <p className="px-3 py-6 text-center text-zinc-500">
              {tr(lang, "一致する項目がありません", "No matching items")}
            </p>
          ) : (
            allEntries.map((entry, idx) => {
              const showHeader = entry.section !== lastSection;
              lastSection = entry.section;
              const isSelected = idx === clampedIdx;

              return (
                <div key={entry.id}>
                  {showHeader && (
                    <div className="mt-1.5 px-2 py-1 text-[11px] font-medium text-zinc-500 first:mt-0">
                      {entry.section === "Actions"
                        ? tr(lang, "操作", "Actions")
                        : entry.section === "Models"
                          ? tr(lang, "モデル", "Models")
                          : tr(lang, "チャット", "Chats")}
                    </div>
                  )}
                  <button
                    type="button"
                    id={`cmd-${entry.id}`}
                    role="option"
                    aria-selected={isSelected}
                    data-index={idx}
                    tabIndex={-1}
                    onMouseEnter={() => setActiveIndex(idx)}
                    onClick={() => runAndClose(entry.run)}
                    className={`flex w-full items-center justify-between gap-2 rounded-lg px-2.5 py-2 text-left transition ${
                      isSelected
                        ? isLight
                          ? "bg-black/[0.08] font-medium"
                          : "bg-white/[0.1] font-medium"
                        : isLight
                          ? "hover:bg-black/[0.04]"
                          : "hover:bg-white/[0.05]"
                    }`}
                  >
                    <span className="flex min-w-0 items-center gap-2">
                      {entry.icon}
                      <span className="truncate">{entry.label}</span>
                    </span>
                    {entry.meta && (
                      <span className="shrink-0 font-mono text-[10px] text-zinc-500">
                        {entry.meta}
                      </span>
                    )}
                  </button>
                </div>
              );
            })
          )}
        </div>
      </div>
    </div>
  );
}
