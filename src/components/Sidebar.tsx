import { open as openDialog } from "@tauri-apps/plugin-dialog";
import {
  Archive,
  BookOpen,
  Check,
  Columns2,
  EyeOff,
  FolderOpen,
  FolderPlus,
  MoreHorizontal,
  Pencil,
  Pin,
  Search,
  Settings,
  SquarePen,
  Trash2,
  X,
} from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { filterSessions } from "../lib/exportMarkdown";
import { APP_VERSION, resolveLanguage, tr } from "../lib/i18n";
import { useChatStore } from "../store/chatStore";
import { ConfirmButton } from "./ui/ConfirmButton";
import type { SessionSummary } from "../types/llm";

interface SidebarProps {
  onOpenSettings: () => void;
  width?: number;
}

export function Sidebar({ onOpenSettings, width = 240 }: SidebarProps) {
  const sessions = useChatStore((s) => s.sessions);
  const searchQuery = useChatStore((s) => s.searchQuery);
  const searchFilteredByBackend = useChatStore(
    (s) => s.searchFilteredByBackend,
  );
  const currentSessionId = useChatStore((s) => s.currentSession?.id ?? null);
  const streamingMessages = useChatStore((s) => s.streamingMessages);
  const compareMode = useChatStore((s) => s.compareMode);
  const [moreOpen, setMoreOpen] = useState(false);
  const moreRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!moreOpen) return;
    const onPointer = (e: PointerEvent) => {
      if (!moreRef.current?.contains(e.target as Node)) setMoreOpen(false);
    };
    // Esc はメニューを閉じるだけにして、生成停止などアプリ側の Esc には渡さない
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.preventDefault();
      setMoreOpen(false);
    };
    window.addEventListener("pointerdown", onPointer, true);
    window.addEventListener("keydown", onKey, true);
    return () => {
      window.removeEventListener("pointerdown", onPointer, true);
      window.removeEventListener("keydown", onKey, true);
    };
  }, [moreOpen]);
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
  // 各チャット行の「…」メニュー（右クリックでも開く）。サイドバーは overflow: hidden のため fixed で置く
  const [rowMenu, setRowMenu] = useState<{ id: string; x: number; y: number } | null>(null);
  const rowMenuRef = useRef<HTMLDivElement | null>(null);
  useEffect(() => {
    if (!rowMenu) return;
    const onPointer = (e: PointerEvent) => {
      const el = e.target as Element | null;
      // 「…」ボタン自身はトグルに任せる（ここで閉じると、直後のクリックで開き直してしまう）
      if (el?.closest?.("[data-row-menu-trigger]")) return;
      if (!rowMenuRef.current?.contains(el as Node)) setRowMenu(null);
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.preventDefault();
      setRowMenu(null);
    };
    const onScroll = () => setRowMenu(null);
    window.addEventListener("pointerdown", onPointer, true);
    window.addEventListener("keydown", onKey, true);
    window.addEventListener("resize", onScroll);
    window.addEventListener("wheel", onScroll, { passive: true });
    return () => {
      window.removeEventListener("pointerdown", onPointer, true);
      window.removeEventListener("keydown", onKey, true);
      window.removeEventListener("resize", onScroll);
      window.removeEventListener("wheel", onScroll);
    };
  }, [rowMenu]);
  const openRowMenu = (id: string, x: number, y: number) => {
    const MENU_W = 176;
    const MENU_H = 150;
    setRowMenu({
      id,
      x: Math.max(8, Math.min(x, window.innerWidth - MENU_W - 8)),
      y: y + MENU_H > window.innerHeight - 8 ? Math.max(8, y - MENU_H) : y,
    });
  };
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
      const report = await ragIndexPath(workspaceDir);
      const turnedOn = Boolean(config && !config.rag.enabled);
      if (config && turnedOn) {
        await updateRagConfig({ ...config.rag, enabled: true });
      }
      showToast(
        turnedOn
          ? tr(
              lang,
              `${report.filesIndexed} 件のファイルを RAG に登録し、RAG をオンにしました`,
              `Indexed ${report.filesIndexed} files and turned on RAG`,
            )
          : tr(
              lang,
              `${report.filesIndexed} 件のファイルを RAG に登録しました`,
              `Indexed ${report.filesIndexed} files for RAG`,
            ),
        "success",
      );
    } catch (err) {
      useChatStore
        .getState()
        .showError("RAG に登録できませんでした", "Couldn't index the folder for RAG", err);
    } finally {
      setIndexingWs(false);
    }
  };

  const filtered = searchFilteredByBackend
    ? sessions
    : filterSessions(sessions, searchQuery);
  const pinnedList = filtered.filter((s) => s.pinned);
  // 最後にやり取りした時刻で分ける。作成日だと、昔作って今日続けたチャットが「それ以前」に沈む
  const lastActivity = (s: (typeof filtered)[number]) =>
    Date.parse(s.updatedAt || s.createdAt);
  const regularList = filtered.filter((s) => !s.pinned);
  if (!searchQuery.trim()) {
    regularList.sort((a, b) => {
      const ta = lastActivity(a);
      const tb = lastActivity(b);
      if (Number.isNaN(ta) || Number.isNaN(tb)) return 0;
      return tb - ta;
    });
  }

  // ピン留めしていないチャットを日付ごとに分ける
  const now = new Date();
  const startOfToday = new Date(
    now.getFullYear(),
    now.getMonth(),
    now.getDate(),
  ).getTime();
  const msDay = 24 * 60 * 60 * 1000;
  const dateGroups: { key: string; label: string; items: SessionSummary[] }[] = [
    { key: "today", label: tr(lang, "今日", "Today"), items: [] },
    { key: "yesterday", label: tr(lang, "昨日", "Yesterday"), items: [] },
    { key: "week", label: tr(lang, "過去 7 日", "Previous 7 days"), items: [] },
    { key: "older", label: tr(lang, "それ以前", "Older"), items: [] },
  ];
  for (const s of regularList) {
    const ts = lastActivity(s);
    if (Number.isNaN(ts) || ts >= startOfToday) {
      dateGroups[0].items.push(s);
    } else if (ts >= startOfToday - msDay) {
      dateGroups[1].items.push(s);
    } else if (ts >= startOfToday - 7 * msDay) {
      dateGroups[2].items.push(s);
    } else {
      dateGroups[3].items.push(s);
    }
  }
  const visibleDateGroups = dateGroups.filter((g) => g.items.length > 0);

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

  const renderSessionRow = (session: SessionSummary) => {
    const active = !compareMode && session.id === currentSessionId;
    const streaming =
      session.isStreaming || Boolean(streamingMessages[session.id]);
    const isEditing = editingId === session.id;

    return (
      <li
        key={session.id}
        onContextMenu={(e) => {
          if (isEditing) return;
          e.preventDefault();
          openRowMenu(session.id, e.clientX, e.clientY);
        }}
      >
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
                  if (e.key === "Escape") {
                    e.preventDefault();
                    setEditingId(null);
                  }
                }}
                autoFocus
                className="min-w-0 flex-1 rounded border px-1.5 py-0.5 text-xs outline-none"
                style={{
                  backgroundColor: "var(--bg-input)",
                  borderColor: "var(--accent-border)",
                  color: "var(--text-primary)",
                }}
              />
              <button
                type="button"
                onClick={() => void commitRename()}
                className="p-0.5 hover:opacity-80"
                style={{ color: "var(--activity-success)" }}
                aria-label={tr(lang, "名前を保存", "Save name")}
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
                  <EyeOff className="h-3.5 w-3.5 shrink-0 text-[var(--warning)]" />
                ) : session.pinned ? (
                  <Pin
                    className="h-3 w-3 shrink-0"
                    style={{ color: "var(--text-muted)" }}
                  />
                ) : null}
                <span className="truncate text-[13px]">{session.title}</span>
                {streaming && (
                  <span
                    className="h-1.5 w-1.5 shrink-0 rounded-full"
                    style={{ backgroundColor: "var(--accent)" }}
                    title={tr(lang, "生成中", "Generating")}
                  />
                )}
              </button>

              <button
                type="button"
                onClick={(e) => {
                  e.stopPropagation();
                  if (rowMenu?.id === session.id) {
                    setRowMenu(null);
                    return;
                  }
                  const r = e.currentTarget.getBoundingClientRect();
                  openRowMenu(session.id, r.right - 176, r.bottom + 4);
                }}
                className={`ml-1 shrink-0 rounded p-1 transition-opacity duration-100 hover:bg-[var(--bg-surface-hover)] focus-visible:opacity-100 group-hover:opacity-100 ${
                  rowMenu?.id === session.id ? "opacity-100" : "opacity-0"
                }`}
                style={{ color: "var(--text-muted)" }}
                data-row-menu-trigger=""
                aria-haspopup="menu"
                aria-expanded={rowMenu?.id === session.id}
                title={tr(lang, "その他の操作", "More actions")}
                aria-label={tr(lang, `「${session.title}」のその他の操作`, `More actions for "${session.title}"`)}
              >
                <MoreHorizontal className="h-3.5 w-3.5" />
              </button>
            </>
          )}
        </div>
      </li>
    );
  };

  return (
    <aside
      className="app-sidebar flex h-full shrink-0 flex-col"
      style={{
        width,
        backgroundColor: "var(--bg-sidebar)",
      }}
    >
      {/* 上部：新規チャットと検索だけ。一時チャット・並列比較・作業フォルダは「…」メニューに置く */}
      <div className="space-y-1 px-2.5 pb-2 pt-1.5">
        {/* サイドバーは overflow: hidden なので、メニューは行の幅に収める（ボタン基準で左右にはみ出させない） */}
        <div ref={moreRef} className="relative flex items-center gap-1">
          <button
            type="button"
            onClick={() => {
              setCompareMode(false);
              void createSession();
            }}
            className="sidebar-primary-action flex h-9 min-w-0 flex-1 items-center justify-between rounded-xl px-2.5 text-[13px] font-medium transition-colors duration-100"
          >
            <span className="flex items-center gap-2.5">
              <SquarePen className="h-4 w-4 shrink-0" />
              {tr(lang, "新規チャット", "New chat")}
            </span>
            <span
              className="font-mono text-[10px]"
              style={{ color: "var(--text-muted)" }}
            >
              Ctrl+{(config?.ui.shortcuts?.newChat ?? "n").toUpperCase()}
            </span>
          </button>
          <div className="shrink-0">
            <button
              type="button"
              onClick={() => setMoreOpen((v) => !v)}
              className="sidebar-quiet-action flex h-9 w-8 items-center justify-center rounded-xl transition-colors duration-100"
              aria-haspopup="menu"
              aria-expanded={moreOpen}
              title={tr(lang, "その他", "More")}
              aria-label={tr(lang, "その他の操作", "More actions")}
            >
              <MoreHorizontal className="h-4 w-4" />
            </button>
            {moreOpen && (
              <div
                role="menu"
                className="header-more-popover sidebar-more-popover ui-popover"
              >
                <button
                  type="button"
                  role="menuitem"
                  onClick={() => {
                    setMoreOpen(false);
                    void createTemporarySession();
                  }}
                >
                  <EyeOff className="h-3.5 w-3.5" />
                  {tr(lang, "一時チャット", "Temporary chat")}
                </button>
                <button
                  type="button"
                  role="menuitemcheckbox"
                  aria-checked={compareMode}
                  onClick={() => {
                    setMoreOpen(false);
                    setCompareMode(!compareMode);
                  }}
                >
                  <Columns2 className="h-3.5 w-3.5" />
                  <span className="flex-1">{tr(lang, "並列比較", "Compare models")}</span>
                  {compareMode && <Check className="h-3.5 w-3.5" />}
                </button>
                <div
                  className="my-0.5 border-t"
                  style={{ borderColor: "var(--border-subtle)" }}
                />
                <button
                  type="button"
                  role="menuitem"
                  onClick={() => {
                    setMoreOpen(false);
                    void handlePickWorkspace();
                  }}
                >
                  <FolderPlus className="h-3.5 w-3.5" />
                  {workspaceDir
                    ? tr(lang, "作業フォルダを変更", "Change work folder")
                    : tr(lang, "作業フォルダを開く", "Open work folder")}
                </button>
                {workspaceDir && (
                  <>
                    <button
                      type="button"
                      role="menuitem"
                      disabled={indexingWs}
                      onClick={() => {
                        setMoreOpen(false);
                        void handleIndexWorkspaceRag();
                      }}
                    >
                      <BookOpen className="h-3.5 w-3.5" />
                      {tr(lang, "作業フォルダを RAG に登録", "Add work folder to RAG")}
                    </button>
                    <button
                      type="button"
                      role="menuitem"
                      onClick={() => {
                        setMoreOpen(false);
                        void setWorkspaceDir("");
                      }}
                    >
                      <X className="h-3.5 w-3.5" />
                      {tr(lang, "作業フォルダを閉じる", "Close work folder")}
                    </button>
                  </>
                )}
              </div>
            )}
          </div>
        </div>

        <div className="relative py-0.5">
          <Search
            className="pointer-events-none absolute left-3 top-[11px] h-3.5 w-3.5"
            style={{ color: "var(--text-muted)" }}
          />
          <input
            type="text"
            value={searchQuery}
            onChange={(e) => void setSearchQuery(e.target.value)}
            placeholder={tr(lang, "チャットを検索", "Search chats")}
            className="sidebar-search-field h-8 w-full rounded-xl pl-8 pr-7 text-[12.5px] outline-none transition-all duration-100"
          />
          {searchQuery && (
            <button
              type="button"
              onClick={() => void setSearchQuery("")}
              className="absolute right-2.5 top-[9px] transition-opacity hover:opacity-100"
              style={{ color: "var(--text-muted)" }}
              aria-label={tr(lang, "検索をクリア", "Clear search")}
            >
              <X className="h-3.5 w-3.5" />
            </button>
          )}
        </div>

        {/* 作業フォルダは、開いているときだけ 1 行で示す（変更・RAG 登録・閉じるは「…」メニュー） */}
        {workspaceDir && (
          <button
            type="button"
            onClick={() => void handlePickWorkspace()}
            className="sidebar-quiet-action flex h-8 w-full items-center gap-2 rounded-xl px-2.5 text-left text-[12px] transition-colors duration-100"
            title={tr(
              lang,
              `作業フォルダ: ${workspaceDir}（クリックで変更）`,
              `Work folder: ${workspaceDir} (click to change)`,
            )}
          >
            <FolderOpen className="h-3.5 w-3.5 shrink-0 text-[var(--warning)]" />
            <span className="truncate">{workspaceLabel}</span>
            {indexingWs && (
              <span className="ml-auto shrink-0 text-[10.5px]" style={{ color: "var(--text-muted)" }}>
                {tr(lang, "RAG に登録中…", "Indexing…")}
              </span>
            )}
          </button>
        )}
      </div>

      <div className="flex-1 overflow-y-auto px-2 pb-2 pt-2">
        {filtered.length === 0 ? (
          <p
            className="px-3 py-8 text-center text-xs"
            style={{ color: "var(--text-muted)" }}
          >
            {tr(lang, "一致するチャットがありません", "No matching chats")}
          </p>
        ) : (
          <div className="space-y-4">
            {pinnedList.length > 0 && (
              <div>
                <div
                  className="px-2.5 pb-1 text-[11px] font-medium"
                  style={{ color: "var(--text-muted)" }}
                >
                  {tr(lang, "ピン留め", "Pinned")}
                </div>
                <ul className="space-y-0.5">
                  {pinnedList.map(renderSessionRow)}
                </ul>
              </div>
            )}

            {visibleDateGroups.map((group) => (
              <div key={group.key}>
                <div
                  className="px-2.5 pb-1 text-[11px] font-medium"
                  style={{ color: "var(--text-muted)" }}
                >
                  {group.label}
                </div>
                <ul className="space-y-0.5">
                  {group.items.map(renderSessionRow)}
                </ul>
              </div>
            ))}
          </div>
        )}
      </div>

      {/* Minimal borderless Settings footer */}
      <div className="p-2">
        <button
          type="button"
          onClick={onOpenSettings}
          className="sidebar-quiet-action flex w-full items-center gap-2.5 rounded-xl px-2.5 py-2 text-[13px] font-medium transition-colors duration-100"
          title={tr(lang, "設定 (Ctrl+,)", "Settings (Ctrl+,)")}
        >
          <Settings className="h-4 w-4 shrink-0" />
          <span className="truncate">{tr(lang, "設定", "Settings")}</span>
          <span
            className="ml-auto font-mono text-[10.5px]"
            style={{ color: "var(--text-muted)" }}
          >
            v{APP_VERSION}
          </span>
        </button>
      </div>

      {rowMenu &&
        (() => {
          const target = sessions.find((x) => x.id === rowMenu.id);
          if (!target) return null;
          const close = () => setRowMenu(null);
          return (
            <div
              ref={rowMenuRef}
              role="menu"
              aria-label={tr(lang, "チャットの操作", "Chat actions")}
              className="header-more-popover ui-popover session-row-menu"
              style={{ position: "fixed", left: rowMenu.x, top: rowMenu.y }}
            >
              <button
                type="button"
                role="menuitem"
                onClick={() => {
                  close();
                  void togglePinSession(target.id);
                }}
              >
                <Pin className="h-3.5 w-3.5" />
                {target.pinned ? tr(lang, "ピン留めを外す", "Unpin") : tr(lang, "ピン留め", "Pin")}
              </button>
              <button
                type="button"
                role="menuitem"
                onClick={() => {
                  close();
                  startRename(target.id, target.title);
                }}
              >
                <Pencil className="h-3.5 w-3.5" />
                {tr(lang, "名前を変更", "Rename")}
              </button>
              {!target.temporary && (
                <button
                  type="button"
                  role="menuitem"
                  onClick={async () => {
                    close();
                    if (!(await archiveSession(target.id, true))) return;
                    showToast(
                      tr(lang, `「${target.title}」をアーカイブしました`, `Archived "${target.title}"`),
                      "info",
                      {
                        action: {
                          label: tr(lang, "元に戻す", "Undo"),
                          run: () => void archiveSession(target.id, false),
                        },
                      },
                    );
                  }}
                >
                  <Archive className="h-3.5 w-3.5" />
                  {tr(lang, "アーカイブ", "Archive")}
                </button>
              )}
              <div className="my-0.5 border-t" role="separator" style={{ borderColor: "var(--border-subtle)" }} />
              <ConfirmButton
                role="menuitem"
                onConfirm={() => {
                  close();
                  void deleteSession(target.id);
                }}
                className="session-row-menu-danger"
                armedClassName="session-row-menu-danger is-armed"
                confirmTitle={tr(lang, "もう一度押すと完全に削除します", "Click again to delete permanently")}
                confirmLabel={
                  <>
                    <Trash2 className="h-3.5 w-3.5" />
                    {tr(lang, "もう一度押して削除", "Click again to delete")}
                  </>
                }
              >
                <Trash2 className="h-3.5 w-3.5" />
                {tr(lang, "削除", "Delete")}
              </ConfirmButton>
            </div>
          );
        })()}
    </aside>
  );
}
