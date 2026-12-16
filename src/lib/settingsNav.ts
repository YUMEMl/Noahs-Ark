import {
  Archive,
  Bot,
  Boxes,
  Brain,
  Keyboard,
  Plug,
  Server,
  Settings,
  Sliders,
} from "lucide-react";

export type SettingsTab =
  | "general"
  | "keybindings"
  | "sessions"
  | "params"
  | "agent"
  | "memory"
  | "runtime"
  | "server"
  | "connection";

export interface SettingsNavEntry {
  id: SettingsTab;
  group: "アプリ" | "アシスタント" | "モデル";
  groupEn: "App" | "Assistant" | "Models";
  label: string;
  labelEn: string;
  icon: typeof Settings;
}

// 上から「よく使う順」。モデルの入手（runtime）を先に、サーバーの細かい設定と接続先を後に置く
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
    id: "sessions",
    group: "アプリ",
    groupEn: "App",
    label: "チャットとデータ",
    labelEn: "Chats & data",
    icon: Archive,
  },
  {
    id: "params",
    group: "アシスタント",
    groupEn: "Assistant",
    label: "応答の設定",
    labelEn: "Responses",
    icon: Sliders,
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
    id: "memory",
    group: "アシスタント",
    groupEn: "Assistant",
    label: "メモリ",
    labelEn: "Memory",
    icon: Brain,
  },
  {
    id: "runtime",
    group: "モデル",
    groupEn: "Models",
    label: "モデル",
    labelEn: "Models",
    icon: Boxes,
  },
  {
    id: "server",
    group: "モデル",
    groupEn: "Models",
    label: "ローカルサーバー",
    labelEn: "Local server",
    icon: Server,
  },
  {
    id: "connection",
    group: "モデル",
    groupEn: "Models",
    label: "接続・API",
    labelEn: "Connection & API",
    icon: Plug,
  },
];

export const SETTINGS_NAV_GROUPS: {
  ja: SettingsNavEntry["group"];
  en: SettingsNavEntry["groupEn"];
}[] = [
  { ja: "アプリ", en: "App" },
  { ja: "アシスタント", en: "Assistant" },
  { ja: "モデル", en: "Models" },
];
