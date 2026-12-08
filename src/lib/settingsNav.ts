import {
  Archive,
  Bot,
  Brain,
  Gauge,
  Keyboard,
  Plug,
  Settings,
  Sliders,
} from "lucide-react";

export type SettingsTab =
  | "general"
  | "keybindings"
  | "agent"
  | "params"
  | "memory"
  | "sessions"
  | "connection"
  | "runtime";

export interface SettingsNavEntry {
  id: SettingsTab;
  group: "アプリ" | "アシスタント" | "システム" | "ローカルモデル";
  groupEn: "App" | "Assistant" | "System" | "Local Models";
  label: string;
  labelEn: string;
  icon: typeof Settings;
}

export const SETTINGS_NAV_ENTRIES: SettingsNavEntry[] = [
  {
    id: "general",
    group: "アプリ",
    groupEn: "App",
    label: "一般",
    labelEn: "General",
    icon: Settings,
  },
  {
    id: "keybindings",
    group: "アプリ",
    groupEn: "App",
    label: "ショートカット",
    labelEn: "Shortcuts",
    icon: Keyboard,
  },
  {
    id: "agent",
    group: "アシスタント",
    groupEn: "Assistant",
    label: "エージェント",
    labelEn: "Agent",
    icon: Bot,
  },
  {
    id: "params",
    group: "アシスタント",
    groupEn: "Assistant",
    label: "モデル・推論",
    labelEn: "Model & Sampling",
    icon: Sliders,
  },
  {
    id: "memory",
    group: "アシスタント",
    groupEn: "Assistant",
    label: "メモリ",
    labelEn: "Memory",
    icon: Brain,
  },
  {
    id: "sessions",
    group: "システム",
    groupEn: "System",
    label: "セッション",
    labelEn: "Sessions",
    icon: Archive,
  },
  {
    id: "connection",
    group: "ローカルモデル",
    groupEn: "Local Models",
    label: "接続・API",
    labelEn: "Connection & API",
    icon: Plug,
  },
  {
    id: "runtime",
    group: "ローカルモデル",
    groupEn: "Local Models",
    label: "ランタイム",
    labelEn: "Runtime",
    icon: Gauge,
  },
];

export const SETTINGS_NAV_GROUPS: {
  ja: SettingsNavEntry["group"];
  en: SettingsNavEntry["groupEn"];
}[] = [
  { ja: "アプリ", en: "App" },
  { ja: "アシスタント", en: "Assistant" },
  { ja: "システム", en: "System" },
  { ja: "ローカルモデル", en: "Local Models" },
];
