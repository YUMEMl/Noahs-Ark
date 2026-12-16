import { RotateCcw } from "lucide-react";
import { useState } from "react";
import { resolveLanguage, tr } from "../../lib/i18n";
import { normalizeShortcutKeyChar } from "../../lib/shortcuts";
import { useChatStore } from "../../store/chatStore";
import { DEFAULT_SHORTCUTS, type ShortcutMap } from "../../types/llm";
import {
  GroupSheet,
  HAIRLINE_STYLE as hairline,
  INPUT_STYLE as inputStyle,
  SECONDARY_BTN_CLS as secondaryBtnCls,
  type SettingsTabProps,
} from "./shared";

export function KeybindingsTab({ onSavedPulse }: SettingsTabProps) {
  const config = useChatStore((s) => s.config);
  const updateUiPreferences = useChatStore((s) => s.updateUiPreferences);
  const [shortcutErr, setShortcutErr] = useState<string | null>(null);
  const ui = config?.ui;
  if (!config || !ui) return null;

  const lang = resolveLanguage(ui.language);
  const shortcuts: ShortcutMap = {
    ...DEFAULT_SHORTCUTS,
    ...(ui.shortcuts ?? {}),
  };

  const patchUi = async (patch: Partial<typeof ui>) => {
    if (await updateUiPreferences({ ...ui, ...patch })) onSavedPulse();
  };

  const handleShortcutChange = async (field: keyof ShortcutMap, raw: string) => {
    const ch = normalizeShortcutKeyChar(raw);
    if (!ch) return;
    const next: ShortcutMap = { ...shortcuts, [field]: ch };
    const vals = Object.values(next).map((v) => v.trim().toLowerCase());
    if (new Set(vals).size !== vals.length) {
      setShortcutErr(
        tr(
          lang,
          "同じキーが別のショートカットに割り当てられています",
          "This key is already assigned to another shortcut",
        ),
      );
      return;
    }
    setShortcutErr(null);
    await patchUi({ shortcuts: next });
  };

  return (
  <>
    <GroupSheet
      label={tr(lang, "アプリ内のショートカット", "In-app shortcuts")}
      action={
        <button
          type="button"
          onClick={() => {
            setShortcutErr(null);
            void patchUi({ shortcuts: { ...DEFAULT_SHORTCUTS } });
          }}
          className={secondaryBtnCls}
          style={{
            borderColor: "var(--border-subtle)",
            color: "var(--text-secondary)",
          }}
        >
          <RotateCcw className="h-3 w-3" />
          {tr(lang, "既定に戻す", "Reset defaults")}
        </button>
      }
    >
      {(
        [
          { key: "palette", label: tr(lang, "コマンドパレット", "Command palette") },
          { key: "newChat", label: tr(lang, "新規チャット", "New chat") },
          { key: "toggleSidebar", label: tr(lang, "左サイドバー開閉", "Toggle sidebar") },
          { key: "toggleInspector", label: tr(lang, "右インスペクター開閉", "Toggle inspector") },
          { key: "openSettings", label: tr(lang, "設定を開く", "Open settings") },
        ] as const
      ).map((row) => (
        <div
          key={row.key}
          className="flex items-center justify-between px-4 py-2.5 text-xs"
          style={hairline}
        >
          <span>{row.label}</span>
          <div className="flex items-center gap-1.5">
            <span className="ui-kbd">Ctrl</span>
            <span style={{ color: "var(--text-muted)" }}>+</span>
            <input
              type="text"
              maxLength={2}
              data-shortcut-input="true"
              value={shortcuts[row.key]}
              onChange={(e) =>
                void handleShortcutChange(row.key, e.target.value)
              }
              className="w-8 rounded border py-0.5 text-center font-mono text-xs uppercase outline-none focus:border-[var(--accent)]"
              style={inputStyle}
              aria-label={row.label}
            />
          </div>
        </div>
      ))}
      {shortcutErr && (
        <p className="px-4 py-2 text-xs text-[var(--danger)]">
          {shortcutErr}
        </p>
      )}
    </GroupSheet>

    {/* OS のどこからでも効くのはこれだけ（変更不可） */}
    <GroupSheet label={tr(lang, "どこからでも使えるショートカット", "System-wide shortcut")}>
      <div className="flex items-center justify-between px-4 py-2.5 text-xs">
        <span>{tr(lang, "クイック質問を開く", "Open Quick Ask")}</span>
        <span className="flex items-center gap-1.5">
          <span className="ui-kbd">Alt</span>
          <span style={{ color: "var(--text-muted)" }}>+</span>
          <span className="ui-kbd">Shift</span>
          <span style={{ color: "var(--text-muted)" }}>+</span>
          <span className="ui-kbd">Space</span>
        </span>
      </div>
    </GroupSheet>

    <GroupSheet label={tr(lang, "入力欄", "Composer")}>
      <div className="grid grid-cols-2 gap-x-6 gap-y-2 px-4 py-3 text-xs">
        <div className="flex items-center justify-between">
          <span style={{ color: "var(--text-secondary)" }}>
            {tr(lang, "ファイル参照", "Mention file")}
          </span>
          <span className="ui-kbd">@</span>
        </div>
        <div className="flex items-center justify-between">
          <span style={{ color: "var(--text-secondary)" }}>
            {tr(lang, "コマンド実行", "Slash command")}
          </span>
          <span className="ui-kbd">/</span>
        </div>
        <div className="flex items-center justify-between">
          <span style={{ color: "var(--text-secondary)" }}>
            {tr(lang, "入力履歴", "Prompt history")}
          </span>
          <span className="ui-kbd">↑ / ↓</span>
        </div>
        <div className="flex items-center justify-between">
          <span style={{ color: "var(--text-secondary)" }}>
            {tr(lang, "停止 / 戻る", "Stop / back")}
          </span>
          <span className="ui-kbd">Esc</span>
        </div>
      </div>
    </GroupSheet>
  </>
  );
}
