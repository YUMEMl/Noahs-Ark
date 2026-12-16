import { RefreshCw, Upload } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { resolveLanguage, tr } from "../../lib/i18n";
import { formatBytes } from "../../lib/attachments";
import { tauriApi } from "../../lib/tauri";
import { useChatStore } from "../../store/chatStore";
import { ConfirmButton } from "../ui/ConfirmButton";
import { MAX_IMPORT_FILE_BYTES, parseImportedSessionJson } from "../../lib/exportMarkdown";
import type { DbStats } from "../../types/llm";
import {
  GroupSheet,
  HAIRLINE_STYLE as hairline,
  SECONDARY_BTN_CLS as secondaryBtnCls,
} from "./shared";

export function SessionsTab() {
  const config = useChatStore((s) => s.config);
  const archivedSessions = useChatStore((s) => s.archivedSessions);
  const refreshArchivedSessions = useChatStore(
    (s) => s.refreshArchivedSessions,
  );
  const archiveSession = useChatStore((s) => s.archiveSession);
  const deleteSession = useChatStore((s) => s.deleteSession);
  const importSession = useChatStore((s) => s.importSession);
  const showToast = useChatStore((s) => s.showToast);

  const importInputRef = useRef<HTMLInputElement | null>(null);
  const [dbStats, setDbStats] = useState<DbStats | null>(null);
  const [vacuuming, setVacuuming] = useState(false);

  useEffect(() => {
    void tauriApi.getDbStats().then(setDbStats).catch(() => {});
    void refreshArchivedSessions();
  }, [refreshArchivedSessions]);

  if (!config) return null;
  const lang = resolveLanguage(config.ui.language);

  const handleVacuum = async () => {
    setVacuuming(true);
    try {
      const next = await tauriApi.vacuumDb();
      setDbStats(next);
      showToast(tr(lang, "ストレージを最適化しました", "Storage optimized"));
    } catch (err) {
      useChatStore
        .getState()
        .showError("ストレージを最適化できませんでした", "Couldn't optimize storage", err);
    } finally {
      setVacuuming(false);
    }
  };

  const handleImportJsonFile = async (file: File) => {
    try {
      // 大きすぎるファイルは読み込む前に断る（読み込むだけで画面が固まるため）
      if (file.size > MAX_IMPORT_FILE_BYTES) {
        showToast(
          tr(
            lang,
            `ファイルが大きすぎます（${formatBytes(file.size)}）。取り込めるのは ${formatBytes(MAX_IMPORT_FILE_BYTES)} までです`,
            `This file is too large (${formatBytes(file.size)}). The limit is ${formatBytes(MAX_IMPORT_FILE_BYTES)}`,
          ),
          "error",
        );
        return;
      }
      const raw = await file.text();
      // 形・型・件数の上限を検証してから取り込む（壊れた JSON や巨大なファイルをそのまま渡さない）
      const parsed = parseImportedSessionJson(raw);
      if (!(await importSession(parsed))) return;
      showToast(
        tr(
          lang,
          `「${parsed.title || file.name}」をインポートしました`,
          `Imported "${parsed.title || file.name}"`,
        ),
      );
    } catch (err) {
      useChatStore
        .getState()
        .showError("チャットを読み込めませんでした", "Couldn't import the chat", err);
    }
  };

  return (
  <>
    <input
      ref={importInputRef}
      type="file"
      accept="application/json,.json"
      className="hidden"
      onChange={(e) => {
        const f = e.target.files?.[0];
        if (f) void handleImportJsonFile(f);
        e.target.value = "";
      }}
    />
    <GroupSheet
      label={`${tr(lang, "アーカイブ済みチャット", "Archived chats")} (${archivedSessions.length})`}
      action={
        <button
          type="button"
          onClick={() => void refreshArchivedSessions()}
          className={secondaryBtnCls}
          style={{ borderColor: "var(--border-subtle)" }}
        >
          <RefreshCw className="h-3 w-3" />
          {tr(lang, "更新", "Refresh")}
        </button>
      }
    >
      {archivedSessions.length === 0 ? (
        <p
          className="px-4 py-6 text-center text-xs"
          style={{ color: "var(--text-muted)" }}
        >
          {tr(
            lang,
            "アーカイブされたチャットはありません",
            "No archived chats",
          )}
        </p>
      ) : (
        archivedSessions.map((sess) => (
          <div
            key={sess.id}
            className="flex items-center justify-between gap-3 px-4 py-2.5 text-xs"
            style={hairline}
          >
            <div className="min-w-0 flex-1">
              <p className="truncate font-medium">{sess.title}</p>
              <p
                className="mt-0.5 truncate font-mono text-[10.5px]"
                style={{ color: "var(--text-secondary)" }}
              >
                {tr(lang, `${sess.messageCount} 件のメッセージ`, `${sess.messageCount} messages`)}
                {sess.model ? ` · ${sess.model}` : ""}
              </p>
            </div>
            <div className="flex shrink-0 items-center gap-1.5">
              <button
                type="button"
                onClick={async () => {
                  if (!(await archiveSession(sess.id, false))) return;
                  showToast(
                    tr(
                      lang,
                      `「${sess.title}」を復元しました`,
                      `Restored "${sess.title}"`,
                    ),
                  );
                }}
                className={secondaryBtnCls}
                style={{ borderColor: "var(--border-subtle)" }}
              >
                {tr(lang, "復元", "Restore")}
              </button>
              <ConfirmButton
                onConfirm={async () => {
                  if (!(await deleteSession(sess.id))) return;
                  showToast(
                    tr(
                      lang,
                      `「${sess.title}」を削除しました`,
                      `Deleted "${sess.title}"`,
                    ),
                    "info",
                  );
                }}
                className="rounded-md border border-[var(--danger-border)] px-2 py-1 text-[11px] text-[var(--danger)] hover:bg-[var(--danger-soft)]"
                armedClassName="rounded-md border border-[var(--danger-border)] bg-[var(--danger-soft)] px-2 py-1 text-[11px] font-medium text-[var(--danger)]"
                confirmTitle={tr(
                  lang,
                  "もう一度押すと完全に削除します（取り消せません）",
                  "Click again to delete permanently. This can't be undone.",
                )}
                confirmLabel={tr(lang, "完全に削除", "Delete permanently")}
              >
                {tr(lang, "削除", "Delete")}
              </ConfirmButton>
            </div>
          </div>
        ))
      )}
    </GroupSheet>

    <GroupSheet
      label={tr(lang, "データ管理", "Data management")}
      action={
        <button
          type="button"
          onClick={() => void handleVacuum()}
          disabled={vacuuming}
          className={secondaryBtnCls}
          style={{ borderColor: "var(--border-subtle)" }}
        >
          {vacuuming
            ? tr(lang, "最適化中…", "Optimizing…")
            : tr(lang, "ストレージを最適化", "Optimize storage")}
        </button>
      }
    >
      <div className="flex items-center justify-between gap-4 px-4 py-3">
        <div>
          <p className="text-xs font-medium">
            {tr(lang, "会話を JSON からインポート", "Import chat from JSON")}
          </p>
          <p
            className="mt-0.5 text-[11px]"
            style={{ color: "var(--text-secondary)" }}
          >
            {tr(
              lang,
              "書き出した会話ファイルを復元します",
              "Restore a previously exported session JSON file",
            )}
          </p>
        </div>
        <button
          type="button"
          onClick={() => importInputRef.current?.click()}
          className={secondaryBtnCls}
          style={{ borderColor: "var(--border-subtle)" }}
        >
          <Upload className="h-3.5 w-3.5" />
          {tr(lang, "JSON を選択", "Select JSON")}
        </button>
      </div>
      {dbStats && (
        <div
          className="grid grid-cols-4 divide-x py-3 text-center"
          style={hairline}
        >
          <div>
            <p
              className="text-[11px]"
              style={{ color: "var(--text-secondary)" }}
            >
              {tr(lang, "会話数", "Sessions")}
            </p>
            <p className="mt-0.5 font-mono text-sm font-medium">
              {dbStats.sessionCount}
            </p>
          </div>
          <div style={hairline}>
            <p
              className="text-[11px]"
              style={{ color: "var(--text-secondary)" }}
            >
              {tr(lang, "メッセージ", "Messages")}
            </p>
            <p className="mt-0.5 font-mono text-sm font-medium">
              {dbStats.messageCount}
            </p>
          </div>
          <div style={hairline}>
            <p
              className="text-[11px]"
              style={{ color: "var(--text-secondary)" }}
            >
              {tr(lang, "RAG チャンク", "RAG chunks")}
            </p>
            <p className="mt-0.5 font-mono text-sm font-medium">
              {dbStats.ragChunkCount}
            </p>
          </div>
          <div style={hairline}>
            <p
              className="text-[11px]"
              style={{ color: "var(--text-secondary)" }}
            >
              {tr(lang, "使用している容量", "Storage used")}
            </p>
            <p className="mt-0.5 font-mono text-sm font-medium">
              {formatBytes(dbStats.dbSizeBytes)}
            </p>
          </div>
        </div>
      )}
    </GroupSheet>
  </>
  );
}
