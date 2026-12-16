import { APP_VERSION, resolveLanguage } from "../lib/i18n";
import {
  SETTINGS_NAV_ENTRIES,
  SETTINGS_NAV_GROUPS as NAV_GROUPS,
  type SettingsNavEntry,
  type SettingsTab,
} from "../lib/settingsNav";
import { useChatStore } from "../store/chatStore";
import { AgentTab } from "./settings/AgentTab";
import { ConnectionTab } from "./settings/ConnectionTab";
import { GeneralTab } from "./settings/GeneralTab";
import { KeybindingsTab } from "./settings/KeybindingsTab";
import { LocalServerSection } from "./settings/LocalServerSection";
import { MemoryTab } from "./settings/MemoryTab";
import { ParamsTab } from "./settings/ParamsTab";
import { RuntimeTab } from "./settings/RuntimeTab";
import { SessionsTab } from "./settings/SessionsTab";

export { SETTINGS_NAV_ENTRIES, type SettingsNavEntry, type SettingsTab };

interface SettingsModalProps {
  tab: SettingsTab;
  onNavigate: (tab: SettingsTab) => void;
  onSavedPulse: (label?: string) => void;
}

/**
 * 設定画面の外枠（左のナビと、選んだタブの中身）。各タブは変更をその場で保存する。
 */
export function SettingsModal({
  tab,
  onNavigate,
  onSavedPulse,
}: SettingsModalProps) {
  const config = useChatStore((s) => s.config);
  const ui = config?.ui;
  if (!config || !ui) return null;

  const lang = resolveLanguage(ui.language);

  return (
    <div
      className="flex min-h-0 flex-1 overflow-hidden text-sm"
      style={{
        backgroundColor: "var(--bg-app)",
        color: "var(--text-primary)",
      }}
    >
      {/* 左のナビゲーション（幅 240px） */}
      <nav
        className="settings-sidebar flex w-[240px] shrink-0 flex-col px-2.5 py-4"
        style={{
          backgroundColor: "var(--bg-sidebar)",
        }}
      >
        <div className="flex-1 space-y-5 overflow-y-auto">
          {NAV_GROUPS.map((groupSpec) => {
            const items = SETTINGS_NAV_ENTRIES.filter(
              (n) => n.group === groupSpec.ja,
            );
            return (
              <div key={groupSpec.ja}>
                <div
                  className="mb-1.5 px-2.5 text-[11px] font-medium"
                  style={{ color: "var(--text-muted)" }}
                >
                  {lang === "en" ? groupSpec.en : groupSpec.ja}
                </div>
                <div className="space-y-0.5">
                  {items.map((item) => {
                    const Icon = item.icon;
                    const active = tab === item.id;
                    return (
                      <button
                        key={item.id}
                        type="button"
                        onClick={() => onNavigate(item.id)}
                        className={`flex w-full items-center gap-2.5 rounded-xl px-2.5 py-2 text-left text-[13px] transition-colors duration-100 ${
                          active
                            ? "font-medium"
                            : "hover:bg-black/[0.045] dark:hover:bg-white/[0.06]"
                        }`}
                        style={
                          active
                            ? {
                                backgroundColor: "var(--nav-active-bg)",
                                color: "var(--nav-active-text)",
                              }
                            : { color: "var(--text-secondary)" }
                        }
                      >
                        <Icon
                          className="h-4 w-4 shrink-0"
                          style={{
                            color: active
                              ? "var(--nav-active-text)"
                              : "var(--text-muted)",
                          }}
                        />
                        <span className="truncate">
                          {lang === "en" ? item.labelEn : item.label}
                        </span>
                      </button>
                    );
                  })}
                </div>
              </div>
            );
          })}
        </div>
        <div
          className="mt-2 px-2.5 pt-2.5 font-mono text-[10.5px] tabular-nums"
          style={{
            color: "var(--text-muted)",
          }}
        >
          Noah&apos;s Ark v{APP_VERSION}
        </div>
      </nav>

      {/* 右ペイン：中央寄せ max-w-[680px]・全項目オートセーブ */}
      <div className="settings-content min-w-0 flex-1 overflow-y-auto px-6 py-6">
        <div
          key={tab}
          className="settings-page animate-view-in mx-auto max-w-[760px] space-y-7"
        >
          {tab === "general" && <GeneralTab onSavedPulse={onSavedPulse} />}
          {tab === "keybindings" && (
            <KeybindingsTab onSavedPulse={onSavedPulse} />
          )}
          {tab === "agent" && <AgentTab onSavedPulse={onSavedPulse} />}
          {tab === "params" && <ParamsTab onSavedPulse={onSavedPulse} />}
          {tab === "memory" && <MemoryTab onSavedPulse={onSavedPulse} />}
          {tab === "sessions" && <SessionsTab />}
          {tab === "connection" && (
            <ConnectionTab onSavedPulse={onSavedPulse} />
          )}
          {tab === "runtime" && <RuntimeTab onSavedPulse={onSavedPulse} />}
          {tab === "server" && (
            <LocalServerSection onSavedPulse={onSavedPulse} />
          )}
        </div>
      </div>
    </div>
  );
}
