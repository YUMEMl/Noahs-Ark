import { Plus, Trash2 } from "lucide-react";
import { useState } from "react";
import { resolveLanguage, tr } from "../../lib/i18n";
import { useChatStore } from "../../store/chatStore";
import { ConfirmButton } from "../ui/ConfirmButton";
import {
  GroupSheet,
  HAIRLINE_STYLE as hairline,
  INPUT_CLS as inputCls,
  INPUT_STYLE as inputStyle,
  SECONDARY_BTN_CLS as secondaryBtnCls,
  type SettingsTabProps,
} from "./shared";

export function MemoryTab({ onSavedPulse }: SettingsTabProps) {
  const config = useChatStore((s) => s.config);
  const memories = useChatStore((s) => s.memories);
  const addMemory = useChatStore((s) => s.addMemory);
  const deleteMemory = useChatStore((s) => s.deleteMemory);
  const clearMemories = useChatStore((s) => s.clearMemories);
  const [newMemoryText, setNewMemoryText] = useState("");

  if (!config) return null;
  const lang = resolveLanguage(config.ui.language);

  const handleAddMemory = async () => {
    const text = newMemoryText.trim();
    if (!text) return;
    setNewMemoryText("");
    if (await addMemory(text)) {
      onSavedPulse();
    } else {
      setNewMemoryText(text);
    }
  };

  return (
  <GroupSheet
    label={`${tr(lang, "保存済みメモリ", "Saved memories")} (${memories.length})`}
    action={
      memories.length > 0 ? (
        <ConfirmButton
          onConfirm={() => void clearMemories()}
          className="text-[11px] text-[var(--danger)] hover:underline"
          armedClassName="text-[11px] font-semibold text-[var(--danger)] hover:underline"
          confirmTitle={tr(
            lang,
            `もう一度押すと ${memories.length} 件のメモリをすべて削除します（取り消せません）`,
            `Click again to delete all ${memories.length} memories. This can't be undone.`,
          )}
          confirmLabel={tr(lang, "もう一度押して削除", "Click again to delete")}
        >
          {tr(lang, "すべて削除", "Clear all")}
        </ConfirmButton>
      ) : undefined
    }
  >
    <div className="flex gap-2 p-3.5">
      <input
        type="text"
        value={newMemoryText}
        onChange={(e) => setNewMemoryText(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter" && newMemoryText.trim()) {
            e.preventDefault();
            void handleAddMemory();
          }
        }}
        placeholder={tr(
          lang,
          "会話で常に覚えておく内容を追加…",
          "Add a persistent fact to remember across chats…",
        )}
        className={`${inputCls} flex-1`}
        style={inputStyle}
      />
      <button
        type="button"
        onClick={() => void handleAddMemory()}
        disabled={!newMemoryText.trim()}
        className={secondaryBtnCls}
        style={{ borderColor: "var(--border-subtle)" }}
      >
        <Plus className="h-3.5 w-3.5" />
        {tr(lang, "追加", "Add")}
      </button>
    </div>
    {memories.length === 0 ? (
      <p
        className="px-4 py-5 text-center text-xs"
        style={{ color: "var(--text-muted)" }}
      >
        {tr(lang, "保存されたメモリはありません", "No saved memories yet")}
      </p>
    ) : (
      memories.map((mem) => (
        <div
          key={mem.id}
          className="flex items-start justify-between gap-3 px-4 py-2.5 text-xs"
          style={hairline}
        >
          <p className="leading-relaxed">{mem.content}</p>
          <button
            type="button"
            onClick={() => void deleteMemory(mem.id)}
            className="shrink-0 rounded p-1 hover:text-[var(--danger)]"
            style={{ color: "var(--text-muted)" }}
            aria-label={tr(lang, "メモリを削除", "Delete memory")}
          >
            <Trash2 className="h-3.5 w-3.5" />
          </button>
        </div>
      ))
    )}
  </GroupSheet>
  );
}
