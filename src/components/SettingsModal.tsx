import { open as openDialog } from "@tauri-apps/plugin-dialog";
import {
  Archive,
  Bot,
  Brain,
  Check,
  ChevronDown,
  ChevronRight,
  Cpu,
  Eye,
  EyeOff,
  FolderOpen,
  Gauge,
  Keyboard,
  Play,
  Plug,
  Plus,
  RefreshCw,
  RotateCcw,
  Settings,
  Sliders,
  Square,
  Terminal,
  Trash2,
  Upload,
  X,
} from "lucide-react";
import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { APP_VERSION, resolveLanguage, tr } from "../lib/i18n";
import { maskServerLogLine } from "../lib/settingsUtils";
import { normalizeShortcutKeyChar } from "../lib/shortcuts";
import { tauriApi } from "../lib/tauri";
import { useChatStore } from "../store/chatStore";
import {
  DEFAULT_AUTO_ROUTER_CONFIG,
  DEFAULT_SHORTCUTS,
  type AccentMode,
  type ConnectionCheckResult,
  type DbStats,
  type DiscoveredServer,
  type FontSizeMode,
  type ModelParams,
  type PermissionLevel,
  type ReasoningEffort,
  type RouterTestResult,
  type ServerLaunchConfig,
  type Session,
  type ShortcutMap,
  type ThemeMode,
  type VramProtectionLevel,
} from "../types/llm";
import { ToggleSwitch } from "./ToggleSwitch";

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

const NAV_GROUPS: { ja: SettingsNavEntry["group"]; en: SettingsNavEntry["groupEn"] }[] = [
  { ja: "アプリ", en: "App" },
  { ja: "アシスタント", en: "Assistant" },
  { ja: "システム", en: "System" },
  { ja: "ローカルモデル", en: "Local Models" },
];

interface SettingsModalProps {
  tab: SettingsTab;
  onNavigate: (tab: SettingsTab) => void;
  onSavedPulse: (label?: string) => void;
}

const REDACTED_KEY_SENTINEL = "__REDACTED_KEEP_EXISTING__";
const REDACTED_PROFILE_KEY_PREFIX = "__REDACTED_PROFILE__:";
const isMaskedKey = (v: string) =>
  v === REDACTED_KEY_SENTINEL || v.startsWith(REDACTED_PROFILE_KEY_PREFIX);

const THEME_OPTIONS: {
  id: ThemeMode;
  label: string;
  bg: string;
  side: string;
  bubble: string;
  line: string;
}[] = [
  {
    id: "dark",
    label: "Graphite",
    bg: "#111317",
    side: "#16181d",
    bubble: "#21252e",
    line: "#2b303c",
  },
  {
    id: "midnight",
    label: "Midnight",
    bg: "#0a0c0f",
    side: "#0e1014",
    bubble: "#191d26",
    line: "#242936",
  },
  {
    id: "light",
    label: "Light",
    bg: "#f7f8fa",
    side: "#f0f2f5",
    bubble: "#e8ecf2",
    line: "#d6dbe4",
  },
];

const ACCENT_OPTIONS: { id: AccentMode; label: string; color: string }[] = [
  { id: "blue", label: "ブルー", color: "#2563eb" },
  { id: "monochrome", label: "モノクロ", color: "#d4d4d8" },
  { id: "emerald", label: "エメラルド", color: "#10b981" },
  { id: "amber", label: "アンバー", color: "#f59e0b" },
];

const PERMISSION_ROWS: {
  level: PermissionLevel;
  title: string;
  desc: string;
}[] = [
  { level: "off", title: "オフ", desc: "コマンドを実行しません" },
  { level: "ask", title: "毎回確認", desc: "実行前に承認を求めます" },
  {
    level: "auto_review",
    title: "自動レビュー",
    desc: "安全な読み取りコマンドのみ自動実行します",
  },
  {
    level: "allow_all",
    title: "すべて許可",
    desc: "エージェントにすべてのコマンド実行を許可します",
  },
];

const VRAM_PRESETS: {
  level: VramProtectionLevel;
  label: string;
  ctxLabel: string;
  desc: string;
}[] = [
  {
    level: "off",
    label: "オフ",
    ctxLabel: "手動",
    desc: "コンテキスト長を自動調整しません",
  },
  {
    level: "relaxed",
    label: "緩和（推奨）",
    ctxLabel: "32K ctx",
    desc: "9B + 126M 同時稼働時に空き VRAM 約 2.2 GB を確保します",
  },
  {
    level: "balanced",
    label: "バランス",
    ctxLabel: "16K ctx",
    desc: "他アプリと GPU を共有しながら安定動作します",
  },
  {
    level: "strict",
    label: "厳格",
    ctxLabel: "8K ctx",
    desc: "VRAM 消費を最小限に抑えます",
  },
];

const DEFAULT_MODEL_PARAMS: ModelParams = {
  temperature: 0.7,
  topP: 0.9,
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
};

function GroupSheet({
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
        className="divide-y rounded-lg border"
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

/**
 * Full-screen Bionic-style native Settings view with instant auto-save
 * and Zustand single-source-of-truth state synchronization.
 */
export function SettingsModal({
  tab,
  onNavigate,
  onSavedPulse,
}: SettingsModalProps) {
  const config = useChatStore((s) => s.config);
  const currentSession = useChatStore((s) => s.currentSession);
  const models = useChatStore((s) => s.models);
  const archivedSessions = useChatStore((s) => s.archivedSessions);
  const memories = useChatStore((s) => s.memories);
  const serverStatus = useChatStore((s) => s.serverStatus);
  const threeTierPreset = useChatStore((s) => s.threeTierPreset);
  const gpuTelemetry = useChatStore((s) => s.gpuTelemetry);
  const ggufModels = useChatStore((s) => s.ggufModels);

  const setApiUrl = useChatStore((s) => s.setApiUrl);
  const setApiKey = useChatStore((s) => s.setApiKey);
  const setModel = useChatStore((s) => s.setModel);
  const updateParams = useChatStore((s) => s.updateParams);
  const setSystemPrompt = useChatStore((s) => s.setSystemPrompt);
  const updatePromptPresets = useChatStore((s) => s.updatePromptPresets);
  const updateParamPresets = useChatStore((s) => s.updateParamPresets);
  const updateProfiles = useChatStore((s) => s.updateProfiles);
  const updateUiPreferences = useChatStore((s) => s.updateUiPreferences);
  const updatePermissionLevel = useChatStore((s) => s.updatePermissionLevel);
  const updateAutoReviewConfig = useChatStore((s) => s.updateAutoReviewConfig);
  const setVramProtection = useChatStore((s) => s.setVramProtection);
  const setAgentMode = useChatStore((s) => s.setAgentMode);
  const setWebSearchEnabled = useChatStore((s) => s.setWebSearchEnabled);
  const updateRagConfig = useChatStore((s) => s.updateRagConfig);
  const checkConnection = useChatStore((s) => s.checkConnection);
  const setRouterConfig = useChatStore((s) => s.setRouterConfig);
  const testRouterConnection = useChatStore((s) => s.testRouterConnection);
  const refreshArchivedSessions = useChatStore(
    (s) => s.refreshArchivedSessions,
  );
  const archiveSession = useChatStore((s) => s.archiveSession);
  const deleteSession = useChatStore((s) => s.deleteSession);
  const importSession = useChatStore((s) => s.importSession);
  const addMemory = useChatStore((s) => s.addMemory);
  const deleteMemory = useChatStore((s) => s.deleteMemory);
  const clearMemories = useChatStore((s) => s.clearMemories);
  const refreshServerStatus = useChatStore((s) => s.refreshServerStatus);
  const updateServerConfig = useChatStore((s) => s.updateServerConfig);
  const startLocalServer = useChatStore((s) => s.startLocalServer);
  const stopLocalServer = useChatStore((s) => s.stopLocalServer);
  const applyThreeTierPresetAndStart = useChatStore(
    (s) => s.applyThreeTierPresetAndStart,
  );
  const clearServerLogs = useChatStore((s) => s.clearServerLogs);
  const refreshGpuTelemetry = useChatStore((s) => s.refreshGpuTelemetry);
  const scanGgufModels = useChatStore((s) => s.scanGgufModels);
  const showToast = useChatStore((s) => s.showToast);

  const importInputRef = useRef<HTMLInputElement | null>(null);

  // Live single-source values derived directly from Zustand `config`
  const ui = config?.ui;
  const routerCfg = config?.router ?? DEFAULT_AUTO_ROUTER_CONFIG;
  const activeParams = currentSession?.params ?? config?.defaultParams ?? DEFAULT_MODEL_PARAMS;
  const shortcuts: ShortcutMap = {
    ...DEFAULT_SHORTCUTS,
    ...(ui?.shortcuts ?? {}),
  };

  // Text draft states (synced whenever config changes; auto-saved onBlur / Enter)
  const [urlDraft, setUrlDraft] = useState(config?.apiUrl ?? "");
  const [apiKeyDraft, setApiKeyDraft] = useState(config?.apiKey ?? "");
  const [showKey, setShowKey] = useState(false);
  const [modelDraft, setModelDraft] = useState(
    currentSession?.model || config?.defaultModel || "",
  );
  const [newProfileName, setNewProfileName] = useState("");
  const [checkResult, setCheckResult] = useState<ConnectionCheckResult | null>(
    null,
  );
  const [checking, setChecking] = useState(false);
  const [discovering, setDiscovering] = useState(false);
  const [discovered, setDiscovered] = useState<DiscoveredServer[] | null>(null);

  const [routerUrlDraft, setRouterUrlDraft] = useState(routerCfg.apiUrl);
  const [routerModelDraft, setRouterModelDraft] = useState(routerCfg.model);
  const [routerTimeoutDraft, setRouterTimeoutDraft] = useState(
    String(routerCfg.timeoutMs),
  );
  const [routerDryDraft, setRouterDryDraft] = useState(
    String(routerCfg.codeDryMultiplier),
  );
  const [routerSamplePrompt, setRouterSamplePrompt] = useState(
    "RustでVecの合計を求める関数を書いて",
  );
  const [routerTesting, setRouterTesting] = useState(false);
  const [routerTestResult, setRouterTestResult] =
    useState<RouterTestResult | null>(null);
  const [routerErr, setRouterErr] = useState<string | null>(null);

  const [autoReviewPromptDraft, setAutoReviewPromptDraft] = useState(
    config?.autoReviewCustomPrompt ?? "",
  );
  const [newPrefixInput, setNewPrefixInput] = useState("");
  const [autoReviewErr, setAutoReviewErr] = useState<string | null>(null);

  const [systemPromptDraft, setSystemPromptDraft] = useState(
    config?.systemPrompt ?? "",
  );
  const [newPresetName, setNewPresetName] = useState("");
  const [newParamPresetName, setNewParamPresetName] = useState("");
  const [showAdvancedSamplers, setShowAdvancedSamplers] = useState(false);
  const [tempDraft, setTempDraft] = useState(activeParams.temperature);
  const [topPDraft, setTopPDraft] = useState(activeParams.topP);
  const [stopDraft, setStopDraft] = useState((activeParams.stop ?? []).join("\n"));
  const [grammarDraft, setGrammarDraft] = useState(activeParams.grammar ?? "");

  const [newMemoryText, setNewMemoryText] = useState("");
  const [shortcutErr, setShortcutErr] = useState<string | null>(null);

  const [dbStats, setDbStats] = useState<DbStats | null>(null);
  const [vacuuming, setVacuuming] = useState(false);

  const [serverDraft, setServerDraft] = useState<ServerLaunchConfig>(
    config?.server ?? {
      binaryPath: "",
      modelPath: "",
      host: "127.0.0.1",
      port: 1235,
      ctxSize: 32768,
      gpuLayers: 99,
      kvCacheType: "q8_0",
      flashAttn: true,
    },
  );
  const [serverBusy, setServerBusy] = useState(false);
  const [serverErr, setServerErr] = useState<string | null>(null);
  const [ggufScanDir, setGgufScanDir] = useState("");
  const [scanningGguf, setScanningGguf] = useState(false);

  // Sync text drafts whenever authoritative store `config` changes
  useEffect(() => {
    if (!config) return;
    setUrlDraft(config.apiUrl);
    setApiKeyDraft(config.apiKey ?? "");
    setModelDraft(currentSession?.model || config.defaultModel || "");
    setSystemPromptDraft(config.systemPrompt);
    setAutoReviewPromptDraft(config.autoReviewCustomPrompt ?? "");
    setServerDraft(config.server);
    const rc = config.router ?? DEFAULT_AUTO_ROUTER_CONFIG;
    setRouterUrlDraft(rc.apiUrl);
    setRouterModelDraft(rc.model);
    setRouterTimeoutDraft(String(rc.timeoutMs));
    setRouterDryDraft(String(rc.codeDryMultiplier));
  }, [config, currentSession?.model]);

  useEffect(() => {
    setTempDraft(activeParams.temperature);
    setTopPDraft(activeParams.topP);
    setStopDraft((activeParams.stop ?? []).join("\n"));
    setGrammarDraft(activeParams.grammar ?? "");
  }, [activeParams]);

  useEffect(() => {
    void tauriApi.getDbStats().then(setDbStats).catch(() => {});
    void refreshArchivedSessions();
    void refreshServerStatus();
    void refreshGpuTelemetry();
  }, [refreshArchivedSessions, refreshServerStatus, refreshGpuTelemetry]);

  const handlePickServerFile = async (
    field: "binaryPath" | "modelPath" | "mmprojPath" | "routerModelPath",
    kind: "exe" | "gguf",
  ) => {
    try {
      const selected = await openDialog({
        multiple: false,
        filters:
          kind === "exe"
            ? [{ name: "Executable", extensions: ["exe"] }]
            : [{ name: "GGUF Model", extensions: ["gguf"] }],
      });
      if (typeof selected === "string" && selected) {
        const next = { ...serverDraft, [field]: selected };
        setServerDraft(next);
        void updateServerConfig(next);
        onSavedPulse();
      }
    } catch (err) {
      setServerErr(err instanceof Error ? err.message : String(err));
    }
  };

  const maskServerLogs = ui?.maskServerLogs ?? false;
  const displayedLogs = useMemo(() => {
    const raw = serverStatus.logs ?? [];
    return maskServerLogs ? raw.map(maskServerLogLine) : raw;
  }, [serverStatus.logs, maskServerLogs]);

  if (!config || !ui) return null;

  const patchUi = async (patch: Partial<typeof ui>) => {
    await updateUiPreferences({ ...ui, ...patch });
    onSavedPulse();
  };

  const patchRouter = async (patch: Partial<typeof routerCfg>) => {
    setRouterErr(null);
    const next = { ...routerCfg, ...patch };
    try {
      await setRouterConfig(next);
      onSavedPulse();
    } catch (err) {
      setRouterErr(err instanceof Error ? err.message : String(err));
    }
  };

  const patchParams = async (patch: Partial<ModelParams>) => {
    await updateParams({ ...activeParams, ...patch });
    onSavedPulse();
  };

  const commitRouterTextFields = async () => {
    const timeoutMs = Number.parseInt(routerTimeoutDraft.trim(), 10);
    const codeDryMultiplier = Number.parseFloat(routerDryDraft.trim());
    if (!Number.isFinite(timeoutMs) || timeoutMs < 200 || timeoutMs > 10000) {
      setRouterErr("タイムアウトは 200〜10000 ms で指定してください");
      return;
    }
    if (
      !Number.isFinite(codeDryMultiplier) ||
      codeDryMultiplier < 0 ||
      codeDryMultiplier > 5
    ) {
      setRouterErr("DRY multiplier は 0.0〜5.0 で指定してください");
      return;
    }
    await patchRouter({
      apiUrl: routerUrlDraft.trim(),
      model: routerModelDraft.trim() || DEFAULT_AUTO_ROUTER_CONFIG.model,
      timeoutMs,
      codeDryMultiplier,
    });
  };

  const handleShortcutChange = async (field: keyof ShortcutMap, raw: string) => {
    const ch = normalizeShortcutKeyChar(raw);
    if (!ch) return;
    const next: ShortcutMap = { ...shortcuts, [field]: ch };
    const vals = Object.values(next).map((v) => v.trim().toLowerCase());
    if (new Set(vals).size !== vals.length) {
      setShortcutErr("同じキーが別のショートカットに割り当てられています");
      return;
    }
    setShortcutErr(null);
    await patchUi({ shortcuts: next });
  };

  const handleAddPrefix = async () => {
    const candidate = newPrefixInput.trim().toLowerCase();
    if (!candidate) return;
    setAutoReviewErr(null);
    const cur = config.autoReviewExtraReadonlyPrefixes ?? [];
    const next = cur.includes(candidate) ? cur : [...cur, candidate];
    try {
      await updateAutoReviewConfig(autoReviewPromptDraft, next);
      setNewPrefixInput("");
      onSavedPulse();
    } catch (err) {
      setAutoReviewErr(err instanceof Error ? err.message : String(err));
    }
  };

  const handleRemovePrefix = async (prefix: string) => {
    setAutoReviewErr(null);
    const cur = config.autoReviewExtraReadonlyPrefixes ?? [];
    try {
      await updateAutoReviewConfig(
        autoReviewPromptDraft,
        cur.filter((p) => p !== prefix),
      );
      onSavedPulse();
    } catch (err) {
      setAutoReviewErr(err instanceof Error ? err.message : String(err));
    }
  };

  const handleCommitAutoReviewPrompt = async () => {
    if (autoReviewPromptDraft.trim() === (config.autoReviewCustomPrompt ?? "").trim()) {
      return;
    }
    setAutoReviewErr(null);
    try {
      await updateAutoReviewConfig(
        autoReviewPromptDraft,
        config.autoReviewExtraReadonlyPrefixes ?? [],
      );
      onSavedPulse();
    } catch (err) {
      setAutoReviewErr(err instanceof Error ? err.message : String(err));
    }
  };

  const handleTestConnection = async () => {
    setChecking(true);
    try {
      const res = await checkConnection(urlDraft, apiKeyDraft);
      setCheckResult(res);
      if (res.ok && res.models.length > 0 && !modelDraft.trim()) {
        setModelDraft(res.models[0]);
        await setModel(res.models[0]);
      }
    } catch (err) {
      setCheckResult({
        ok: false,
        latencyMs: 0,
        modelCount: 0,
        models: [],
        error: err instanceof Error ? err.message : String(err),
      });
    } finally {
      setChecking(false);
    }
  };

  const handleDiscover = async () => {
    setDiscovering(true);
    try {
      const found = await tauriApi.discoverLocalServers();
      setDiscovered(found);
    } finally {
      setDiscovering(false);
    }
  };

  const handleTestRouter = async () => {
    setRouterTesting(true);
    setRouterTestResult(null);
    try {
      await commitRouterTextFields();
      const latest = useChatStore.getState().config?.router ?? routerCfg;
      const res = await testRouterConnection(latest, routerSamplePrompt);
      setRouterTestResult(res);
    } catch (err) {
      setRouterTestResult({
        ok: false,
        route: "fallback",
        latencyMs: 0,
        rawOutput: null,
        error: err instanceof Error ? err.message : String(err),
      });
    } finally {
      setRouterTesting(false);
    }
  };

  const handleAddProfile = async () => {
    const name = newProfileName.trim();
    const apiUrl = urlDraft.trim();
    if (!name || !apiUrl) return;
    await updateProfiles([
      ...config.profiles,
      {
        id: `prof-${Date.now()}`,
        name,
        apiUrl,
        apiKey: apiKeyDraft.trim(),
        defaultModel: modelDraft.trim(),
      },
    ]);
    setNewProfileName("");
    onSavedPulse();
  };

  const handleAddParamPreset = async () => {
    const name = newParamPresetName.trim();
    if (!name) return;
    const p = activeParams;
    await updateParamPresets([
      ...(config.paramPresets ?? []),
      {
        id: `pp-${Date.now()}`,
        name,
        description: `T:${p.temperature.toFixed(2)} · P:${p.topP.toFixed(2)}${p.dryMultiplier ? ` · DRY:${p.dryMultiplier}` : ""}`,
        params: p,
      },
    ]);
    setNewParamPresetName("");
    onSavedPulse();
  };

  const handleAddPromptPreset = async () => {
    const name = newPresetName.trim();
    const content = systemPromptDraft.trim();
    if (!name || !content) return;
    await updatePromptPresets([
      ...config.promptPresets,
      { id: `custom-${Date.now()}`, name, content },
    ]);
    setNewPresetName("");
    onSavedPulse();
  };

  const handleVacuum = async () => {
    setVacuuming(true);
    try {
      const next = await tauriApi.vacuumDb();
      setDbStats(next);
      showToast("データベースを最適化しました");
    } finally {
      setVacuuming(false);
    }
  };

  const handleImportJsonFile = async (file: File) => {
    try {
      const raw = await file.text();
      const parsed = JSON.parse(raw) as Session;
      await importSession(parsed);
      showToast(`「${parsed.title || file.name}」をインポートしました`);
    } catch (err) {
      showToast(
        `インポート失敗: ${err instanceof Error ? err.message : String(err)}`,
        "info",
      );
    }
  };

  const handleServerStart = async () => {
    setServerBusy(true);
    setServerErr(null);
    try {
      await updateServerConfig(serverDraft);
      await startLocalServer(serverDraft);
      showToast("ローカルサーバーを起動しました");
    } catch (err) {
      setServerErr(err instanceof Error ? err.message : String(err));
    } finally {
      setServerBusy(false);
    }
  };

  const handleServerStop = async () => {
    setServerBusy(true);
    setServerErr(null);
    try {
      await stopLocalServer();
      showToast("ローカルサーバーを停止しました", "info");
    } catch (err) {
      setServerErr(err instanceof Error ? err.message : String(err));
    } finally {
      setServerBusy(false);
    }
  };

  const handleScanGguf = async () => {
    setScanningGguf(true);
    try {
      await scanGgufModels(ggufScanDir.trim() || undefined);
    } finally {
      setScanningGguf(false);
    }
  };

  const parseOptInt = (raw: string): number | null => {
    const t = raw.trim();
    if (!t) return null;
    const n = Number.parseInt(t, 10);
    return Number.isFinite(n) ? n : null;
  };
  const parseOptFloat = (raw: string): number | null => {
    const t = raw.trim();
    if (!t) return null;
    const n = Number.parseFloat(t);
    return Number.isFinite(n) ? n : null;
  };

  const inputStyle = {
    backgroundColor: "var(--bg-input)",
    borderColor: "var(--border-subtle)",
    color: "var(--text-primary)",
  };
  const hairline = { borderColor: "var(--border-subtle)" };
  const inputCls =
    "w-full rounded-md border px-2.5 py-1.5 text-xs outline-none transition-colors duration-100 focus:border-[var(--accent)]";
  const secondaryBtnCls =
    "inline-flex items-center gap-1.5 rounded-md border px-2.5 py-1.5 text-xs font-medium transition-colors duration-100 hover:bg-black/[0.05] dark:hover:bg-white/[0.05] disabled:opacity-40";

  const activeAccent: AccentMode =
    ui.accent === "indigo" || !ui.accent ? "blue" : ui.accent;
  const lang = resolveLanguage(ui.language);
  const activeVram: VramProtectionLevel = config.vramProtection ?? "relaxed";
  const extraPrefixes = config.autoReviewExtraReadonlyPrefixes ?? [];

  return (
    <div
      className="animate-view-in flex min-h-0 flex-1 overflow-hidden text-sm"
      style={{
        backgroundColor: "var(--bg-app)",
        color: "var(--text-primary)",
      }}
    >
      {/* 左 220px ナビゲーション（検索欄なし・無駄のない 8 ページ構成・選択行ソリッドブルー） */}
      <nav
        className="flex w-[220px] shrink-0 flex-col border-r px-2.5 py-3"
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
                        className={`flex w-full items-center gap-2 rounded-md px-2.5 py-1.5 text-left text-[12.5px] transition-colors duration-100 ${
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
          LLM Desktop v{APP_VERSION}
        </div>
      </nav>

      {/* 右ペイン：中央寄せ max-w-[680px]・全項目オートセーブ */}
      <div className="flex-1 overflow-y-auto px-6 py-6">
        <div
          key={tab}
          className="animate-view-in mx-auto max-w-[680px] space-y-6"
        >
          {/* 1. 一般（言語・通知・送信キー・外観・アプリ情報統合） */}
          {tab === "general" && (
            <>
              <GroupSheet label={tr(lang, "言語・動作", "Language & Behavior")}>
                <div className="flex items-center justify-between gap-4 px-4 py-3">
                  <div>
                    <p className="text-xs font-medium">
                      {tr(lang, "表示言語", "Display Language")}
                    </p>
                    <p
                      className="mt-0.5 text-[11px]"
                      style={{ color: "var(--text-secondary)" }}
                    >
                      {tr(
                        lang,
                        "インターフェースの表示言語を切り替えます",
                        "Switch the interface language (Japanese / English)",
                      )}
                    </p>
                  </div>
                  <div className="flex gap-1.5">
                    {(
                      [
                        { id: "ja", label: "日本語" },
                        { id: "en", label: "English" },
                      ] as const
                    ).map((opt) => {
                      const active = lang === opt.id;
                      return (
                        <button
                          key={opt.id}
                          type="button"
                          onClick={() => void patchUi({ language: opt.id })}
                          className="rounded-md border px-3 py-1 text-xs transition-colors duration-100"
                          style={{
                            backgroundColor: active
                              ? "var(--nav-active-bg)"
                              : "transparent",
                            borderColor: active
                              ? "var(--accent)"
                              : "var(--border-subtle)",
                          }}
                        >
                          {opt.label}
                        </button>
                      );
                    })}
                  </div>
                </div>
                <div
                  className="flex items-center justify-between gap-4 px-4 py-3"
                  style={hairline}
                >
                  <div>
                    <p className="text-xs font-medium">
                      {tr(lang, "応答完了時に通知", "Notify on completion")}
                    </p>
                    <p
                      className="mt-0.5 text-[11px]"
                      style={{ color: "var(--text-secondary)" }}
                    >
                      {tr(
                        lang,
                        "バックグラウンド中に生成が終わると通知します",
                        "Send a desktop notification when generation finishes in the background",
                      )}
                    </p>
                  </div>
                  <ToggleSwitch
                    checked={Boolean(ui.notifyOnComplete)}
                    onChange={(v) => void patchUi({ notifyOnComplete: v })}
                    ariaLabel={tr(lang, "応答完了時に通知", "Notify on completion")}
                  />
                </div>
                <div
                  className="flex items-center justify-between gap-4 px-4 py-3"
                  style={hairline}
                >
                  <div>
                    <p className="text-xs font-medium">
                      {tr(lang, "Enter キーで送信", "Send on Enter")}
                    </p>
                    <p
                      className="mt-0.5 text-[11px]"
                      style={{ color: "var(--text-secondary)" }}
                    >
                      {tr(
                        lang,
                        "オフにすると Ctrl+Enter で送信、Enter で改行します",
                        "When off, use Ctrl+Enter to send and Enter for a new line",
                      )}
                    </p>
                  </div>
                  <ToggleSwitch
                    checked={ui.sendOnEnter !== false}
                    onChange={(v) => void patchUi({ sendOnEnter: v })}
                    ariaLabel={tr(lang, "Enterキーで送信", "Send on Enter")}
                  />
                </div>
              </GroupSheet>

              <GroupSheet label="テーマ・外観">
                <div className="grid grid-cols-3 gap-2.5 p-3.5">
                  {THEME_OPTIONS.map((t) => {
                    const active = (ui.theme ?? "dark") === t.id;
                    return (
                      <button
                        key={t.id}
                        type="button"
                        onClick={() => void patchUi({ theme: t.id })}
                        className="flex flex-col overflow-hidden rounded-md border p-2 text-left transition-colors duration-100"
                        style={{
                          backgroundColor: active
                            ? "var(--nav-active-bg)"
                            : "transparent",
                          borderColor: active
                            ? "var(--accent)"
                            : "var(--border-subtle)",
                        }}
                      >
                        <div
                          className="mb-2 flex h-11 w-full overflow-hidden rounded-[4px] border"
                          style={{
                            backgroundColor: t.bg,
                            borderColor: t.line,
                          }}
                        >
                          <div
                            className="flex w-5 flex-col gap-1 border-r p-1"
                            style={{
                              backgroundColor: t.side,
                              borderColor: t.line,
                            }}
                          >
                            <span
                              className="h-1 w-2.5 rounded-[2px]"
                              style={{ backgroundColor: "var(--accent)" }}
                            />
                            <span
                              className="h-1 w-3 rounded-[2px] opacity-40"
                              style={{ backgroundColor: t.line }}
                            />
                          </div>
                          <div className="flex flex-1 flex-col justify-between p-1.5">
                            <div className="flex justify-end">
                              <span
                                className="h-1.5 w-7 rounded-[2px]"
                                style={{ backgroundColor: t.bubble }}
                              />
                            </div>
                            <span
                              className="block h-1 w-10 rounded-[2px]"
                              style={{ backgroundColor: t.line }}
                            />
                          </div>
                        </div>
                        <div className="flex items-center justify-between px-0.5">
                          <span className="text-xs font-medium">{t.label}</span>
                          {active && (
                            <Check
                              className="h-3.5 w-3.5"
                              style={{ color: "var(--accent)" }}
                            />
                          )}
                        </div>
                      </button>
                    );
                  })}
                </div>

                <div
                  className="flex flex-wrap items-center justify-between gap-3 px-4 py-3"
                  style={hairline}
                >
                  <span className="text-xs font-medium">アクセント</span>
                  <div className="flex flex-wrap gap-1.5">
                    {ACCENT_OPTIONS.map((opt) => {
                      const active = activeAccent === opt.id;
                      return (
                        <button
                          key={opt.id}
                          type="button"
                          onClick={() => void patchUi({ accent: opt.id })}
                          className="flex items-center gap-1.5 rounded-md border px-2.5 py-1 text-xs transition-colors duration-100"
                          style={{
                            backgroundColor: active
                              ? "var(--nav-active-bg)"
                              : "transparent",
                            borderColor: active
                              ? "var(--accent)"
                              : "var(--border-subtle)",
                          }}
                        >
                          <span
                            className="h-2.5 w-2.5 rounded-full"
                            style={{ backgroundColor: opt.color }}
                          />
                          {opt.label}
                        </button>
                      );
                    })}
                  </div>
                </div>

                <div
                  className="flex flex-wrap items-center justify-between gap-3 px-4 py-3"
                  style={hairline}
                >
                  <span className="text-xs font-medium">本文サイズ</span>
                  <div className="flex gap-1.5">
                    {(
                      [
                        { id: "sm", label: "小" },
                        { id: "md", label: "標準" },
                        { id: "lg", label: "大" },
                      ] as const
                    ).map((opt) => {
                      const active = (ui.fontSize ?? "md") === opt.id;
                      return (
                        <button
                          key={opt.id}
                          type="button"
                          onClick={() =>
                            void patchUi({ fontSize: opt.id as FontSizeMode })
                          }
                          className="rounded-md border px-3.5 py-1 text-xs transition-colors duration-100"
                          style={{
                            backgroundColor: active
                              ? "var(--nav-active-bg)"
                              : "transparent",
                            borderColor: active
                              ? "var(--accent)"
                              : "var(--border-subtle)",
                          }}
                        >
                          {opt.label}
                        </button>
                      );
                    })}
                  </div>
                </div>
              </GroupSheet>

              <GroupSheet label="表示">
                <div className="flex items-center justify-between gap-4 px-4 py-3">
                  <div>
                    <p className="text-xs font-medium">下部ステータスバー</p>
                    <p
                      className="mt-0.5 text-[11px]"
                      style={{ color: "var(--text-secondary)" }}
                    >
                      接続・モデル・VRAM を画面最下部に常時表示します
                    </p>
                  </div>
                  <ToggleSwitch
                    checked={ui.showStatusBar === true}
                    onChange={(v) => void patchUi({ showStatusBar: v })}
                    ariaLabel="下部ステータスバーを表示"
                  />
                </div>
                <div
                  className="flex items-center justify-between gap-4 px-4 py-3"
                  style={hairline}
                >
                  <div>
                    <p className="text-xs font-medium">コード行番号</p>
                    <p
                      className="mt-0.5 text-[11px]"
                      style={{ color: "var(--text-secondary)" }}
                    >
                      コードブロック左端に行番号を表示します
                    </p>
                  </div>
                  <ToggleSwitch
                    checked={ui.showCodeLineNumbers !== false}
                    onChange={(v) => void patchUi({ showCodeLineNumbers: v })}
                    ariaLabel="コード行番号を表示"
                  />
                </div>
                <div
                  className="flex items-center justify-between gap-4 px-4 py-3"
                  style={hairline}
                >
                  <div>
                    <p className="text-xs font-medium">思考ブロックを自動で閉じる</p>
                    <p
                      className="mt-0.5 text-[11px]"
                      style={{ color: "var(--text-secondary)" }}
                    >
                      回答完了後に思考プロセスを折りたたみます
                    </p>
                  </div>
                  <ToggleSwitch
                    checked={ui.autoCollapseThink !== false}
                    onChange={(v) => void patchUi({ autoCollapseThink: v })}
                    ariaLabel={tr(lang, "思考ブロックを自動で閉じる", "Auto-collapse thinking blocks")}
                  />
                </div>
              </GroupSheet>

              <GroupSheet label={tr(lang, "アプリ情報", "About")}>
                <div className="flex items-center justify-between gap-4 px-4 py-3 text-xs">
                  <span style={{ color: "var(--text-secondary)" }}>
                    {tr(lang, "アプリケーション", "Application")}
                  </span>
                  <span className="font-medium">LLM Desktop (Noah&apos;s Ark)</span>
                </div>
                <div
                  className="flex items-center justify-between gap-4 px-4 py-3 text-xs"
                  style={hairline}
                >
                  <span style={{ color: "var(--text-secondary)" }}>
                    {tr(lang, "バージョン", "Version")}
                  </span>
                  <span className="font-mono tabular-nums">v{APP_VERSION}</span>
                </div>
                <div
                  className="flex items-center justify-between gap-4 px-4 py-3 text-xs"
                  style={hairline}
                >
                  <span style={{ color: "var(--text-secondary)" }}>
                    {tr(lang, "ライセンス", "License")}
                  </span>
                  <span className="font-mono">MIT License</span>
                </div>
                <div
                  className="flex items-center justify-between gap-4 px-4 py-3 text-xs"
                  style={hairline}
                >
                  <span style={{ color: "var(--text-secondary)" }}>
                    {tr(lang, "リポジトリ", "Repository")}
                  </span>
                  <span
                    className="font-mono text-[11px]"
                    style={{ color: "var(--text-secondary)" }}
                  >
                    github.com/YUMEMl/Noahs-Ark
                  </span>
                </div>
              </GroupSheet>
            </>
          )}

          {/* 2. ショートカット */}
          {tab === "keybindings" && (
            <>
              <GroupSheet
                label="グローバルショートカット"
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
                    既定に戻す
                  </button>
                }
              >
                {(
                  [
                    { key: "palette", label: "コマンドパレット" },
                    { key: "newChat", label: "新規チャット" },
                    { key: "toggleSidebar", label: "左サイドバー開閉" },
                    { key: "toggleInspector", label: "右インスペクター開閉" },
                    { key: "openSettings", label: "設定を開く" },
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
                  <p className="px-4 py-2 text-xs text-rose-400">
                    {shortcutErr}
                  </p>
                )}
              </GroupSheet>

              <GroupSheet label="入力欄操作">
                <div className="grid grid-cols-2 gap-x-6 gap-y-2 px-4 py-3 text-xs">
                  <div className="flex items-center justify-between">
                    <span style={{ color: "var(--text-secondary)" }}>
                      ファイル参照
                    </span>
                    <span className="ui-kbd">@</span>
                  </div>
                  <div className="flex items-center justify-between">
                    <span style={{ color: "var(--text-secondary)" }}>
                      コマンド実行
                    </span>
                    <span className="ui-kbd">/</span>
                  </div>
                  <div className="flex items-center justify-between">
                    <span style={{ color: "var(--text-secondary)" }}>
                      入力履歴
                    </span>
                    <span className="ui-kbd">↑ / ↓</span>
                  </div>
                  <div className="flex items-center justify-between">
                    <span style={{ color: "var(--text-secondary)" }}>
                      停止 / 戻る
                    </span>
                    <span className="ui-kbd">Esc</span>
                  </div>
                </div>
              </GroupSheet>
            </>
          )}

          {/* 3. エージェント（権限・ツール・Auto-Router 126M・自動レビュー指針） */}
          {tab === "agent" && (
            <>
              <GroupSheet label="Auto-Router（126M 意図分類）">
                <div className="flex items-center justify-between gap-4 px-4 py-3">
                  <div>
                    <p className="text-xs font-medium">Auto-Router を有効化</p>
                    <p
                      className="mt-0.5 text-[11px]"
                      style={{ color: "var(--text-secondary)" }}
                    >
                      入力に応じて DRY・RAG・Agent をターン単位で自動切替します
                    </p>
                  </div>
                  <ToggleSwitch
                    checked={routerCfg.enabled}
                    onChange={(v) => void patchRouter({ enabled: v })}
                    ariaLabel="Auto-Routerを有効化"
                  />
                </div>

                <div className="space-y-3 p-4" style={hairline}>
                  <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                    <div>
                      <label className="mb-1 block text-xs font-medium">
                        ルーター URL
                      </label>
                      <input
                        type="text"
                        value={routerUrlDraft}
                        onChange={(e) => setRouterUrlDraft(e.target.value)}
                        onBlur={() => void commitRouterTextFields()}
                        placeholder="http://127.0.0.1:1236"
                        className={`${inputCls} font-mono`}
                        style={inputStyle}
                      />
                    </div>
                    <div>
                      <label className="mb-1 block text-xs font-medium">
                        ルーターモデル
                      </label>
                      <input
                        type="text"
                        value={routerModelDraft}
                        onChange={(e) => setRouterModelDraft(e.target.value)}
                        onBlur={() => void commitRouterTextFields()}
                        placeholder="noahs-ark-router-126m"
                        className={`${inputCls} font-mono`}
                        style={inputStyle}
                      />
                    </div>
                  </div>

                  <div className="grid grid-cols-2 gap-3">
                    <div>
                      <label className="mb-1 block text-xs font-medium">
                        タイムアウト (ms)
                      </label>
                      <input
                        type="number"
                        min={200}
                        max={10000}
                        step={100}
                        value={routerTimeoutDraft}
                        onChange={(e) => setRouterTimeoutDraft(e.target.value)}
                        onBlur={() => void commitRouterTextFields()}
                        className={`${inputCls} font-mono tabular-nums`}
                        style={inputStyle}
                      />
                    </div>
                    <div>
                      <label className="mb-1 block text-xs font-medium">
                        code 判定時 DRY
                      </label>
                      <input
                        type="number"
                        min={0}
                        max={5}
                        step={0.1}
                        value={routerDryDraft}
                        onChange={(e) => setRouterDryDraft(e.target.value)}
                        onBlur={() => void commitRouterTextFields()}
                        className={`${inputCls} font-mono tabular-nums`}
                        style={inputStyle}
                      />
                    </div>
                  </div>
                  {routerErr && (
                    <p className="text-xs text-rose-400">{routerErr}</p>
                  )}
                </div>

                <div
                  className="flex items-center justify-between gap-4 px-4 py-2.5"
                  style={hairline}
                >
                  <span className="text-xs">rag 判定時にローカル RAG を自動実行</span>
                  <ToggleSwitch
                    checked={routerCfg.autoEnableRag}
                    onChange={(v) => void patchRouter({ autoEnableRag: v })}
                    ariaLabel="rag判定時の自動RAG"
                  />
                </div>
                <div
                  className="flex items-center justify-between gap-4 px-4 py-2.5"
                  style={hairline}
                >
                  <span className="text-xs">
                    agent 判定時に Agent を自動有効化
                  </span>
                  <ToggleSwitch
                    checked={routerCfg.autoEnableAgent}
                    onChange={(v) => void patchRouter({ autoEnableAgent: v })}
                    ariaLabel="agent判定時の自動Agent"
                  />
                </div>

                <div className="space-y-2 p-4" style={hairline}>
                  <div className="flex gap-2">
                    <input
                      type="text"
                      value={routerSamplePrompt}
                      onChange={(e) => setRouterSamplePrompt(e.target.value)}
                      placeholder="分類テスト入力"
                      className={`${inputCls} flex-1`}
                      style={inputStyle}
                    />
                    <button
                      type="button"
                      onClick={() => void handleTestRouter()}
                      disabled={routerTesting}
                      className={secondaryBtnCls}
                      style={{ borderColor: "var(--border-subtle)" }}
                    >
                      {routerTesting ? "分類中..." : "分類テスト"}
                    </button>
                  </div>
                  {routerTestResult && (
                    <p
                      className={`font-mono text-xs tabular-nums ${
                        routerTestResult.ok
                          ? "text-emerald-400"
                          : "text-rose-400"
                      }`}
                    >
                      {routerTestResult.ok
                        ? `route=${routerTestResult.route} · ${routerTestResult.latencyMs}ms`
                        : `フォールバック: ${routerTestResult.error ?? "error"} (${routerTestResult.latencyMs}ms)`}
                    </p>
                  )}
                </div>
              </GroupSheet>

              <GroupSheet label="ツール連携">
                <div className="flex items-center justify-between gap-4 px-4 py-3">
                  <div>
                    <p className="text-xs font-medium">自律エージェント</p>
                    <p
                      className="mt-0.5 text-[11px]"
                      style={{ color: "var(--text-secondary)" }}
                    >
                      ファイル読込・検索・編集・コマンド実行ツールを使います
                    </p>
                  </div>
                  <ToggleSwitch
                    checked={config.agentMode}
                    onChange={(v) => {
                      void setAgentMode(v);
                      onSavedPulse();
                    }}
                    ariaLabel="自律エージェント"
                  />
                </div>
                <div
                  className="flex items-center justify-between gap-4 px-4 py-3"
                  style={hairline}
                >
                  <div>
                    <p className="text-xs font-medium">ローカル RAG</p>
                    <p
                      className="mt-0.5 text-[11px]"
                      style={{ color: "var(--text-secondary)" }}
                    >
                      登録ドキュメントから関連抜粋を自動で参照します
                    </p>
                  </div>
                  <ToggleSwitch
                    checked={config.rag.enabled}
                    onChange={(v) => {
                      void updateRagConfig({ ...config.rag, enabled: v });
                      onSavedPulse();
                    }}
                    ariaLabel="ローカルRAG"
                  />
                </div>
                <div
                  className="flex items-center justify-between gap-4 px-4 py-3"
                  style={hairline}
                >
                  <div>
                    <p className="text-xs font-medium">Web 検索</p>
                    <p
                      className="mt-0.5 text-[11px]"
                      style={{ color: "var(--text-secondary)" }}
                    >
                      最新情報が必要なときに DuckDuckGo 検索結果を付与します
                    </p>
                  </div>
                  <ToggleSwitch
                    checked={config.webSearchEnabled}
                    onChange={(v) => {
                      void setWebSearchEnabled(v);
                      onSavedPulse();
                    }}
                    ariaLabel="Web検索"
                  />
                </div>
              </GroupSheet>

              <GroupSheet label="コマンド実行権限">
                {PERMISSION_ROWS.map((row) => {
                  const selected =
                    (config.permissionLevel ?? "off") === row.level;
                  return (
                    <button
                      key={row.level}
                      type="button"
                      onClick={() => {
                        void updatePermissionLevel(row.level);
                        onSavedPulse();
                      }}
                      className="flex w-full items-center justify-between gap-3 px-4 py-2.5 text-left transition-colors duration-100 hover:bg-black/[0.03] dark:hover:bg-white/[0.03]"
                      style={hairline}
                    >
                      <div>
                        <p className="text-xs font-medium">{row.title}</p>
                        <p
                          className="mt-0.5 text-[11px]"
                          style={{ color: "var(--text-secondary)" }}
                        >
                          {row.desc}
                        </p>
                      </div>
                      <span
                        className="flex h-4 w-4 shrink-0 items-center justify-center rounded-full border"
                        style={{
                          borderColor: selected
                            ? "var(--accent)"
                            : "var(--border-strong)",
                          backgroundColor: selected
                            ? "var(--accent)"
                            : "transparent",
                          color: "var(--accent-fg)",
                        }}
                      >
                        {selected && <Check className="h-2.5 w-2.5" />}
                      </span>
                    </button>
                  );
                })}
              </GroupSheet>

              <GroupSheet label="自動レビュー設定">
                <div className="space-y-2 p-4">
                  <div className="flex items-center justify-between">
                    <label className="text-xs font-medium">カスタム指針</label>
                    <span
                      className="font-mono text-[10.5px]"
                      style={{ color: "var(--text-muted)" }}
                    >
                      {autoReviewPromptDraft.length} / 2000
                    </span>
                  </div>
                  <textarea
                    rows={3}
                    value={autoReviewPromptDraft}
                    onChange={(e) => setAutoReviewPromptDraft(e.target.value)}
                    onBlur={() => void handleCommitAutoReviewPrompt()}
                    placeholder="自動レビュー時に適用する追加指示を入力..."
                    className={inputCls}
                    style={inputStyle}
                  />
                </div>

                <div className="space-y-2.5 p-4" style={hairline}>
                  <p className="text-xs font-medium">
                    追加の読み取り専用コマンド
                  </p>
                  <div className="flex gap-2">
                    <input
                      type="text"
                      value={newPrefixInput}
                      onChange={(e) => setNewPrefixInput(e.target.value)}
                      onKeyDown={(e) => {
                        if (e.key === "Enter") {
                          e.preventDefault();
                          void handleAddPrefix();
                        }
                      }}
                      placeholder="例: fd, wc, tree, jq"
                      className={`${inputCls} flex-1 font-mono`}
                      style={inputStyle}
                    />
                    <button
                      type="button"
                      onClick={() => void handleAddPrefix()}
                      disabled={!newPrefixInput.trim()}
                      className={secondaryBtnCls}
                      style={{ borderColor: "var(--border-subtle)" }}
                    >
                      <Plus className="h-3.5 w-3.5" />
                      追加
                    </button>
                  </div>
                  {autoReviewErr && (
                    <p className="text-xs text-rose-400">{autoReviewErr}</p>
                  )}
                  {extraPrefixes.length > 0 && (
                    <div className="flex flex-wrap gap-1.5">
                      {extraPrefixes.map((prefix) => (
                        <span
                          key={prefix}
                          className="inline-flex items-center gap-1 rounded-md border px-2 py-0.5 font-mono text-[11px]"
                          style={{
                            borderColor: "var(--border-strong)",
                            backgroundColor: "var(--bg-input)",
                          }}
                        >
                          {prefix}
                          <button
                            type="button"
                            onClick={() => void handleRemovePrefix(prefix)}
                            className="opacity-60 hover:text-rose-400 hover:opacity-100"
                            aria-label={`${prefix} を削除`}
                          >
                            <X className="h-3 w-3" />
                          </button>
                        </span>
                      ))}
                    </div>
                  )}
                </div>
              </GroupSheet>
            </>
          )}

          {/* 4. モデル・推論（プリセット・サンプラー・システムプロンプト統合） */}
          {tab === "params" && (
            <>
              <GroupSheet
                label="プリセット"
                action={
                  <button
                    type="button"
                    onClick={() => {
                      void updateParams(DEFAULT_MODEL_PARAMS);
                      onSavedPulse();
                    }}
                    className={secondaryBtnCls}
                    style={{
                      borderColor: "var(--border-subtle)",
                      color: "var(--text-secondary)",
                    }}
                  >
                    <RotateCcw className="h-3 w-3" />
                    初期値
                  </button>
                }
              >
                <div className="space-y-3 p-3.5">
                  <div className="grid grid-cols-1 gap-1.5 sm:grid-cols-2">
                    {(config.paramPresets ?? []).map((pp) => {
                      const isBuiltIn = pp.id.startsWith("preset-");
                      const isActive =
                        Math.abs(
                          pp.params.temperature - activeParams.temperature,
                        ) < 0.005 &&
                        Math.abs(pp.params.topP - activeParams.topP) < 0.005 &&
                        (pp.params.dryMultiplier ?? null) ===
                          (activeParams.dryMultiplier ?? null);
                      return (
                        <div
                          key={pp.id}
                          className="flex items-center justify-between gap-2 rounded-md border px-3 py-2"
                          style={{
                            backgroundColor: isActive
                              ? "var(--nav-active-bg)"
                              : "transparent",
                            borderColor: isActive
                              ? "var(--accent-border)"
                              : "var(--border-subtle)",
                          }}
                        >
                          <button
                            type="button"
                            onClick={() => {
                              void updateParams(pp.params);
                              onSavedPulse();
                            }}
                            className="min-w-0 flex-1 text-left"
                          >
                            <div className="flex items-center gap-1.5">
                              <p className="truncate text-xs font-medium">
                                {pp.name}
                              </p>
                              {isActive && (
                                <Check
                                  className="h-3 w-3 shrink-0"
                                  style={{ color: "var(--accent)" }}
                                />
                              )}
                            </div>
                            <p
                              className="mt-0.5 line-clamp-1 text-[11px]"
                              style={{ color: "var(--text-secondary)" }}
                            >
                              {pp.description}
                            </p>
                          </button>
                          {!isBuiltIn && (
                            <button
                              type="button"
                              onClick={() =>
                                void updateParamPresets(
                                  (config.paramPresets ?? []).filter(
                                    (x) => x.id !== pp.id,
                                  ),
                                )
                              }
                              className="rounded p-1 hover:text-rose-400"
                              style={{ color: "var(--text-muted)" }}
                              aria-label={`${pp.name} を削除`}
                            >
                              <Trash2 className="h-3.5 w-3.5" />
                            </button>
                          )}
                        </div>
                      );
                    })}
                  </div>
                  <div className="flex gap-2">
                    <input
                      type="text"
                      value={newParamPresetName}
                      onChange={(e) => setNewParamPresetName(e.target.value)}
                      placeholder="現在の設定を新規プリセット名で保存..."
                      className={`${inputCls} flex-1`}
                      style={inputStyle}
                    />
                    <button
                      type="button"
                      onClick={() => void handleAddParamPreset()}
                      disabled={!newParamPresetName.trim()}
                      className={secondaryBtnCls}
                      style={{ borderColor: "var(--border-subtle)" }}
                    >
                      <Plus className="h-3.5 w-3.5" />
                      追加
                    </button>
                  </div>
                </div>
              </GroupSheet>

              <GroupSheet label="サンプリング">
                <div className="grid grid-cols-1 gap-5 p-4 sm:grid-cols-2">
                  <div>
                    <div className="mb-1.5 flex items-center justify-between text-xs">
                      <span className="font-medium">Temperature</span>
                      <span className="font-mono text-[11px]">
                        {tempDraft.toFixed(2)}
                      </span>
                    </div>
                    <input
                      type="range"
                      min={0}
                      max={2}
                      step={0.01}
                      value={tempDraft}
                      onChange={(e) => setTempDraft(Number(e.target.value))}
                      onMouseUp={() =>
                        void patchParams({ temperature: tempDraft })
                      }
                      onKeyUp={() =>
                        void patchParams({ temperature: tempDraft })
                      }
                      className="w-full"
                    />
                  </div>
                  <div>
                    <div className="mb-1.5 flex items-center justify-between text-xs">
                      <span className="font-medium">Top-P</span>
                      <span className="font-mono text-[11px]">
                        {topPDraft.toFixed(2)}
                      </span>
                    </div>
                    <input
                      type="range"
                      min={0.01}
                      max={1}
                      step={0.01}
                      value={topPDraft}
                      onChange={(e) => setTopPDraft(Number(e.target.value))}
                      onMouseUp={() => void patchParams({ topP: topPDraft })}
                      onKeyUp={() => void patchParams({ topP: topPDraft })}
                      className="w-full"
                    />
                  </div>
                </div>

                <div
                  className="grid grid-cols-1 gap-3 p-4 sm:grid-cols-3"
                  style={hairline}
                >
                  <div>
                    <label className="mb-1 block text-xs font-medium">
                      Max Tokens
                    </label>
                    <input
                      type="number"
                      min={1}
                      defaultValue={activeParams.maxTokens ?? ""}
                      key={`mt-${activeParams.maxTokens ?? "auto"}`}
                      onBlur={(e) => {
                        const v = parseOptInt(e.target.value);
                        void patchParams({
                          maxTokens: v && v > 0 ? v : null,
                        });
                      }}
                      placeholder="自動"
                      className={`${inputCls} font-mono`}
                      style={inputStyle}
                    />
                  </div>
                  <div>
                    <label className="mb-1 block text-xs font-medium">
                      Reasoning Effort
                    </label>
                    <select
                      value={activeParams.reasoningEffort ?? ""}
                      onChange={(e) => {
                        const v = e.target.value;
                        void patchParams({
                          reasoningEffort:
                            v === "low" || v === "medium" || v === "high"
                              ? (v as ReasoningEffort)
                              : null,
                        });
                      }}
                      className={inputCls}
                      style={inputStyle}
                    >
                      <option value="">自動</option>
                      <option value="low">low</option>
                      <option value="medium">medium</option>
                      <option value="high">high</option>
                    </select>
                  </div>
                  <div>
                    <label className="mb-1 block text-xs font-medium">
                      Context Limit
                    </label>
                    <input
                      type="number"
                      min={512}
                      step={1024}
                      defaultValue={activeParams.contextLimit ?? ""}
                      key={`ctx-${activeParams.contextLimit ?? "auto"}`}
                      onBlur={(e) => {
                        const v = parseOptInt(e.target.value);
                        void patchParams({
                          contextLimit: v && v >= 512 ? v : null,
                        });
                      }}
                      placeholder="自動"
                      className={`${inputCls} font-mono`}
                      style={inputStyle}
                    />
                  </div>
                </div>

                <div className="p-4" style={hairline}>
                  <button
                    type="button"
                    onClick={() => setShowAdvancedSamplers((v) => !v)}
                    className="flex w-full items-center justify-between text-left"
                  >
                    <span className="text-xs font-medium">
                      詳細サンプラー（Top-K / Min-P / DRY / Mirostat / XTC / GBNF）
                    </span>
                    {showAdvancedSamplers ? (
                      <ChevronDown
                        className="h-4 w-4"
                        style={{ color: "var(--text-muted)" }}
                      />
                    ) : (
                      <ChevronRight
                        className="h-4 w-4"
                        style={{ color: "var(--text-muted)" }}
                      />
                    )}
                  </button>
                  <div
                    className="accordion-grid"
                    data-open={showAdvancedSamplers}
                  >
                    <div className="accordion-inner">
                      <div className="mt-4 space-y-3">
                        <div className="grid grid-cols-2 gap-3 sm:grid-cols-4">
                          {(
                            [
                              {
                                label: "Top-K",
                                field: "topK",
                                ph: "40",
                                isInt: true,
                              },
                              {
                                label: "Min-P",
                                field: "minP",
                                ph: "0.05",
                                isInt: false,
                              },
                              {
                                label: "Repeat Pen.",
                                field: "repeatPenalty",
                                ph: "1.06",
                                isInt: false,
                              },
                              {
                                label: "DRY Mult.",
                                field: "dryMultiplier",
                                ph: "0.8",
                                isInt: false,
                              },
                              {
                                label: "Presence",
                                field: "presencePenalty",
                                ph: "0.0",
                                isInt: false,
                              },
                              {
                                label: "Frequency",
                                field: "frequencyPenalty",
                                ph: "0.0",
                                isInt: false,
                              },
                              {
                                label: "XTC Prob.",
                                field: "xtcProbability",
                                ph: "0.0",
                                isInt: false,
                              },
                              {
                                label: "Seed",
                                field: "seed",
                                ph: "自動",
                                isInt: true,
                              },
                            ] as const
                          ).map((item) => (
                            <div key={item.field}>
                              <label className="mb-1 block text-[11px] font-medium">
                                {item.label}
                              </label>
                              <input
                                type="number"
                                step={item.isInt ? 1 : 0.05}
                                defaultValue={activeParams[item.field] ?? ""}
                                key={`${item.field}-${activeParams[item.field] ?? "empty"}`}
                                onBlur={(e) => {
                                  const val = item.isInt
                                    ? parseOptInt(e.target.value)
                                    : parseOptFloat(e.target.value);
                                  void patchParams({ [item.field]: val });
                                }}
                                placeholder={item.ph}
                                className={`${inputCls} font-mono`}
                                style={inputStyle}
                              />
                            </div>
                          ))}
                        </div>
                        <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                          <div>
                            <label className="mb-1 block text-[11px] font-medium">
                              Stop Sequences (1行1件)
                            </label>
                            <textarea
                              rows={2}
                              value={stopDraft}
                              onChange={(e) => setStopDraft(e.target.value)}
                              onBlur={() =>
                                void patchParams({
                                  stop: stopDraft
                                    .split(/\r?\n/)
                                    .map((s) => s.trim())
                                    .filter(Boolean)
                                    .slice(0, 16),
                                })
                              }
                              className={`${inputCls} font-mono`}
                              style={inputStyle}
                            />
                          </div>
                          <div>
                            <label className="mb-1 block text-[11px] font-medium">
                              GBNF Grammar
                            </label>
                            <textarea
                              rows={2}
                              value={grammarDraft}
                              onChange={(e) => setGrammarDraft(e.target.value)}
                              onBlur={() =>
                                void patchParams({
                                  grammar: grammarDraft.trim()
                                    ? grammarDraft
                                    : null,
                                })
                              }
                              className={`${inputCls} font-mono`}
                              style={inputStyle}
                            />
                          </div>
                        </div>
                      </div>
                    </div>
                  </div>
                </div>
              </GroupSheet>

              <GroupSheet label="システムプロンプト">
                <div className="space-y-3 p-4">
                  <textarea
                    rows={4}
                    value={systemPromptDraft}
                    onChange={(e) => setSystemPromptDraft(e.target.value)}
                    onBlur={() => {
                      if (systemPromptDraft !== config.systemPrompt) {
                        void setSystemPrompt(systemPromptDraft);
                        onSavedPulse();
                      }
                    }}
                    className={inputCls}
                    style={inputStyle}
                  />
                  <div className="flex gap-2">
                    <input
                      type="text"
                      value={newPresetName}
                      onChange={(e) => setNewPresetName(e.target.value)}
                      placeholder="テンプレート名で保存..."
                      className={`${inputCls} flex-1`}
                      style={inputStyle}
                    />
                    <button
                      type="button"
                      onClick={() => void handleAddPromptPreset()}
                      disabled={
                        !newPresetName.trim() || !systemPromptDraft.trim()
                      }
                      className={secondaryBtnCls}
                      style={{ borderColor: "var(--border-subtle)" }}
                    >
                      <Plus className="h-3.5 w-3.5" />
                      追加
                    </button>
                  </div>
                </div>
                {config.promptPresets.map((preset) => {
                  const active =
                    config.systemPrompt.trim() === preset.content.trim();
                  return (
                    <div
                      key={preset.id}
                      className="flex items-center justify-between gap-2 px-3 py-2"
                      style={hairline}
                    >
                      <button
                        type="button"
                        onClick={() => {
                          setSystemPromptDraft(preset.content);
                          void setSystemPrompt(preset.content);
                          onSavedPulse();
                        }}
                        className="flex min-w-0 flex-1 items-center gap-2.5 rounded-md px-2 py-1 text-left hover:bg-black/[0.04] dark:hover:bg-white/[0.04]"
                      >
                        <span
                          className="h-1.5 w-1.5 shrink-0 rounded-full"
                          style={{
                            backgroundColor: active
                              ? "var(--accent)"
                              : "transparent",
                          }}
                        />
                        <div className="min-w-0 flex-1">
                          <span className="text-xs font-medium">
                            {preset.name}
                          </span>
                          <p
                            className="truncate text-[11px]"
                            style={{ color: "var(--text-secondary)" }}
                          >
                            {preset.content}
                          </p>
                        </div>
                      </button>
                      <button
                        type="button"
                        onClick={() =>
                          void updatePromptPresets(
                            config.promptPresets.filter(
                              (p) => p.id !== preset.id,
                            ),
                          )
                        }
                        className="rounded p-1.5 hover:text-rose-400"
                        style={{ color: "var(--text-muted)" }}
                        aria-label={`${preset.name} を削除`}
                      >
                        <Trash2 className="h-3.5 w-3.5" />
                      </button>
                    </div>
                  );
                })}
              </GroupSheet>
            </>
          )}

          {/* 5. メモリ */}
          {tab === "memory" && (
            <GroupSheet
              label={`保存済みメモリ (${memories.length})`}
              action={
                memories.length > 0 ? (
                  <button
                    type="button"
                    onClick={() => void clearMemories()}
                    className="text-[11px] text-rose-400 hover:underline"
                  >
                    すべて削除
                  </button>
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
                      void addMemory(newMemoryText.trim());
                      setNewMemoryText("");
                      onSavedPulse();
                    }
                  }}
                  placeholder="会話で常に覚えておく内容を追加..."
                  className={`${inputCls} flex-1`}
                  style={inputStyle}
                />
                <button
                  type="button"
                  onClick={() => {
                    if (!newMemoryText.trim()) return;
                    void addMemory(newMemoryText.trim());
                    setNewMemoryText("");
                    onSavedPulse();
                  }}
                  disabled={!newMemoryText.trim()}
                  className={secondaryBtnCls}
                  style={{ borderColor: "var(--border-subtle)" }}
                >
                  <Plus className="h-3.5 w-3.5" />
                  追加
                </button>
              </div>
              {memories.length === 0 ? (
                <p
                  className="px-4 py-5 text-center text-xs"
                  style={{ color: "var(--text-muted)" }}
                >
                  保存されたメモリはありません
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
                      className="shrink-0 rounded p-1 hover:text-rose-400"
                      style={{ color: "var(--text-muted)" }}
                      aria-label="メモリを削除"
                    >
                      <Trash2 className="h-3.5 w-3.5" />
                    </button>
                  </div>
                ))
              )}
            </GroupSheet>
          )}

          {/* 6. セッション（アーカイブ・インポート・SQLite 最適化統合、自己アピール文言は撤去） */}
          {tab === "sessions" && (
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
                label={`アーカイブ済みチャット (${archivedSessions.length})`}
                action={
                  <button
                    type="button"
                    onClick={() => void refreshArchivedSessions()}
                    className={secondaryBtnCls}
                    style={{ borderColor: "var(--border-subtle)" }}
                  >
                    <RefreshCw className="h-3 w-3" />
                    更新
                  </button>
                }
              >
                {archivedSessions.length === 0 ? (
                  <p
                    className="px-4 py-6 text-center text-xs"
                    style={{ color: "var(--text-muted)" }}
                  >
                    アーカイブされたチャットはありません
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
                          {sess.messageCount} msgs
                          {sess.model ? ` · ${sess.model}` : ""}
                        </p>
                      </div>
                      <div className="flex shrink-0 items-center gap-1.5">
                        <button
                          type="button"
                          onClick={() => {
                            void archiveSession(sess.id, false);
                            showToast(`「${sess.title}」を復元しました`);
                          }}
                          className={secondaryBtnCls}
                          style={{ borderColor: "var(--border-subtle)" }}
                        >
                          復元
                        </button>
                        <button
                          type="button"
                          onClick={() => {
                            void deleteSession(sess.id);
                            showToast(`「${sess.title}」を削除しました`, "info");
                          }}
                          className="rounded-md border border-rose-500/30 px-2 py-1 text-[11px] text-rose-400 hover:bg-rose-500/10"
                        >
                          削除
                        </button>
                      </div>
                    </div>
                  ))
                )}
              </GroupSheet>

              <GroupSheet
                label="データ管理"
                action={
                  <button
                    type="button"
                    onClick={() => void handleVacuum()}
                    disabled={vacuuming}
                    className={secondaryBtnCls}
                    style={{ borderColor: "var(--border-subtle)" }}
                  >
                    {vacuuming ? "最適化中..." : "DB 最適化"}
                  </button>
                }
              >
                <div className="flex items-center justify-between gap-4 px-4 py-3">
                  <div>
                    <p className="text-xs font-medium">会話を JSON からインポート</p>
                    <p
                      className="mt-0.5 text-[11px]"
                      style={{ color: "var(--text-secondary)" }}
                    >
                      書き出した会話ファイルを復元します
                    </p>
                  </div>
                  <button
                    type="button"
                    onClick={() => importInputRef.current?.click()}
                    className={secondaryBtnCls}
                    style={{ borderColor: "var(--border-subtle)" }}
                  >
                    <Upload className="h-3.5 w-3.5" />
                    JSON を選択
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
                        会話数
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
                        メッセージ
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
                        RAG チャンク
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
                        DB サイズ
                      </p>
                      <p className="mt-0.5 font-mono text-sm font-medium">
                        {Math.max(1, Math.round(dbStats.dbSizeBytes / 1024))} KB
                      </p>
                    </div>
                  </div>
                )}
              </GroupSheet>
            </>
          )}

          {/* 7. 接続・API（エンドポイント・プロファイル・内蔵 llama-server・ログ） */}
          {tab === "connection" && (
            <>
              <GroupSheet
                label="接続先エンドポイント"
                action={
                  <button
                    type="button"
                    onClick={() => void handleDiscover()}
                    disabled={discovering}
                    className={secondaryBtnCls}
                    style={{ borderColor: "var(--border-subtle)" }}
                  >
                    {discovering ? "検出中..." : "ローカル自動検出"}
                  </button>
                }
              >
                <div className="space-y-3.5 p-4">
                  <div>
                    <label className="mb-1 block text-xs font-medium">
                      API URL
                    </label>
                    <div className="flex gap-2">
                      <input
                        type="text"
                        value={urlDraft}
                        onChange={(e) => setUrlDraft(e.target.value)}
                        onBlur={() => {
                          if (urlDraft.trim() && urlDraft.trim() !== config.apiUrl) {
                            void setApiUrl(urlDraft.trim());
                            onSavedPulse();
                          }
                        }}
                        placeholder="http://127.0.0.1:1235"
                        className={`${inputCls} flex-1 font-mono`}
                        style={inputStyle}
                      />
                      <button
                        type="button"
                        onClick={() => void handleTestConnection()}
                        disabled={checking}
                        className={secondaryBtnCls}
                        style={{ borderColor: "var(--border-subtle)" }}
                      >
                        {checking ? "確認中..." : "接続テスト"}
                      </button>
                    </div>
                    {discovered && (
                      <div
                        className="mt-2 divide-y rounded-md border text-xs"
                        style={{
                          backgroundColor: "var(--bg-input)",
                          borderColor: "var(--border-subtle)",
                        }}
                      >
                        {discovered.length === 0 ? (
                          <p
                            className="px-3 py-2 text-[11px]"
                            style={{ color: "var(--text-secondary)" }}
                          >
                            稼働中のローカルサーバーは見つかりませんでした
                          </p>
                        ) : (
                          discovered.map((srv) => (
                            <button
                              key={srv.apiUrl}
                              type="button"
                              onClick={() => {
                                setUrlDraft(srv.apiUrl);
                                void setApiUrl(srv.apiUrl);
                                if (srv.models[0]) {
                                  setModelDraft(srv.models[0]);
                                  void setModel(srv.models[0]);
                                }
                                onSavedPulse();
                              }}
                              className="flex w-full items-center justify-between px-3 py-2 text-left hover:bg-black/[0.04] dark:hover:bg-white/[0.04]"
                              style={hairline}
                            >
                              <span className="truncate font-mono text-[11.5px]">
                                {srv.label} · {srv.apiUrl}
                              </span>
                              <span className="font-mono text-[11px] text-emerald-400">
                                {srv.latencyMs}ms
                              </span>
                            </button>
                          ))
                        )}
                      </div>
                    )}
                    {checkResult && (
                      <p
                        className={`mt-2 font-mono text-xs ${
                          checkResult.ok ? "text-emerald-400" : "text-rose-400"
                        }`}
                      >
                        {checkResult.ok
                          ? `接続OK · ${checkResult.latencyMs}ms · ${checkResult.modelCount} モデル${
                              checkResult.serverCtxSize
                                ? ` · ${checkResult.serverCtxSize.toLocaleString()} ctx`
                                : ""
                            }`
                          : `接続失敗: ${checkResult.error}`}
                      </p>
                    )}
                  </div>

                  <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                    <div>
                      <label className="mb-1 block text-xs font-medium">
                        API キー（外部 API 用）
                      </label>
                      <div className="flex gap-1.5">
                        <input
                          type={showKey ? "text" : "password"}
                          value={isMaskedKey(apiKeyDraft) ? "" : apiKeyDraft}
                          onChange={(e) => setApiKeyDraft(e.target.value)}
                          onBlur={() => {
                            if (apiKeyDraft !== config.apiKey) {
                              void setApiKey(apiKeyDraft);
                              onSavedPulse();
                            }
                          }}
                          placeholder={
                            isMaskedKey(apiKeyDraft) ? "保存済み" : "ローカル時は空欄"
                          }
                          className={`${inputCls} flex-1 font-mono`}
                          style={inputStyle}
                        />
                        {isMaskedKey(apiKeyDraft) && (
                          <button
                            type="button"
                            onClick={() => {
                              setApiKeyDraft("");
                              void setApiKey("");
                              onSavedPulse();
                            }}
                            className="shrink-0 rounded-md border border-rose-500/30 px-2 text-[11px] text-rose-400"
                          >
                            削除
                          </button>
                        )}
                        <button
                          type="button"
                          onClick={() => setShowKey((s) => !s)}
                          className="rounded-md border px-2"
                          style={{
                            borderColor: "var(--border-subtle)",
                            color: "var(--text-muted)",
                          }}
                          aria-label="APIキー表示切替"
                        >
                          {showKey ? (
                            <EyeOff className="h-3.5 w-3.5" />
                          ) : (
                            <Eye className="h-3.5 w-3.5" />
                          )}
                        </button>
                      </div>
                    </div>
                    <div>
                      <label className="mb-1 block text-xs font-medium">
                        デフォルトモデル
                      </label>
                      <input
                        type="text"
                        value={modelDraft}
                        onChange={(e) => setModelDraft(e.target.value)}
                        onBlur={() => {
                          if (modelDraft.trim()) {
                            void setModel(modelDraft.trim());
                            onSavedPulse();
                          }
                        }}
                        list="detected-models-list"
                        placeholder="サーバー既定"
                        className={`${inputCls} font-mono`}
                        style={inputStyle}
                      />
                      <datalist id="detected-models-list">
                        {models.map((m) => (
                          <option key={m} value={m} />
                        ))}
                      </datalist>
                    </div>
                  </div>
                </div>
              </GroupSheet>

              <GroupSheet label="接続プロファイル">
                <div className="flex gap-2 p-3.5">
                  <input
                    type="text"
                    value={newProfileName}
                    onChange={(e) => setNewProfileName(e.target.value)}
                    placeholder="プロファイル名..."
                    className={`${inputCls} flex-1`}
                    style={inputStyle}
                  />
                  <button
                    type="button"
                    onClick={() => void handleAddProfile()}
                    disabled={!newProfileName.trim() || !urlDraft.trim()}
                    className={secondaryBtnCls}
                    style={{ borderColor: "var(--border-subtle)" }}
                  >
                    <Plus className="h-3.5 w-3.5" />
                    登録
                  </button>
                </div>
                {config.profiles.map((prof) => {
                  const selected =
                    config.apiUrl.trim().replace(/\/+$/, "") ===
                    prof.apiUrl.trim().replace(/\/+$/, "");
                  return (
                    <div
                      key={prof.id}
                      className="flex items-center justify-between gap-2 px-3 py-2"
                      style={hairline}
                    >
                      <button
                        type="button"
                        onClick={() => {
                          void setApiKey(prof.apiKey);
                          void setApiUrl(prof.apiUrl);
                          if (prof.defaultModel) void setModel(prof.defaultModel);
                          onSavedPulse();
                        }}
                        className="flex min-w-0 flex-1 items-center gap-2.5 rounded-md px-2 py-1 text-left hover:bg-black/[0.04] dark:hover:bg-white/[0.04]"
                      >
                        <span
                          className="h-1.5 w-1.5 shrink-0 rounded-full"
                          style={{
                            backgroundColor: selected
                              ? "var(--accent)"
                              : "transparent",
                          }}
                        />
                        <div className="min-w-0 flex-1">
                          <span className="truncate text-xs font-medium">
                            {prof.name}
                          </span>
                          <p
                            className="truncate font-mono text-[11px]"
                            style={{ color: "var(--text-secondary)" }}
                          >
                            {prof.apiUrl}
                            {prof.defaultModel ? ` · ${prof.defaultModel}` : ""}
                          </p>
                        </div>
                      </button>
                      <button
                        type="button"
                        onClick={() =>
                          void updateProfiles(
                            config.profiles.filter((p) => p.id !== prof.id),
                          )
                        }
                        className="rounded p-1.5 hover:text-rose-400"
                        style={{ color: "var(--text-muted)" }}
                        aria-label={`${prof.name} を削除`}
                      >
                        <Trash2 className="h-3.5 w-3.5" />
                      </button>
                    </div>
                  );
                })}
              </GroupSheet>

              <GroupSheet
                label="ローカルサーバー (llama-server)"
                action={
                  <div className="flex items-center gap-1.5">
                    {threeTierPreset && (
                      <button
                        type="button"
                        onClick={() => {
                          setServerErr(null);
                          setServerBusy(true);
                          void applyThreeTierPresetAndStart()
                            .then((ok) => {
                              if (ok) onSavedPulse();
                            })
                            .catch((err) =>
                              setServerErr(
                                err instanceof Error ? err.message : String(err),
                              ),
                            )
                            .finally(() => setServerBusy(false));
                        }}
                        disabled={serverBusy}
                        className={secondaryBtnCls}
                        style={{ borderColor: "var(--border-subtle)" }}
                      >
                        3-Tier 自動構成
                      </button>
                    )}
                    {serverStatus.running || serverStatus.phase === "starting" ? (
                      <button
                        type="button"
                        onClick={() => void handleServerStop()}
                        disabled={serverBusy}
                        className="inline-flex items-center gap-1 rounded-md border border-rose-500/35 px-2.5 py-1 text-xs font-medium text-rose-400 hover:bg-rose-500/10"
                      >
                        <Square className="h-3 w-3 fill-current" />
                        停止
                      </button>
                    ) : (
                      <button
                        type="button"
                        onClick={() => void handleServerStart()}
                        disabled={serverBusy}
                        className="inline-flex items-center gap-1 rounded-md px-2.5 py-1 text-xs font-medium"
                        style={{
                          backgroundColor: "var(--accent)",
                          color: "var(--accent-fg)",
                        }}
                      >
                        <Play className="h-3 w-3 fill-current" />
                        起動
                      </button>
                    )}
                  </div>
                }
              >
                <div className="flex flex-wrap items-center justify-between gap-2 px-4 py-2.5 text-xs">
                  <div className="flex flex-wrap items-center gap-3">
                    <span className="flex items-center gap-2">
                      <span
                        className={`h-2 w-2 rounded-full ${
                          serverStatus.phase === "starting"
                            ? "bg-amber-400"
                            : serverStatus.running
                              ? "bg-emerald-400"
                              : "bg-zinc-500"
                        }`}
                      />
                      主力:{" "}
                      {serverStatus.phase === "starting"
                        ? "起動中..."
                        : serverStatus.running
                          ? serverStatus.mainExternal
                            ? "外部稼働中"
                            : `稼働中 · PID ${serverStatus.pid ?? "?"}`
                          : "停止中"}
                    </span>
                    {(serverDraft.launchRouter || serverStatus.routerRunning) && (
                      <span
                        className="flex items-center gap-1.5 text-[11px]"
                        style={{ color: "var(--text-secondary)" }}
                      >
                        <span
                          className={`h-1.5 w-1.5 rounded-full ${
                            serverStatus.routerRunning
                              ? "bg-emerald-400"
                              : "bg-zinc-500"
                          }`}
                        />
                        126M:{" "}
                        {serverStatus.routerRunning
                          ? serverStatus.routerExternal
                            ? "外部"
                            : `PID ${serverStatus.routerPid ?? "?"}`
                          : "停止"}
                      </span>
                    )}
                  </div>
                  <span
                    className="font-mono text-[11px]"
                    style={{ color: "var(--text-secondary)" }}
                  >
                    {serverStatus.url ??
                      `http://${serverDraft.host}:${serverDraft.port}`}
                  </span>
                </div>

                {/* 自動起動・自動終了ライフサイクル設定 */}
                <div
                  className="flex items-center justify-between gap-4 px-4 py-3"
                  style={hairline}
                >
                  <div>
                    <p className="text-xs font-medium">アプリ起動時に自動起動</p>
                    <p
                      className="mt-0.5 text-[11px]"
                      style={{ color: "var(--text-secondary)" }}
                    >
                      .exe を開くだけでローカルサーバーをバックグラウンド起動します
                    </p>
                  </div>
                  <ToggleSwitch
                    checked={Boolean(serverDraft.autoStart)}
                    onChange={(v) => {
                      const next = { ...serverDraft, autoStart: v };
                      setServerDraft(next);
                      void updateServerConfig(next);
                      onSavedPulse();
                    }}
                    ariaLabel="アプリ起動時に自動起動"
                  />
                </div>
                <div
                  className="flex items-center justify-between gap-4 px-4 py-3"
                  style={hairline}
                >
                  <div>
                    <p className="text-xs font-medium">アプリ終了時に VRAM を自動解放</p>
                    <p
                      className="mt-0.5 text-[11px]"
                      style={{ color: "var(--text-secondary)" }}
                    >
                      このアプリから起動したサーバーのみ終了時に自動停止します
                    </p>
                  </div>
                  <ToggleSwitch
                    checked={serverDraft.autoStopOnExit !== false}
                    onChange={(v) => {
                      const next = { ...serverDraft, autoStopOnExit: v };
                      setServerDraft(next);
                      void updateServerConfig(next);
                      onSavedPulse();
                    }}
                    ariaLabel="アプリ終了時にVRAMを自動解放"
                  />
                </div>

                <div className="space-y-3 p-4" style={hairline}>
                  <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                    <div>
                      <label className="mb-1 block text-[11px] font-medium">
                        llama-server パス
                      </label>
                      <div className="flex gap-1.5">
                        <input
                          type="text"
                          value={serverDraft.binaryPath}
                          onChange={(e) =>
                            setServerDraft((s) => ({
                              ...s,
                              binaryPath: e.target.value,
                            }))
                          }
                          onBlur={() => {
                            void updateServerConfig(serverDraft);
                            onSavedPulse();
                          }}
                          placeholder="llama-server.exe"
                          className={`${inputCls} flex-1 font-mono`}
                          style={inputStyle}
                        />
                        <button
                          type="button"
                          onClick={() =>
                            void handlePickServerFile("binaryPath", "exe")
                          }
                          className={secondaryBtnCls}
                          style={{ borderColor: "var(--border-subtle)" }}
                          aria-label="llama-server を選択"
                        >
                          <FolderOpen className="h-3.5 w-3.5" />
                        </button>
                      </div>
                    </div>
                    <div>
                      <label className="mb-1 block text-[11px] font-medium">
                        主力 GGUF モデルパス
                      </label>
                      <div className="flex gap-1.5">
                        <input
                          type="text"
                          value={serverDraft.modelPath}
                          onChange={(e) =>
                            setServerDraft((s) => ({
                              ...s,
                              modelPath: e.target.value,
                            }))
                          }
                          onBlur={() => {
                            void updateServerConfig(serverDraft);
                            onSavedPulse();
                          }}
                          placeholder="model.gguf"
                          className={`${inputCls} flex-1 font-mono`}
                          style={inputStyle}
                        />
                        <button
                          type="button"
                          onClick={() =>
                            void handlePickServerFile("modelPath", "gguf")
                          }
                          className={secondaryBtnCls}
                          style={{ borderColor: "var(--border-subtle)" }}
                          aria-label="主力 GGUF を選択"
                        >
                          <FolderOpen className="h-3.5 w-3.5" />
                        </button>
                      </div>
                    </div>
                  </div>
                  <div className="grid grid-cols-2 gap-3 sm:grid-cols-4">
                    <div>
                      <label className="mb-1 block text-[11px] font-medium">
                        Port
                      </label>
                      <input
                        type="number"
                        value={serverDraft.port}
                        onChange={(e) =>
                          setServerDraft((s) => ({
                            ...s,
                            port: Number(e.target.value) || 1235,
                          }))
                        }
                        onBlur={() => {
                          void updateServerConfig(serverDraft);
                          onSavedPulse();
                        }}
                        className={`${inputCls} font-mono`}
                        style={inputStyle}
                      />
                    </div>
                    <div>
                      <label className="mb-1 block text-[11px] font-medium">
                        Context (-c)
                      </label>
                      <input
                        type="number"
                        step={1024}
                        value={serverDraft.ctxSize}
                        onChange={(e) =>
                          setServerDraft((s) => ({
                            ...s,
                            ctxSize: Number(e.target.value) || 8192,
                          }))
                        }
                        onBlur={() => {
                          void updateServerConfig(serverDraft);
                          onSavedPulse();
                        }}
                        className={`${inputCls} font-mono`}
                        style={inputStyle}
                      />
                    </div>
                    <div>
                      <label className="mb-1 block text-[11px] font-medium">
                        KV Cache
                      </label>
                      <select
                        value={serverDraft.kvCacheType}
                        onChange={(e) => {
                          const next = {
                            ...serverDraft,
                            kvCacheType: e.target.value,
                          };
                          setServerDraft(next);
                          void updateServerConfig(next);
                          onSavedPulse();
                        }}
                        className={inputCls}
                        style={inputStyle}
                      >
                        <option value="f16">f16</option>
                        <option value="q8_0">q8_0</option>
                        <option value="q4_0">q4_0</option>
                      </select>
                    </div>
                    <div>
                      <label className="mb-1 block text-[11px] font-medium">
                        モデル Alias
                      </label>
                      <input
                        type="text"
                        value={serverDraft.modelAlias ?? ""}
                        onChange={(e) =>
                          setServerDraft((s) => ({
                            ...s,
                            modelAlias: e.target.value,
                          }))
                        }
                        onBlur={() => {
                          void updateServerConfig(serverDraft);
                          onSavedPulse();
                        }}
                        placeholder="noahs-ark-9b"
                        className={`${inputCls} font-mono`}
                        style={inputStyle}
                      />
                    </div>
                  </div>

                  {/* Vision (mmproj) */}
                  <div
                    className="space-y-2.5 border-t pt-3"
                    style={hairline}
                  >
                    <div className="flex items-center justify-between gap-4">
                      <div>
                        <p className="text-xs font-medium">Vision (mmproj) をロード</p>
                        <p
                          className="mt-0.5 text-[11px]"
                          style={{ color: "var(--text-secondary)" }}
                        >
                          画像入力対応モデル向けに mmproj GGUF を追加します
                        </p>
                      </div>
                      <ToggleSwitch
                        checked={Boolean(serverDraft.withVision)}
                        onChange={(v) => {
                          const next = { ...serverDraft, withVision: v };
                          setServerDraft(next);
                          void updateServerConfig(next);
                          onSavedPulse();
                        }}
                        ariaLabel="Vision mmproj をロード"
                      />
                    </div>
                    {serverDraft.withVision && (
                      <div className="flex gap-1.5">
                        <input
                          type="text"
                          value={serverDraft.mmprojPath ?? ""}
                          onChange={(e) =>
                            setServerDraft((s) => ({
                              ...s,
                              mmprojPath: e.target.value,
                            }))
                          }
                          onBlur={() => {
                            void updateServerConfig(serverDraft);
                            onSavedPulse();
                          }}
                          placeholder="mmproj-*.gguf"
                          className={`${inputCls} flex-1 font-mono`}
                          style={inputStyle}
                        />
                        <button
                          type="button"
                          onClick={() =>
                            void handlePickServerFile("mmprojPath", "gguf")
                          }
                          className={secondaryBtnCls}
                          style={{ borderColor: "var(--border-subtle)" }}
                          aria-label="mmproj GGUF を選択"
                        >
                          <FolderOpen className="h-3.5 w-3.5" />
                        </button>
                      </div>
                    )}
                  </div>

                  {/* 126M ルーター同時起動 */}
                  <div
                    className="space-y-2.5 border-t pt-3"
                    style={hairline}
                  >
                    <div className="flex items-center justify-between gap-4">
                      <div>
                        <p className="text-xs font-medium">126M ルーターも同時起動</p>
                        <p
                          className="mt-0.5 text-[11px]"
                          style={{ color: "var(--text-secondary)" }}
                        >
                          Auto-Router 用の軽量 126M サーバーを一緒に起動・停止します
                        </p>
                      </div>
                      <ToggleSwitch
                        checked={Boolean(serverDraft.launchRouter)}
                        onChange={(v) => {
                          const next = { ...serverDraft, launchRouter: v };
                          setServerDraft(next);
                          void updateServerConfig(next);
                          onSavedPulse();
                        }}
                        ariaLabel="126M ルーターも同時起動"
                      />
                    </div>
                    {serverDraft.launchRouter && (
                      <div className="space-y-2.5">
                        <div>
                          <label className="mb-1 block text-[11px] font-medium">
                            ルーター GGUF パス
                          </label>
                          <div className="flex gap-1.5">
                            <input
                              type="text"
                              value={serverDraft.routerModelPath ?? ""}
                              onChange={(e) =>
                                setServerDraft((s) => ({
                                  ...s,
                                  routerModelPath: e.target.value,
                                }))
                              }
                              onBlur={() => {
                                void updateServerConfig(serverDraft);
                                onSavedPulse();
                              }}
                              placeholder="Noahs-Ark-Router-126M-F16.gguf"
                              className={`${inputCls} flex-1 font-mono`}
                              style={inputStyle}
                            />
                            <button
                              type="button"
                              onClick={() =>
                                void handlePickServerFile(
                                  "routerModelPath",
                                  "gguf",
                                )
                              }
                              className={secondaryBtnCls}
                              style={{ borderColor: "var(--border-subtle)" }}
                              aria-label="ルーター GGUF を選択"
                            >
                              <FolderOpen className="h-3.5 w-3.5" />
                            </button>
                          </div>
                        </div>
                        <div className="grid grid-cols-2 gap-3">
                          <div>
                            <label className="mb-1 block text-[11px] font-medium">
                              ルーター Port
                            </label>
                            <input
                              type="number"
                              value={serverDraft.routerPort ?? 1236}
                              onChange={(e) =>
                                setServerDraft((s) => ({
                                  ...s,
                                  routerPort: Number(e.target.value) || 1236,
                                }))
                              }
                              onBlur={() => {
                                void updateServerConfig(serverDraft);
                                onSavedPulse();
                              }}
                              className={`${inputCls} font-mono`}
                              style={inputStyle}
                            />
                          </div>
                          <div>
                            <label className="mb-1 block text-[11px] font-medium">
                              ルーター Alias
                            </label>
                            <input
                              type="text"
                              value={serverDraft.routerAlias ?? "noahs-ark-router-126m"}
                              onChange={(e) =>
                                setServerDraft((s) => ({
                                  ...s,
                                  routerAlias: e.target.value,
                                }))
                              }
                              onBlur={() => {
                                void updateServerConfig(serverDraft);
                                onSavedPulse();
                              }}
                              className={`${inputCls} font-mono`}
                              style={inputStyle}
                            />
                          </div>
                        </div>
                        <div className="flex items-center justify-between gap-4 pt-1">
                          <div>
                            <p className="text-xs font-medium">
                              ルーターを CPU 専用で実行（VRAM 0 MiB）
                            </p>
                            <p
                              className="mt-0.5 text-[11px]"
                              style={{ color: "var(--text-secondary)" }}
                            >
                              Vision 併用時や VRAM を温存したい場合に有効にします
                            </p>
                          </div>
                          <ToggleSwitch
                            checked={Boolean(serverDraft.routerCpuOnly)}
                            onChange={(v) => {
                              const next = { ...serverDraft, routerCpuOnly: v };
                              setServerDraft(next);
                              void updateServerConfig(next);
                              onSavedPulse();
                            }}
                            ariaLabel="ルーターをCPU専用で実行"
                          />
                        </div>
                      </div>
                    )}
                  </div>

                  {(serverErr || serverStatus.lastError) && (
                    <p className="text-xs text-rose-400">
                      {serverErr ?? serverStatus.lastError}
                    </p>
                  )}
                </div>

                <div
                  className="flex items-center justify-between gap-4 px-4 py-2.5"
                  style={hairline}
                >
                  <span className="text-xs">ログ内のリクエスト内容をマスク</span>
                  <div className="flex items-center gap-2.5">
                    <ToggleSwitch
                      checked={maskServerLogs}
                      onChange={(v) => void patchUi({ maskServerLogs: v })}
                      ariaLabel="ログ内のリクエスト内容をマスク"
                    />
                    <button
                      type="button"
                      onClick={clearServerLogs}
                      className={secondaryBtnCls}
                      style={{ borderColor: "var(--border-subtle)" }}
                    >
                      クリア
                    </button>
                  </div>
                </div>
                <div className="p-3" style={hairline}>
                  <div className="h-52 overflow-y-auto rounded-md border border-white/[0.08] bg-[#090b0f] p-3 font-mono text-[11px] leading-relaxed text-zinc-300">
                    {displayedLogs.length === 0 ? (
                      <div className="flex h-full items-center justify-center gap-1.5 text-zinc-500">
                        <Terminal className="h-3.5 w-3.5" />
                        <span>ログ出力はありません</span>
                      </div>
                    ) : (
                      displayedLogs.map((line, idx) => (
                        <div key={idx} className="whitespace-pre-wrap break-all">
                          {line}
                        </div>
                      ))
                    )}
                  </div>
                </div>
              </GroupSheet>
            </>
          )}

          {/* 8. ランタイム（VRAM 保護・GPU テレメトリ・GGUF スキャン） */}
          {tab === "runtime" && (
            <>
              <GroupSheet label="VRAM 保護プリセット">
                {VRAM_PRESETS.map((preset) => {
                  const selected = activeVram === preset.level;
                  return (
                    <button
                      key={preset.level}
                      type="button"
                      onClick={() => {
                        void setVramProtection(preset.level);
                        onSavedPulse();
                      }}
                      className="flex w-full items-center justify-between gap-3 px-4 py-3 text-left transition-colors duration-100 hover:bg-black/[0.03] dark:hover:bg-white/[0.03]"
                      style={hairline}
                    >
                      <div className="min-w-0">
                        <div className="flex items-center gap-2">
                          <span className="text-xs font-medium">
                            {preset.label}
                          </span>
                          <span
                            className="font-mono text-[10.5px]"
                            style={{ color: "var(--text-secondary)" }}
                          >
                            {preset.ctxLabel}
                          </span>
                        </div>
                        <p
                          className="mt-0.5 text-[11px]"
                          style={{ color: "var(--text-secondary)" }}
                        >
                          {preset.desc}
                        </p>
                      </div>
                      <span
                        className="flex h-4 w-4 shrink-0 items-center justify-center rounded-full border"
                        style={{
                          borderColor: selected
                            ? "var(--accent)"
                            : "var(--border-strong)",
                          backgroundColor: selected
                            ? "var(--accent)"
                            : "transparent",
                          color: "var(--accent-fg)",
                        }}
                      >
                        {selected && <Check className="h-2.5 w-2.5" />}
                      </span>
                    </button>
                  );
                })}
              </GroupSheet>

              <GroupSheet
                label="GPU 状態"
                action={
                  <button
                    type="button"
                    onClick={() => void refreshGpuTelemetry()}
                    className={secondaryBtnCls}
                    style={{ borderColor: "var(--border-subtle)" }}
                  >
                    <RefreshCw className="h-3 w-3" />
                    更新
                  </button>
                }
              >
                <div className="p-4">
                  {gpuTelemetry ? (
                    <div className="space-y-2.5">
                      <div className="flex items-center justify-between text-xs">
                        <span className="flex items-center gap-1.5 font-medium">
                          <Cpu className="h-3.5 w-3.5" />
                          {gpuTelemetry.name}
                        </span>
                        <span className="font-mono text-[11px] tabular-nums">
                          {(gpuTelemetry.vramUsedMb / 1024).toFixed(2)} /{" "}
                          {(gpuTelemetry.vramTotalMb / 1024).toFixed(1)} GB ·{" "}
                          {gpuTelemetry.temperatureC}°C · GPU{" "}
                          {gpuTelemetry.utilizationPct}%
                        </span>
                      </div>
                      <div
                        className="h-1.5 w-full overflow-hidden rounded-full"
                        style={{ backgroundColor: "var(--slider-track)" }}
                      >
                        <div
                          className="h-full rounded-full transition-all duration-150"
                          style={{
                            width: `${Math.min(
                              100,
                              Math.round(
                                (gpuTelemetry.vramUsedMb /
                                  Math.max(1, gpuTelemetry.vramTotalMb)) *
                                  100,
                              ),
                            )}%`,
                            backgroundColor: "var(--accent)",
                          }}
                        />
                      </div>
                    </div>
                  ) : (
                    <p
                      className="text-xs"
                      style={{ color: "var(--text-secondary)" }}
                    >
                      GPU 情報を取得できませんでした
                    </p>
                  )}
                </div>
              </GroupSheet>

              <GroupSheet label="ローカル GGUF モデル探索">
                <div className="space-y-3 p-4">
                  <div className="flex gap-2">
                    <input
                      type="text"
                      value={ggufScanDir}
                      onChange={(e) => setGgufScanDir(e.target.value)}
                      placeholder="探索フォルダ（空欄で既定パス）"
                      className={`${inputCls} flex-1 font-mono`}
                      style={inputStyle}
                    />
                    <button
                      type="button"
                      onClick={() => void handleScanGguf()}
                      disabled={scanningGguf}
                      className={secondaryBtnCls}
                      style={{ borderColor: "var(--border-subtle)" }}
                    >
                      {scanningGguf ? "探索中..." : "スキャン"}
                    </button>
                  </div>
                  {ggufModels.length > 0 && (
                    <div
                      className="max-h-48 divide-y overflow-y-auto rounded-md border text-xs"
                      style={{
                        backgroundColor: "var(--bg-input)",
                        borderColor: "var(--border-subtle)",
                      }}
                    >
                      {ggufModels.map((entry) => (
                        <button
                          key={entry.path}
                          type="button"
                          onClick={() => {
                            const next = { ...serverDraft, modelPath: entry.path };
                            setServerDraft(next);
                            void updateServerConfig(next);
                            onSavedPulse();
                          }}
                          className="flex w-full items-center justify-between gap-2 px-3 py-2 text-left hover:bg-black/[0.04] dark:hover:bg-white/[0.04]"
                          style={hairline}
                        >
                          <span className="truncate font-mono text-[11px]">
                            {entry.name}
                          </span>
                          <span
                            className="shrink-0 font-mono text-[10.5px]"
                            style={{ color: "var(--text-secondary)" }}
                          >
                            {(entry.sizeMb / 1024).toFixed(2)} GB
                          </span>
                        </button>
                      ))}
                    </div>
                  )}
                </div>
              </GroupSheet>
            </>
          )}
        </div>
      </div>
    </div>
  );
}
