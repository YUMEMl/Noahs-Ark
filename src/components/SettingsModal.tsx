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
 * Full-screen native Settings shell with instant auto-save
 * and modular per-tab components backed by Zustand.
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
      className="animate-view-in flex min-h-0 flex-1 overflow-hidden text-sm"
      style={{
        backgroundColor: "var(--bg-app)",
        color: "var(--text-primary)",
      }}
    >
      {/* 左 240px ナビゲーション（モノクロームサイドバー） */}
      <nav
        className="flex w-[240px] shrink-0 flex-col border-r px-2.5 py-3"
        style={{
          backgroundColor: "var(--bg-sidebar)",
          borderColor: "var(--border-subtle)",
        }}
      >
        <div className="flex-1 space-y-4 overflow-y-auto">
          {NAV_GROUPS.map((groupSpec) => {
            const items = SETTINGS_NAV_ENTRIES.filter(
              (n) => n.group === groupSpec.ja,
            );
            return (
              <div key={groupSpec.ja}>
                <div
                  className="mb-1 px-2 text-[11px] font-medium"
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
                        className={`flex w-full items-center gap-2 rounded-lg px-2.5 py-1.5 text-left text-[12.5px] transition-colors duration-100 ${
                          active
                            ? "font-medium"
                            : "hover:bg-black/[0.04] dark:hover:bg-white/[0.05]"
                        }`}
                        style={
                          active
                            ? {
                                backgroundColor: "var(--nav-accent-bg)",
                                color: "var(--nav-accent-text)",
                              }
                            : { color: "var(--text-secondary)" }
                        }
                      >
                        <Icon
                          className="h-3.5 w-3.5 shrink-0"
                          style={{
                            color: active
                              ? "var(--nav-accent-text)"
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
          className="mt-2 border-t px-2 pt-2.5 font-mono text-[10.5px] tabular-nums"
          style={{
            borderColor: "var(--border-subtle)",
            color: "var(--text-muted)",
          }}
        >
          Noah&apos;s Ark v{APP_VERSION}
        </div>
      </nav>

      {/* 右ペイン：中央寄せ max-w-[680px]・全項目オートセーブ */}
      <div className="flex-1 overflow-y-auto px-6 py-6">
        <div
          key={tab}
          className="animate-view-in mx-auto max-w-[680px] space-y-6"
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
        </div>
      </div>
    </div>
  );
}
