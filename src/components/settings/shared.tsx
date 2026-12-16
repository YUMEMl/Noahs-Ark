import type { ReactNode } from "react";
import type {
  AccentMode,
  ModelParams,
  PermissionLevel,
  ServerLaunchConfig,
  ThemeMode,
  VramProtectionLevel,
} from "../../types/llm";

export const REDACTED_KEY_SENTINEL = "__REDACTED_KEEP_EXISTING__";
export const REDACTED_PROFILE_KEY_PREFIX = "__REDACTED_PROFILE__:";
export const isMaskedKey = (v: string) =>
  v === REDACTED_KEY_SENTINEL || v.startsWith(REDACTED_PROFILE_KEY_PREFIX);

export const THEME_OPTIONS: {
  id: ThemeMode;
  label: string;
  labelEn: string;
  bg: string;
  side: string;
  bubble: string;
  line: string;
}[] = [
  {
    id: "dark",
    label: "ダーク",
    labelEn: "Dark",
    bg: "#212121",
    side: "#171717",
    bubble: "#2f2f2f",
    line: "#333333",
  },
  {
    id: "midnight",
    label: "ミッドナイト",
    labelEn: "Midnight",
    bg: "#0a0c0f",
    side: "#0e1014",
    bubble: "#191d26",
    line: "#242936",
  },
  {
    id: "light",
    label: "ライト",
    labelEn: "Light",
    bg: "#f7f8fa",
    side: "#f0f2f5",
    bubble: "#e8ecf2",
    line: "#d6dbe4",
  },
];

export const ACCENT_OPTIONS: {
  id: AccentMode;
  label: string;
  labelEn: string;
  color: string;
}[] = [
  { id: "blue", label: "ブルー", labelEn: "Blue", color: "#2563eb" },
  { id: "monochrome", label: "モノクロ", labelEn: "Monochrome", color: "#d4d4d8" },
  { id: "emerald", label: "エメラルド", labelEn: "Emerald", color: "#10b981" },
  { id: "amber", label: "アンバー", labelEn: "Amber", color: "#f59e0b" },
];

export const PERMISSION_ROWS: {
  level: PermissionLevel;
  title: string;
  titleEn: string;
  desc: string;
  descEn: string;
}[] = [
  {
    level: "off",
    title: "オフ",
    titleEn: "Off",
    desc: "コマンドを実行しません",
    descEn: "Never execute shell commands",
  },
  {
    level: "ask",
    title: "毎回確認",
    titleEn: "Ask Every Time",
    desc: "実行前に承認を求めます",
    descEn: "Require explicit approval before every execution",
  },
  {
    level: "auto_review",
    title: "自動レビュー",
    titleEn: "Auto-Review",
    desc: "読み取り専用のコマンドは自動で実行し、それ以外は実行前に確認します",
    descEn: "Runs read-only commands automatically and asks before anything else",
  },
  {
    level: "allow_all",
    title: "すべて許可",
    titleEn: "Allow All",
    desc: "エージェントにすべてのコマンド実行を許可します",
    descEn: "Allow agent to execute all commands without prompting",
  },
];

export const VRAM_PRESETS: {
  level: VramProtectionLevel;
  label: string;
  labelEn: string;
  ctxLabel: string;
  ctxLabelEn: string;
  desc: string;
  descEn: string;
}[] = [
  {
    level: "off",
    label: "オフ",
    labelEn: "Off",
    ctxLabel: "手動",
    ctxLabelEn: "Manual",
    desc: "コンテキスト長を自動調整しません",
    descEn: "Do not cap context size automatically",
  },
  {
    level: "relaxed",
    label: "緩和（推奨）",
    labelEn: "Relaxed (Recommended)",
    ctxLabel: "32K ctx",
    ctxLabelEn: "32K ctx",
    desc: "チャット用と自動振り分け用のモデルを同時に動かしても、VRAM を約 2.2 GB 空けておきます",
    descEn: "Leaves ~2.2 GB of VRAM free with the chat and routing models running",
  },
  {
    level: "balanced",
    label: "バランス",
    labelEn: "Balanced",
    ctxLabel: "16K ctx",
    ctxLabelEn: "16K ctx",
    desc: "他アプリと GPU を共有しながら安定動作します",
    descEn: "Stable headroom while sharing GPU with other apps",
  },
  {
    level: "strict",
    label: "厳格",
    labelEn: "Strict",
    ctxLabel: "8K ctx",
    ctxLabelEn: "8K ctx",
    desc: "VRAM 消費を最小限に抑えます",
    descEn: "Minimizes VRAM footprint for tight GPU budgets",
  },
];

export const DEFAULT_MODEL_PARAMS: ModelParams = {
  temperature: 0.7,
  topP: 0.9,
  enableThinking: null,
  topK: null,
  minP: null,
  typicalP: null,
  repeatPenalty: null,
  repeatLastN: null,
  presencePenalty: null,
  frequencyPenalty: null,
  mirostat: null,
  mirostatTau: null,
  mirostatEta: null,
  dryMultiplier: null,
  dryBase: null,
  dryAllowedLength: null,
  xtcProbability: null,
  xtcThreshold: null,
  maxTokens: 2048,
  contextLimit: null,
  seed: null,
  stop: [],
  reasoningEffort: null,
  grammar: null,
  responseFormatJsonSchema: null,
};

export const DEFAULT_SERVER_CONFIG: ServerLaunchConfig = {
  binaryPath: "",
  modelPath: "",
  host: "127.0.0.1",
  port: 1235,
  ctxSize: 32768,
  gpuLayers: 99,
  kvCacheType: "q8_0",
  flashAttn: true,
  sleepIdleSeconds: 0,
  specMode: "off",
  specDraftModelPath: "",
  specDraftNMax: 0,
  cacheReuse: 0,
};

export const INPUT_STYLE = {
  backgroundColor: "var(--bg-input)",
  borderColor: "var(--border-strong)",
  color: "var(--text-primary)",
};

export const HAIRLINE_STYLE = { borderColor: "var(--border-subtle)" };

export const INPUT_CLS =
  "w-full rounded-lg border px-3 py-1.5 text-xs outline-none transition-colors duration-100 focus:border-[var(--accent-border)]";

export const SECONDARY_BTN_CLS =
  "inline-flex items-center gap-1.5 rounded-lg border px-3 py-1.5 text-xs font-medium transition-colors duration-100 hover:bg-black/[0.05] dark:hover:bg-white/[0.06] disabled:opacity-40";

export function parseOptInt(raw: string): number | null {
  const t = raw.trim();
  if (!t) return null;
  const n = Number.parseInt(t, 10);
  return Number.isFinite(n) ? n : null;
}

export function parseOptFloat(raw: string): number | null {
  const t = raw.trim();
  if (!t) return null;
  const n = Number.parseFloat(t);
  return Number.isFinite(n) ? n : null;
}

export interface SettingsTabProps {
  onSavedPulse: (label?: string) => void;
}

export function GroupSheet({
  label,
  action,
  children,
}: {
  label: string;
  action?: ReactNode;
  children: ReactNode;
}) {
  return (
    <section className="space-y-2">
      <div className="flex items-center justify-between px-0.5">
        <h3
          className="text-[11.5px] font-medium"
          style={{ color: "var(--text-secondary)" }}
        >
          {label}
        </h3>
        {action}
      </div>
      <div
        className="settings-group-sheet divide-y rounded-2xl border"
        style={{
          backgroundColor: "var(--bg-surface)",
          borderColor: "var(--border-subtle)",
        }}
      >
        {children}
      </div>
    </section>
  );
}
