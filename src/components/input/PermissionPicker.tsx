import { Ban, Check, Hand, ShieldAlert, ShieldCheck } from "lucide-react";
import { useEffect, useState, type RefObject } from "react";
import { tr } from "../../lib/i18n";
import type { LanguageMode, PermissionLevel } from "../../types/llm";

export function getPermissionOptions(lang: LanguageMode): {
  level: PermissionLevel;
  title: string;
  desc: string;
}[] {
  return [
    {
      level: "off",
      title: tr(lang, "オフ", "Off"),
      desc: tr(
        lang,
        "シェルコマンドを許可しない",
        "Disallow shell commands",
      ),
    },
    {
      level: "ask",
      title: tr(lang, "毎回確認", "Ask every time"),
      desc: tr(
        lang,
        "コマンドを実行するたびに確認",
        "Confirm before executing every command",
      ),
    },
    {
      level: "auto_review",
      title: tr(lang, "自動レビュー", "Auto-Review"),
      desc: tr(
        lang,
        "読み取りは自動、変更は確認",
        "Auto-run safe reads, ask before changes",
      ),
    },
    {
      level: "allow_all",
      title: tr(lang, "すべて許可", "Allow all"),
      desc: tr(
        lang,
        "エージェントにすべてのコマンドの実行を許可",
        "Allow agent to run all commands without prompting",
      ),
    },
  ];
}

function PermissionIcon({
  level,
  className = "h-4 w-4",
}: {
  level: PermissionLevel;
  className?: string;
}) {
  if (level === "off") return <Ban className={className} />;
  if (level === "ask") return <Hand className={className} />;
  if (level === "auto_review") return <ShieldCheck className={className} />;
  return <ShieldAlert className={className} />;
}

interface PermissionPickerProps {
  lang: LanguageMode;
  permissionLevel: PermissionLevel;
  permBtnCls: string;
  permMenuOpen: boolean;
  setPermMenuOpen: (v: boolean | ((prev: boolean) => boolean)) => void;
  setPlusMenuOpen: (v: boolean) => void;
  permMenuRef: RefObject<HTMLDivElement | null>;
  updatePermissionLevel: (level: PermissionLevel) => Promise<unknown>;
}

export function PermissionPicker({
  lang,
  permissionLevel,
  permBtnCls,
  permMenuOpen,
  setPermMenuOpen,
  setPlusMenuOpen,
  permMenuRef,
  updatePermissionLevel,
}: PermissionPickerProps) {
  const permissionOptions = getPermissionOptions(lang);
  // 「すべて許可」は確認なしでコマンドを実行させるため、2 回押したときだけ切り替える
  const [confirmAllowAll, setConfirmAllowAll] = useState(false);
  useEffect(() => {
    if (!permMenuOpen) setConfirmAllowAll(false);
  }, [permMenuOpen]);
  return (
  <div ref={permMenuRef} className="relative">
    <button
      type="button"
      onClick={() => {
        setPlusMenuOpen(false);
        setPermMenuOpen((o) => !o);
      }}
      className={`flex h-7 w-7 items-center justify-center rounded-md transition-colors duration-100 ${permBtnCls}`}
      title={`${tr(lang, "コマンド実行権限", "Command permission")}: ${
        permissionOptions.find((p) => p.level === permissionLevel)
          ?.title ?? tr(lang, "オフ", "Off")
      }`}
      aria-label={tr(
        lang,
        "コマンド実行権限レベル",
        "Command execution permission level",
      )}
    >
      <PermissionIcon level={permissionLevel} className="h-3.5 w-3.5" />
    </button>

    {permMenuOpen && (
      <div className="ui-popover animate-popover-in absolute bottom-9 left-0 z-40 w-72 overflow-hidden p-1.5">
        <div
          className="px-2.5 py-1.5 text-[11px] font-medium"
          style={{ color: "var(--text-muted)" }}
        >
          {tr(lang, "コマンドの実行", "Running commands")}
        </div>
        <div className="space-y-0.5">
          {permissionOptions.map((opt) => {
            const selected = permissionLevel === opt.level;
            return (
              <button
                key={opt.level}
                type="button"
                onClick={() => {
                  if (
                    opt.level === "allow_all" &&
                    !selected &&
                    !confirmAllowAll
                  ) {
                    setConfirmAllowAll(true);
                    return;
                  }
                  setPermMenuOpen(false);
                  void updatePermissionLevel(opt.level);
                }}
                className="flex w-full items-start gap-2.5 rounded-md px-2.5 py-1.5 text-left transition-colors duration-100 hover:bg-black/5 dark:hover:bg-white/[0.05]"
                style={{
                  backgroundColor: selected
                    ? "var(--nav-active-bg)"
                    : undefined,
                }}
              >
                <PermissionIcon
                  level={opt.level}
                  className={`mt-0.5 h-3.5 w-3.5 shrink-0 ${
                    opt.level === "allow_all"
                      ? "text-[var(--warning)]"
                      : opt.level === "auto_review"
                        ? "text-[var(--success)]"
                        : "text-zinc-400"
                  }`}
                />
                <div className="min-w-0 flex-1">
                  <div className="text-xs font-medium leading-tight">
                    {opt.title}
                  </div>
                  {opt.level === "allow_all" && confirmAllowAll ? (
                    <div
                      className="mt-0.5 text-[11px] font-medium"
                      style={{ color: "var(--status-error)" }}
                    >
                      {tr(
                        lang,
                        "もう一度押すと、確認なしですべてのコマンドを実行します",
                        "Click again to run every command without asking",
                      )}
                    </div>
                  ) : (
                    <div
                      className="mt-0.5 text-[11px]"
                      style={{ color: "var(--text-muted)" }}
                    >
                      {opt.desc}
                    </div>
                  )}
                </div>
                {selected && (
                  <Check
                    className="mt-0.5 h-3.5 w-3.5 shrink-0"
                    style={{ color: "var(--accent)" }}
                  />
                )}
              </button>
            );
          })}
        </div>
      </div>
    )}
  </div>
  );
}
