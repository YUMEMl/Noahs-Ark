import { ArrowRight, Check, Globe } from "lucide-react";
import { useEffect, useState } from "react";
import { tr } from "../lib/i18n";
import { useChatStore } from "../store/chatStore";
import type { LanguageMode } from "../types/llm";

/**
 * Infers the preferred initial selection (`"ja"` or `"en"`) from browser/OS locale hints
 * so the matching card is pre-highlighted on first launch.
 */
export function detectInitialSetupLanguage(
  localeHints?: readonly string[],
): LanguageMode {
  const hints =
    localeHints ??
    (typeof navigator !== "undefined"
      ? navigator.languages && navigator.languages.length > 0
        ? navigator.languages
        : navigator.language
          ? [navigator.language]
          : []
      : []);

  for (const raw of hints) {
    const tag = (raw ?? "").trim().toLowerCase();
    if (!tag) continue;
    return tag === "ja" || tag.startsWith("ja-") || tag.startsWith("ja_")
      ? "ja"
      : "en";
  }
  return "ja";
}

const LANGUAGE_CARDS: readonly {
  id: LanguageMode;
  nativeTitle: string;
  label: string;
  labelEn: string;
}[] = [
  {
    id: "ja",
    nativeTitle: "日本語",
    label: "日本語インターフェース · Japanese",
    labelEn: "Japanese · 日本語インターフェース",
  },
  {
    id: "en",
    nativeTitle: "English",
    label: "英語インターフェース · English",
    labelEn: "English interface",
  },
];

/**
 * First-launch display language selection screen shown once after fresh installation.
 * Saves `language` + `languageConfigured: true` to SQLite and syncs built-in system prompts.
 */
export function LanguageSetupScreen() {
  const config = useChatStore((s) => s.config);
  const updateUiPreferences = useChatStore((s) => s.updateUiPreferences);
  const [selected, setSelected] = useState<LanguageMode>(() =>
    detectInitialSetupLanguage(),
  );
  const [saving, setSaving] = useState(false);

  const commitLanguage = async (choice: LanguageMode) => {
    if (!config || saving) return;
    setSaving(true);
    try {
      await updateUiPreferences({
        ...config.ui,
        language: choice,
        languageConfigured: true,
      });
    } finally {
      setSaving(false);
    }
  };

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "ArrowLeft" || e.key === "ArrowUp") {
        e.preventDefault();
        setSelected("ja");
      } else if (e.key === "ArrowRight" || e.key === "ArrowDown") {
        e.preventDefault();
        setSelected("en");
      } else if (e.key === "Enter" && !(e.target instanceof HTMLButtonElement)) {
        e.preventDefault();
        void commitLanguage(selected);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  });

  if (!config) return null;

  return (
    <main
      className="animate-view-in flex min-h-0 flex-1 flex-col items-center justify-center overflow-y-auto px-6 py-10 select-text"
      aria-label="Language selection"
    >
      <div className="w-full max-w-[460px]">
        <div className="mb-7 flex flex-col items-center text-center">
          <div
            className="mb-4 flex h-11 w-11 items-center justify-center rounded-2xl border"
            style={{
              backgroundColor: "var(--bg-surface)",
              borderColor: "var(--border-subtle)",
              color: "var(--text-primary)",
            }}
          >
            <Globe className="h-5 w-5" />
          </div>
          <h1 className="text-[22px] font-semibold tracking-[-0.02em]">
            Welcome to Noah&apos;s Ark
          </h1>
          <p
            className="mt-2 text-[13px] leading-relaxed"
            style={{ color: "var(--text-secondary)" }}
          >
            {tr(
              selected,
              "使用する表示言語を選択してください · Choose your display language",
              "Choose your display language · 使用する表示言語を選択してください",
            )}
          </p>
        </div>

        <div
          role="radiogroup"
          aria-label="Display language"
          className="grid grid-cols-1 gap-2.5 sm:grid-cols-2"
        >
          {LANGUAGE_CARDS.map((card) => {
            const active = selected === card.id;
            return (
              <button
                key={card.id}
                type="button"
                role="radio"
                aria-checked={active}
                disabled={saving}
                onClick={() => setSelected(card.id)}
                onDoubleClick={() => void commitLanguage(card.id)}
                className="group flex items-center justify-between gap-3 rounded-2xl border px-4 py-4 text-left transition-all duration-150 disabled:opacity-50"
                style={{
                  backgroundColor: active
                    ? "var(--bg-elevated)"
                    : "var(--bg-surface)",
                  borderColor: active
                    ? "var(--accent-border)"
                    : "var(--border-subtle)",
                }}
              >
                <div className="min-w-0">
                  <div className="text-[15px] font-semibold tracking-[-0.01em]">
                    {card.nativeTitle}
                  </div>
                  <div
                    className="mt-1 truncate text-[11.5px]"
                    style={{ color: "var(--text-secondary)" }}
                  >
                    {tr(selected, card.label, card.labelEn)}
                  </div>
                </div>
                <span
                  className="flex h-5 w-5 shrink-0 items-center justify-center rounded-full border transition-colors duration-150"
                  style={{
                    backgroundColor: active ? "var(--accent)" : "transparent",
                    borderColor: active
                      ? "transparent"
                      : "var(--border-strong)",
                    color: active ? "var(--accent-fg)" : "transparent",
                  }}
                >
                  <Check className="h-3 w-3 stroke-[2.5]" />
                </span>
              </button>
            );
          })}
        </div>

        <button
          type="button"
          disabled={saving}
          onClick={() => void commitLanguage(selected)}
          className="mt-5 flex h-11 w-full items-center justify-center gap-2 rounded-xl text-[13.5px] font-semibold transition-colors duration-150 disabled:opacity-50"
          style={{
            backgroundColor: "var(--accent)",
            color: "var(--accent-fg)",
          }}
        >
          <span>
            {tr(selected, "日本語で始める", "Continue in English")}
          </span>
          <ArrowRight className="h-4 w-4" />
        </button>

        <div
          className="mt-5 space-y-1 text-center text-[11.5px] leading-relaxed"
          style={{ color: "var(--text-muted)" }}
        >
          <p>
            {tr(
              selected,
              "後から「設定 → 一般」でいつでも変更できます。",
              "You can change this anytime in Settings → General.",
            )}
          </p>
          <p>
            {tr(
              selected,
              "個人情報や環境情報が開発者へ送信されることは一切ありません。",
              "No personal or environment data is ever sent to the developer.",
            )}
          </p>
        </div>
      </div>
    </main>
  );
}
