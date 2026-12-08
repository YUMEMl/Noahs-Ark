import { open as openDialog } from "@tauri-apps/plugin-dialog";
import {
  Archive,
  BookOpen,
  Check,
  Columns2,
  EyeOff,
  FolderOpen,
  FolderPlus,
  MessageSquare,
  Pencil,
  Pin,
  Search,
  Settings,
  SquarePen,
  Trash2,
  X,
} from "lucide-react";
import { useState } from "react";
import { filterSessions } from "../lib/exportMarkdown";
import { APP_VERSION, resolveLanguage, tr } from "../lib/i18n";
import { useChatStore } from "../store/chatStore";
import type { SessionSummary } from "../types/llm";

interface SidebarProps {
  onOpenSettings: () => void;
}

export function Sidebar({ onOpenSettings }: SidebarProps) {
  const sessions = useChatStore((s) => s.sessions);
  const searchQuery = useChatStore((s) => s.searchQuery);
  const searchFilteredByBackend = useChatStore(
    (s) => s.searchFilteredByBackend,
  );
  const currentSessionId = useChatStore((s) => s.currentSession?.id ?? null);
  const streamingMessages = useChatStore((s) => s.streamingMessages);
  const connectionStatus = useChatStore((s) => s.connectionStatus);
  const compareMode = useChatStore((s) => s.compareMode);
  const config = useChatStore((s) => s.config);
  const isLight = config?.ui.theme === "light";
  const lang = resolveLanguage(config?.ui.language);
  const workspaceDir = config?.workspaceDir ?? "";

  const setSearchQuery = useChatStore((s) => s.setSearchQuery);
  const createSession = useChatStore((s) => s.createSession);
  const createTemporarySession = useChatStore((s) => s.createTemporarySession);
  const switchSession = useChatStore((s) => s.switchSession);
  const renameSession = useChatStore((s) => s.renameSession);
  const togglePinSession = useChatStore((s) => s.togglePinSession);
  const archiveSession = useChatStore((s) => s.archiveSession);
  const deleteSession = useChatStore((s) => s.deleteSession);
  const setCompareMode = useChatStore((s) => s.setCompareMode);
  const setWorkspaceDir = useChatStore((s) => s.setWorkspaceDir);
  const ragIndexPath = useChatStore((s) => s.ragIndexPath);
  const updateRagConfig = useChatStore((s) => s.updateRagConfig);
  const showToast = useChatStore((s) => s.showToast);

  const [editingId, setEditingId] = useState<string | null>(null);
  const [editTitle, setEditTitle] = useState("");
  const [indexingWs, setIndexingWs] = useState(false);

  const workspaceLabel = workspaceDir
    ? workspaceDir.split(/[/\\]/).filter(Boolean).pop() ?? workspaceDir
    : "";

  const handlePickWorkspace = async () => {
    try {
      const selected = await openDialog({ directory: true, multiple: false });
      if (typeof selected === "string" && selected) {
        await setWorkspaceDir(selected);
      }
    } catch {
      // ダイアログキャンセル・非 Tauri 環境は無視
    }
  };

  const handleIndexWorkspaceRag = async () => {
    if (!workspaceDir || indexingWs) return;
    setIndexingWs(true);
    try {
      await ragIndexPath(workspaceDir);
      if (config && !config.rag.enabled) {
        await updateRagConfig({ ...config.rag, enabled: true });
      }
    } catch (err) {
      useChatStore.setState({
        lastError: tr(
          lang,
          `RAG 登録失敗: ${err instanceof Error ? err.message : String(err)}`,
          `RAG indexing failed: ${err instanceof Error ? err.message : String(err)}`,
        ),
      });
    } finally {
      setIndexingWs(false);
    }
  };

  const filtered = searchFilteredByBackend
    ? sessions
    : filterSessions(sessions, searchQuery);
  const pinnedList = filtered.filter((s) => s.pinned);
  const regularList = filtered.filter((s) => !s.pinned);

  const startRename = (id: string, currentTitle: string) => {
    setEditingId(id);
    setEditTitle(currentTitle);
  };

  const commitRename = async () => {
    if (!editingId) return;
    const trimmed = editTitle.trim();
    if (trimmed) {
      await renameSession(editingId, trimmed);
    }
    setEditingId(null);
  };

  const navBtnCls = (active = false) =>
    `flex w-full items-center gap-2 rounded-lg px-2.5 py-1.5 text-[12.5px] transition-colors duration-100 ${
      active
        ? isLight
          ? "bg-black/[0.07] font-medium text-zinc-950"
          : "bg-white/[0.08] font-medium text-zinc-100"
        : isLight
          ? "text-zinc-600 hover:bg-black/[0.04] hover:text-zinc-950"
          : "text-zinc-400 hover:bg-white/[0.05] hover:text-zinc-100"
    }`;

  const renderSessionRow = (session: SessionSummary) => {
    const active = !compareMode && session.id === currentSessionId;
    const streaming =
      session.isStreaming || Boolean(streamingMessages[session.id]);
    const isEditing = editingId === session.id;

    return (
      <li key={session.id}>
        <div
          className={`group flex items-center justify-between rounded-lg px-2.5 py-1.5 transition-colors duration-100 ${
            active
              ? "font-medium"
              : isLight
                ? "text-zinc-700 hover:bg-black/[0.04]"
                : "text-zinc-400 hover:bg-white/[0.045] hover:text-zinc-200"
          }`}
          style={
            active
              ? {
                  backgroundColor: "var(--nav-active-bg)",
                  color: "var(--nav-active-text)",
                }
              : undefined
          }
        >
          {isEditing ? (
            <div className="flex min-w-0 flex-1 items-center gap-1">
              <input
                type="text"
                value={editTitle}
                onChange={(e) => setEditTitle(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter") void commitRename();
                  if (e.key === "Escape") setEditingId(null);
                }}
                autoFocus
                className="min-w-0 flex-1 rounded border border-white/25 bg-black/40 px-1.5 py-0.5 text-xs text-white outline-none"
              />
              <button
                type="button"
                onClick={() => void commitRename()}
                className="p-0.5 text-emerald-300 hover:text-white"
                aria-label="Save title"
              >
                <Check className="h-3.5 w-3.5" />
              </button>
            </div>
          ) : (
            <>
              <button
                type="button"
                onClick={() => {
                  setCompareMode(false);
                  void switchSession(session.id);
                }}
                className="flex min-w-0 flex-1 items-center gap-2 text-left"
              >
                {session.temporary ? (
                  <EyeOff className="h-3.5 w-3.5 shrink-0 text-amber-400" />
                ) : session.pinned ? (
                  <Pin className="h-3 w-3 shrink-0 text-amber-400" />
                ) : (
                  <MessageSquare
                    className="h-3.5 w-3.5 shrink-0"
                    style={{
                      color: active ? "var(--accent)" : "var(--text-muted)",
                    }}
                  />
                )}
                <span className="truncate text-[12.5px]">{session.title}</span>
                {streaming && (
                  <span
                    className="h-1.5 w-1.5 shrink-0 rounded-full"
                    style={{ backgroundColor: "var(--accent)" }}
                    title={tr(lang, "生成中", "Generating")}
                  />
                )}
              </button>

              <div className="ml-1 flex shrink-0 items-center gap-0.5 opacity-0 transition-opacity duration-100 group-hover:opacity-100">
                <button
                  type="button"
                  onClick={(e) => {
                    e.stopPropagation();
                    void togglePinSession(session.id);
                  }}
                  className="rounded p-1 transition-colors duration-100 hover:bg-black/10 hover:text-amber-400 dark:hover:bg-white/10"
                  style={{ color: "var(--text-muted)" }}
                  title={
                    session.pinned
                      ? tr(lang, "ピン解除", "Unpin")
                      : tr(lang, "ピン留め", "Pin")
                  }
                  aria-label="Toggle pin"
                >
                  <Pin className="h-3 w-3" />
                </button>
                {!session.temporary && (
                  <button
                    type="button"
                    onClick={(e) => {
                      e.stopPropagation();
                      void archiveSession(session.id, true);
                      showToast(
                        tr(
                          lang,
                          `「${session.title}」をアーカイブしました`,
                          `Archived "${session.title}"`,
                        ),
                        "info",
                      );
                    }}
                    className="rounded p-1 transition-colors duration-100 hover:bg-black/10 dark:hover:bg-white/10"
                    style={{ color: "var(--text-muted)" }}
                    title={tr(lang, "アーカイブ", "Archive")}
                    aria-label="Archive session"
                  >
                    <Archive className="h-3 w-3" />
                  </button>
                )}
                <button
                  type="button"
                  onClick={(e) => {
                    e.stopPropagation();
                    startRename(session.id, session.title);
                  }}
                  className="rounded p-1 transition-colors duration-100 hover:bg-black/10 dark:hover:bg-white/10"
                  style={{ color: "var(--text-muted)" }}
                  title={tr(lang, "名前変更", "Rename")}
                  aria-label="Rename session"
                >
                  <Pencil className="h-3 w-3" />
                </button>
                <button
                  type="button"
                  onClick={(e) => {
                    e.stopPropagation();
                    void deleteSession(session.id);
                  }}
                  className="rounded p-1 transition-colors duration-100 hover:bg-black/10 hover:text-rose-400 dark:hover:bg-white/10"
                  style={{ color: "var(--text-muted)" }}
                  title={tr(lang, "削除", "Delete")}
                  aria-label="Delete session"
                >
                  <Trash2 className="h-3 w-3" />
                </button>
              </div>
            </>
          )}
        </div>
      </li>
    );
  };

  return (
    <aside
      className="flex h-full w-[240px] shrink-0 flex-col border-r"
      style={{
        backgroundColor: "var(--bg-sidebar)",
        borderColor: "var(--border-subtle)",
      }}
    >
      {/* Primary New Chat CTA + compact quick modes (Ollama / Claude / Linear craft) */}
      <div className="space-y-2 px-3 pb-2.5 pt-3">
        <button
          type="button"
          onClick={() => {
            setCompareMode(false);
            void createSession();
          }}
          className={`flex h-9 w-full items-center justify-between rounded-xl border px-3 text-[12.5px] font-medium transition-colors duration-100 ${
            isLight
              ? "border-black/10 bg-white text-zinc-900 shadow-sm hover:bg-zinc-50"
              : "border-white/[0.09] bg-white/[0.045] text-zinc-100 hover:bg-white/[0.08]"
          }`}
        >
          <span className="flex items-center gap-2">
            <SquarePen className="h-3.5 w-3.5" />
            {tr(lang, "新規チャット", "New Chat")}
          </span>
          <kbd className="ui-kbd text-[9.5px] opacity-70">
            Ctrl+{(config?.ui.shortcuts?.newChat ?? "n").toUpperCase()}
          </kbd>
        </button>

        <div className="grid grid-cols-2 gap-1.5">
          <button
            type="button"
            onClick={() => void createTemporarySession()}
            className={`flex h-7 items-center justify-center gap-1.5 rounded-lg border text-[11.5px] transition-colors duration-100 ${
              isLight
                ? "border-black/[0.07] bg-black/[0.02] text-zinc-600 hover:bg-black/[0.05] hover:text-zinc-900"
                : "border-white/[0.06] bg-white/[0.02] text-zinc-400 hover:bg-white/[0.06] hover:text-zinc-100"
            }`}
          >
            <EyeOff className="h-3 w-3 shrink-0" />
            <span className="truncate">{tr(lang, "一時", "Temp")}</span>
          </button>
          <button
            type="button"
            onClick={() => setCompareMode(!compareMode)}
            className={`flex h-7 items-center justify-center gap-1.5 rounded-lg border text-[11.5px] transition-colors duration-100 ${
              compareMode
                ? "border-[var(--accent-border)] bg-[var(--accent-soft)] font-medium text-[var(--text-primary)]"
                : isLight
                  ? "border-black/[0.07] bg-black/[0.02] text-zinc-600 hover:bg-black/[0.05] hover:text-zinc-900"
                  : "border-white/[0.06] bg-white/[0.02] text-zinc-400 hover:bg-white/[0.06] hover:text-zinc-100"
            }`}
          >
            <Columns2 className="h-3 w-3 shrink-0" />
            <span className="truncate">{tr(lang, "並列比較", "Compare")}</span>
          </button>
        </div>

        {/* Workspace Folder Pill */}
        {workspaceDir ? (
          <div
            className={`group flex items-center justify-between gap-1 rounded-lg border px-2.5 py-1.5 text-[11.5px] ${
              isLight
                ? "border-black/[0.07] bg-black/[0.025] text-zinc-800"
                : "border-white/[0.07] bg-white/[0.03] text-zinc-200"
            }`}
            title={tr(
              lang,
              `作業フォルダ: ${workspaceDir}`,
              `Workspace: ${workspaceDir}`,
            )}
          >
            <button
              type="button"
              onClick={() => void handlePickWorkspace()}
              className="flex min-w-0 flex-1 items-center gap-2 text-left"
            >
              <FolderOpen className="h-3.5 w-3.5 shrink-0 text-amber-400/80" />
              <span className="truncate font-medium">{workspaceLabel}</span>
            </button>
            <button
              type="button"
              onClick={() => void handleIndexWorkspaceRag()}
              disabled={indexingWs}
              className="rounded p-1 text-zinc-400 hover:bg-white/10 hover:text-emerald-400 disabled:opacity-40"
              title={tr(
                lang,
                "このプロジェクトをローカル RAG へ登録＆有効化",
                "Index this workspace into Local RAG and enable",
              )}
              aria-label="Index workspace to RAG"
            >
              <BookOpen className="h-3 w-3" />
            </button>
            <button
              type="button"
              onClick={() => void setWorkspaceDir("")}
              className="rounded p-1 text-zinc-500 hover:bg-white/10 hover:text-rose-400"
              title={tr(lang, "プロジェクト紐付けを解除", "Unlink workspace")}
              aria-label="Clear workspace"
            >
              <X className="h-3 w-3" />
            </button>
          </div>
        ) : (
          <button
            type="button"
            onClick={() => void handlePickWorkspace()}
            className={navBtnCls(false)}
          >
            <FolderPlus className="h-3.5 w-3.5 text-zinc-400" />
            {tr(lang, "ワークスペースを開く", "Open Workspace")}
          </button>
        )}

        <div className="relative pt-0.5">
          <Search className="pointer-events-none absolute left-2.5 top-[10px] h-3.5 w-3.5 text-zinc-500" />
          <input
            type="text"
            value={searchQuery}
            onChange={(e) => void setSearchQuery(e.target.value)}
            placeholder={tr(lang, "チャットを検索...", "Search chats...")}
            className={`w-full rounded-lg border py-1.5 pl-8 pr-7 text-xs outline-none transition ${
              isLight
                ? "border-black/[0.08] bg-white text-zinc-800 placeholder-zinc-400 focus:border-black/20"
                : "border-white/[0.06] bg-white/[0.03] text-zinc-200 placeholder-zinc-500 focus:border-white/15 focus:bg-white/[0.055]"
            }`}
          />
          {searchQuery && (
            <button
              type="button"
              onClick={() => void setSearchQuery("")}
              className="absolute right-2 top-[9px] text-zinc-500 hover:text-zinc-200"
              aria-label="Clear search"
            >
              <X className="h-3.5 w-3.5" />
            </button>
          )}
        </div>
      </div>

      {/* セクション分離チャット一覧 */}
      <div className="flex-1 overflow-y-auto px-2.5 pb-2">
        {filtered.length === 0 ? (
          <p className="px-3 py-6 text-center text-xs text-zinc-500">
            {tr(lang, "一致するチャットがありません", "No matching chats")}
          </p>
        ) : (
          <div className="space-y-3">
            {pinnedList.length > 0 && (
              <div>
                <div className="px-2 pb-1 text-[10.5px] font-medium uppercase tracking-wider text-zinc-500">
                  {tr(lang, "ピン留め", "Pinned")}
                </div>
                <ul className="space-y-0.5">
                  {pinnedList.map(renderSessionRow)}
                </ul>
              </div>
            )}

            <div>
              <div className="px-2 pb-1 text-[10.5px] font-medium uppercase tracking-wider text-zinc-500">
                {tr(lang, "チャット", "Recent")}
              </div>
              <ul className="space-y-0.5">
                {regularList.map(renderSessionRow)}
              </ul>
            </div>
          </div>
        )}
      </div>

      {/* Footer with Settings + Version */}
      <div
        className="border-t p-2.5"
        style={{ borderColor: "var(--border-subtle)" }}
      >
        <button
          type="button"
          onClick={onOpenSettings}
          className={`flex w-full items-center gap-2 rounded-lg px-2.5 py-2 text-xs font-medium transition-colors duration-100 ${
            isLight
              ? "text-zinc-700 hover:bg-black/[0.05] hover:text-zinc-950"
              : "text-zinc-300 hover:bg-white/[0.06] hover:text-zinc-100"
          }`}
          title={tr(lang, "設定 (Ctrl+,)", "Settings (Ctrl+,)")}
        >
          <Settings className="h-3.5 w-3.5 shrink-0" />
          <span className="truncate">{tr(lang, "設定", "Settings")}</span>
          <span
            className="ml-auto font-mono text-[10px]"
            style={{ color: "var(--text-muted)" }}
          >
            v{APP_VERSION}
          </span>
          <span
            className={`h-1.5 w-1.5 shrink-0 rounded-full ${
              connectionStatus === "connected"
                ? "bg-emerald-400"
                : connectionStatus === "error"
                  ? "bg-rose-400"
                  : "bg-zinc-600"
            }`}
          />
        </button>
      </div>
    </aside>
  );
}
