import { open as openDialog } from "@tauri-apps/plugin-dialog";
import {
  BookOpen,
  Brain,
  ChevronDown,
  ChevronRight,
  Cpu,
  FileCode2,
  FolderOpen,
  FolderPlus,
  X,
  Play,
  Plus,
  RefreshCw,
  RotateCcw,
  Search,
  Sliders,
  Square,
  Trash2,
} from "lucide-react";
import { useEffect, useState } from "react";
import { resolveLanguage, tr } from "../lib/i18n";
import { localizeParamPreset } from "../lib/presetLocalization";
import { maskServerLogLine, withSyncedModelPath } from "../lib/settingsUtils";
import { type RightDrawerTab, useChatStore } from "../store/chatStore";
import {
  GBNF_PRESETS,
  type RagIndexReport,
  type RagSourceHit,
} from "../types/llm";
import { ToggleSwitch } from "./ToggleSwitch";
import { SamplingNumberInput } from "./ui/SamplingNumberInput";
import { SelectMenu } from "./ui/SelectMenu";

type DrawerTab = RightDrawerTab;

/**
 * Flat native right inspector drawer.
 */
export function RightDrawer() {
  const tab = useChatStore((s) => s.rightDrawerTab);
  const setTab = useChatStore((s) => s.setRightDrawerTab);
  const toggleRightDrawer = useChatStore((s) => s.toggleRightDrawer);

  const config = useChatStore((s) => s.config);
  const currentSession = useChatStore((s) => s.currentSession);
  const revertFileCheckpoint = useChatStore((s) => s.revertFileCheckpoint);
  const connectionStatus = useChatStore((s) => s.connectionStatus);
  const lastLatencyMs = useChatStore((s) => s.lastLatencyMs);
  const ragSources = useChatStore((s) => s.ragSources);
  const memories = useChatStore((s) => s.memories);
  const serverStatus = useChatStore((s) => s.serverStatus);
  const threeTierPreset = useChatStore((s) => s.threeTierPreset);
  const gpuTelemetry = useChatStore((s) => s.gpuTelemetry);
  const ggufModels = useChatStore((s) => s.ggufModels);

  const refreshGpuTelemetry = useChatStore((s) => s.refreshGpuTelemetry);
  const scanGgufModels = useChatStore((s) => s.scanGgufModels);
  const addMemory = useChatStore((s) => s.addMemory);
  const deleteMemory = useChatStore((s) => s.deleteMemory);
  const clearMemories = useChatStore((s) => s.clearMemories);
  const updateParams = useChatStore((s) => s.updateParams);
  const setSystemPrompt = useChatStore((s) => s.setSystemPrompt);
  const setApiUrl = useChatStore((s) => s.setApiUrl);
  const updateRagConfig = useChatStore((s) => s.updateRagConfig);
  const ragIndexPath = useChatStore((s) => s.ragIndexPath);
  const ragDeleteSource = useChatStore((s) => s.ragDeleteSource);
  const ragClearIndex = useChatStore((s) => s.ragClearIndex);
  const ragSearch = useChatStore((s) => s.ragSearch);
  const updateServerConfig = useChatStore((s) => s.updateServerConfig);
  const startLocalServer = useChatStore((s) => s.startLocalServer);
  const stopLocalServer = useChatStore((s) => s.stopLocalServer);
  const applyThreeTierPresetAndStart = useChatStore(
    (s) => s.applyThreeTierPresetAndStart,
  );

  const [memoryInput, setMemoryInput] = useState("");
  const activeTab: DrawerTab = tab;
  const [expandedChangeId, setExpandedChangeId] = useState<string | null>(null);
  const [revertingChangeId, setRevertingChangeId] = useState<string | null>(null);
  const [advancedOpen, setAdvancedOpen] = useState(false);
  const [gbnfOpen, setGbnfOpen] = useState(false);

  // RAG state
  const [ragPathInput, setRagPathInput] = useState("");
  const [ragIndexing, setRagIndexing] = useState(false);
  const [ragReport, setRagReport] = useState<RagIndexReport | null>(null);
  const [ragTestQuery, setRagTestQuery] = useState("");
  const [ragHits, setRagHits] = useState<RagSourceHit[]>([]);
  const [ragErr, setRagErr] = useState<string | null>(null);

  // Server state
  const [binPath, setBinPath] = useState("");
  const [modelPath, setModelPath] = useState("");
  const [port, setPort] = useState(1235);
  const [portInput, setPortInput] = useState("1235");
  const [ctxSize, setCtxSize] = useState(32768);
  const [ctxInput, setCtxInput] = useState("32768");
  const [gpuLayers, setGpuLayers] = useState(99);
  const [kvType, setKvType] = useState("q8_0");
  const [flashAttn, setFlashAttn] = useState(true);
  const [serverBusy, setServerBusy] = useState(false);
  const [serverErr, setServerErr] = useState<string | null>(null);
  const [sysPromptOpen, setSysPromptOpen] = useState(false);

  // App.tsx の単一 6 秒タイマーで定期更新されるため、ここでは開いた直後の即時取得のみ行う
  useEffect(() => {
    void refreshGpuTelemetry();
  }, [refreshGpuTelemetry]);

  useEffect(() => {
    if (!config?.server) return;
    setBinPath(config.server.binaryPath);
    setModelPath(config.server.modelPath);
    setPort(config.server.port);
    setPortInput(String(config.server.port));
    setCtxSize(config.server.ctxSize);
    setCtxInput(String(config.server.ctxSize));
    setGpuLayers(config.server.gpuLayers);
    setKvType(config.server.kvCacheType);
    setFlashAttn(config.server.flashAttn);
  }, [config?.server]);

  const params = currentSession?.params ?? config?.defaultParams;
  if (!config || !params) return null;

  const hairline = { borderColor: "var(--border-subtle)" };
  const inputStyle = {
    backgroundColor: "var(--bg-input)",
    borderColor: "var(--border-subtle)",
    color: "var(--text-primary)",
  };
  const inputCls =
    "w-full rounded-md border px-2 py-1.5 text-xs outline-none transition-colors duration-100 focus:border-[var(--accent)]";
  const btnCls =
    "inline-flex items-center justify-center gap-1 rounded-md border px-2 py-1 text-[11px] font-medium transition-colors duration-100 hover:bg-black/[0.04] dark:hover:bg-white/[0.05] disabled:opacity-40";

  const handlePickRagFolder = async () => {
    try {
      const selected = await openDialog({ directory: true, multiple: false });
      if (typeof selected === "string" && selected) setRagPathInput(selected);
    } catch (err) {
      setRagErr(err instanceof Error ? err.message : String(err));
    }
  };

  const handlePickBinary = async () => {
    try {
      const selected = await openDialog({
        multiple: false,
        filters: [{ name: "Executable", extensions: ["exe"] }],
      });
      if (typeof selected === "string" && selected) {
        setBinPath(selected);
        void updateServerConfig({ ...buildServerCfg(), binaryPath: selected });
      }
    } catch (err) {
      setServerErr(err instanceof Error ? err.message : String(err));
    }
  };

  const handlePickGguf = async () => {
    try {
      const selected = await openDialog({
        multiple: false,
        filters: [{ name: "GGUF Model", extensions: ["gguf"] }],
      });
      if (typeof selected === "string" && selected) {
        setModelPath(selected);
        void updateServerConfig(buildServerCfg(selected));
      }
    } catch (err) {
      setServerErr(err instanceof Error ? err.message : String(err));
    }
  };

  const handleIndexPath = async () => {
    const p = ragPathInput.trim();
    if (!p) return;
    setRagIndexing(true);
    setRagErr(null);
    setRagReport(null);
    try {
      setRagReport(await ragIndexPath(p));
    } catch (err) {
      setRagErr(err instanceof Error ? err.message : String(err));
    } finally {
      setRagIndexing(false);
    }
  };

  const handleRagTestSearch = async () => {
    const q = ragTestQuery.trim();
    if (!q) return;
    setRagErr(null);
    try {
      setRagHits(await ragSearch(q, config.rag.topK));
    } catch (err) {
      setRagErr(err instanceof Error ? err.message : String(err));
    }
  };

  const buildServerCfg = (overrideModelPath?: string) => ({
    ...withSyncedModelPath(
      config.server,
      (overrideModelPath ?? modelPath).trim(),
    ),
    binaryPath: binPath.trim(),
    host: config.server.host || "127.0.0.1",
    port,
    ctxSize,
    gpuLayers,
    kvCacheType: kvType,
    flashAttn,
  });

  const handleStartServer = async () => {
    setServerBusy(true);
    setServerErr(null);
    try {
      const st = await startLocalServer(buildServerCfg());
      if (st.url) await setApiUrl(st.url);
    } catch (err) {
      setServerErr(err instanceof Error ? err.message : String(err));
    } finally {
      setServerBusy(false);
    }
  };

  const handleStopServer = async () => {
    setServerBusy(true);
    setServerErr(null);
    try {
      await stopLocalServer();
    } catch (err) {
      setServerErr(err instanceof Error ? err.message : String(err));
    } finally {
      setServerBusy(false);
    }
  };

  const lang = resolveLanguage(config.ui.language);
  const fileChanges = (currentSession?.messages ?? [])
    .flatMap((message) =>
      (message.toolCalls ?? []).map((call, index) => ({
        id: call.checkpointId || `${message.id}-${index}`,
        call,
      })),
    )
    .filter(({ call }) => Boolean(call.diff || call.checkpointId))
    .reverse();
  const tabs: { id: DrawerTab; label: string; icon: typeof Sliders }[] = [
    { id: "params", label: tr(lang, "推論", "Sampling"), icon: Sliders },
    { id: "rag", label: "RAG", icon: BookOpen },
    { id: "memory", label: tr(lang, "メモリ", "Memory"), icon: Brain },
    { id: "server", label: tr(lang, "サーバー", "Server"), icon: Cpu },
    { id: "changes", label: tr(lang, "変更", "Changes"), icon: FileCode2 },
  ];

  return (
    <aside
      className="right-drawer flex h-full w-full shrink-0 flex-col text-xs"
      style={{
        width: "100%",
        backgroundColor: "var(--bg-sidebar)",
        color: "var(--text-primary)",
      }}
    >
      <div className="right-drawer-heading">
        <span>{tr(lang, "インスペクター", "Inspector")}</span>
        <button
          type="button"
          onClick={() => void toggleRightDrawer()}
          title={tr(lang, "インスペクターを閉じる", "Close inspector")}
          aria-label={tr(lang, "インスペクターを閉じる", "Close inspector")}
        >
          <X className="h-3.5 w-3.5" />
        </button>
      </div>

      <div className="inspector-tabs-wrap px-3 pb-3 pt-1">
        <div
          className="inspector-tabs grid grid-cols-5 gap-0.5 rounded-xl p-1"
          style={{ backgroundColor: "var(--bg-muted)" }}
        >
          {tabs.map((item) => {
            const Icon = item.icon;
            const active = activeTab === item.id;
            return (
              <button
                key={item.id}
                type="button"
                onClick={() => setTab(item.id)}
                className={`inspector-tab flex items-center justify-center gap-1 rounded-lg py-1.5 text-[11px] font-medium transition-all duration-150 ${
                  active ? "is-active shadow-sm" : "opacity-70 hover:opacity-100"
                }`}
                style={{
                  backgroundColor: active ? "var(--bg-elevated)" : "transparent",
                  color: active ? "var(--text-primary)" : "var(--text-secondary)",
                }}
              >
                <Icon className="h-3 w-3 shrink-0" />
                <span className="truncate">{item.label}</span>
              </button>
            );
          })}
        </div>
      </div>

      <div className="inspector-content flex-1 space-y-5 overflow-y-auto px-3.5 py-4">
        {activeTab === "changes" && (
          <section className="space-y-3">
            <header className="space-y-1">
              <div className="flex items-center justify-between gap-2">
                <h2 className="text-sm font-semibold">
                  {tr(lang, "ファイル変更", "File changes")}
                </h2>
                <span className="rounded-full px-2 py-0.5 text-[10px] tabular-nums" style={{ background: "var(--bg-muted)", color: "var(--text-secondary)" }}>
                  {fileChanges.length}
                </span>
              </div>
              <p className="text-[11px] leading-relaxed" style={{ color: "var(--text-muted)" }}>
                {tr(lang, "エージェントが編集したファイルの差分を確認し、必要なら元に戻せます。", "Review agent file edits and restore a file to its saved checkpoint.")}
              </p>
            </header>

            {fileChanges.length === 0 ? (
              <div className="inspector-empty-state rounded-xl border px-4 py-8 text-center" style={{ borderColor: "var(--border-subtle)", background: "var(--bg-surface)" }}>
                <FileCode2 className="mx-auto mb-2 h-5 w-5" style={{ color: "var(--text-muted)" }} />
                <p className="text-xs font-medium">{tr(lang, "ファイル変更はありません", "No file changes yet")}</p>
                <p className="mt-1 text-[10.5px]" style={{ color: "var(--text-muted)" }}>
                  {tr(lang, "エージェントがワークスペースのファイルを編集すると、ここに表示されます。", "Workspace edits made by the agent will appear here.")}
                </p>
              </div>
            ) : (
              <div className="space-y-2">
                {fileChanges.map(({ id, call }) => {
                  const diff = call.diff ?? "";
                  const additions = diff.split("\n").filter((line) => line.startsWith("+") && !line.startsWith("+++ ")).length;
                  const deletions = diff.split("\n").filter((line) => line.startsWith("-") && !line.startsWith("--- ")).length;
                  const expanded = expandedChangeId === id;
                  const reverting = revertingChangeId === id;

                  return (
                    <article key={id} className="inspector-change-card rounded-xl border p-3" style={{ borderColor: "var(--border-subtle)", background: "var(--bg-surface)" }}>
                      <div className="flex items-start gap-2.5">
                        <span className="grid h-8 w-8 shrink-0 place-items-center rounded-lg" style={{ background: "var(--bg-muted)", color: "var(--text-secondary)" }}>
                          <FileCode2 className="h-4 w-4" />
                        </span>
                        <div className="min-w-0 flex-1">
                          <p className="break-all text-[11.5px] font-semibold leading-relaxed" title={call.filePath ?? call.name}>
                            {call.filePath || call.name}
                          </p>
                          <div className="mt-1 flex flex-wrap items-center gap-x-2 gap-y-1 text-[10px]">
                            <span style={{ color: "var(--activity-success)" }}>+{additions}</span>
                            <span style={{ color: "var(--activity-error)" }}>−{deletions}</span>
                            <span style={{ color: "var(--text-muted)" }}>{call.reverted ? tr(lang, "復元済み", "Restored") : tr(lang, "変更を保存済み", "Checkpoint saved")}</span>
                          </div>
                        </div>
                      </div>

                      <div className="mt-3 flex flex-wrap items-center justify-between gap-2">
                        <button
                          type="button"
                          onClick={() => setExpandedChangeId(expanded ? null : id)}
                          className="inline-flex min-h-8 items-center gap-1.5 rounded-full px-3 text-[10.5px] font-medium transition-colors"
                          style={{ background: "var(--bg-muted)", color: "var(--text-secondary)" }}
                          aria-expanded={expanded}
                        >
                          {expanded ? <ChevronDown className="h-3 w-3" /> : <ChevronRight className="h-3 w-3" />}
                          {expanded ? tr(lang, "差分を閉じる", "Hide changes") : tr(lang, "変更内容を表示", "Show changes")}
                        </button>
                        {call.checkpointId && !call.reverted && (
                          <button
                            type="button"
                            disabled={reverting}
                            onClick={() => {
                              if (!call.checkpointId) return;
                              setRevertingChangeId(id);
                              void revertFileCheckpoint(call.checkpointId).finally(() => setRevertingChangeId(null));
                            }}
                            className="inline-flex min-h-8 items-center gap-1.5 rounded-full border px-3 text-[10.5px] font-medium transition-colors disabled:opacity-45"
                            style={{ borderColor: "var(--border-strong)", color: "var(--text-primary)" }}
                            title={tr(lang, "このチェックポイントからファイルを復元", "Restore this file from its checkpoint")}
                          >
                            <RotateCcw className={`h-3 w-3 ${reverting ? "animate-spin" : ""}`} />
                            {reverting ? tr(lang, "復元中...", "Restoring...") : tr(lang, "元に戻す", "Revert")}
                          </button>
                        )}
                      </div>

                      {expanded && (
                        <div className="inspector-change-diff mt-3 max-h-72 overflow-auto rounded-lg border py-1 font-mono text-[10px] leading-relaxed" style={{ borderColor: "var(--border-subtle)", background: "var(--code-bg)" }}>
                          {diff ? diff.split("\n").map((line, index) => {
                            const added = line.startsWith("+") && !line.startsWith("+++");
                            const removed = line.startsWith("-") && !line.startsWith("---");
                            const hunk = line.startsWith("@@");
                            return (
                              <div key={index} className={`whitespace-pre px-2.5 py-0.5 ${added ? "activity-diff-add" : removed ? "activity-diff-delete" : hunk ? "activity-diff-hunk" : ""}`} style={!added && !removed && !hunk ? { color: "var(--text-secondary)" } : undefined}>
                                {line || " "}
                              </div>
                            );
                          }) : (
                            <p className="px-3 py-2 font-sans" style={{ color: "var(--text-muted)" }}>{tr(lang, "差分データはありません", "No diff data available")}</p>
                          )}
                        </div>
                      )}
                    </article>
                  );
                })}
              </div>
            )}
          </section>
        )}

        {activeTab === "params" && (
          <>
            {/* Elevated telemetry card */}
            <div className="ui-card divide-y text-[11px]" style={hairline}>
              <div className="flex items-center justify-between px-3 py-2">
                <span style={{ color: "var(--text-secondary)" }}>
                  {tr(lang, "接続", "Status")}
                </span>
                <span
                  className={`inline-flex items-center gap-1.5 rounded-full px-2 py-0.5 font-mono text-[10.5px] ${
                    connectionStatus === "connected"
                      ? "bg-emerald-500/10 text-emerald-400"
                      : "bg-white/[0.05] text-zinc-400"
                  }`}
                >
                  <span
                    className={`h-1.5 w-1.5 rounded-full ${
                      connectionStatus === "connected"
                        ? "bg-emerald-400"
                        : "bg-zinc-500"
                    }`}
                  />
                  {connectionStatus === "connected"
                    ? `${lastLatencyMs ?? 0}ms`
                    : tr(lang, "未接続", "Offline")}
                </span>
              </div>
              <div
                className="flex items-center justify-between px-3 py-2"
                style={hairline}
              >
                <span style={{ color: "var(--text-secondary)" }}>
                  {tr(lang, "モデル", "Model")}
                </span>
                <span className="max-w-[165px] truncate font-mono font-medium">
                  {currentSession?.model || "default"}
                </span>
              </div>
              {gpuTelemetry && (
                <div className="space-y-1.5 px-3 py-2.5" style={hairline}>
                  <div className="flex items-center justify-between font-mono text-[10.5px]">
                    <span style={{ color: "var(--text-secondary)" }}>VRAM</span>
                    <span>
                      {(gpuTelemetry.vramUsedMb / 1024).toFixed(1)} /{" "}
                      {(gpuTelemetry.vramTotalMb / 1024).toFixed(1)} GB ·{" "}
                      {gpuTelemetry.temperatureC}°C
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
                        backgroundColor:
                          gpuTelemetry.vramUsedMb /
                            Math.max(1, gpuTelemetry.vramTotalMb) >
                          0.88
                            ? "#f43f5e"
                            : gpuTelemetry.vramUsedMb /
                                  Math.max(1, gpuTelemetry.vramTotalMb) >
                                0.72
                              ? "#f59e0b"
                              : "#34d399",
                      }}
                    />
                  </div>
                </div>
              )}
            </div>

            {/* プリセット選択（コンパクトなドロップダウン） */}
            {(config.paramPresets?.length ?? 0) > 0 && (
              <div>
                <label
                  className="mb-1.5 block text-[11px] font-medium"
                  style={{ color: "var(--text-secondary)" }}
                >
                  {tr(lang, "プリセット", "Preset")}
                </label>
                <SelectMenu
                  value=""
                  onChange={(val) => {
                    const found = (config.paramPresets ?? []).find(
                      (p) => p.id === val,
                    );
                    if (found) void updateParams(found.params);
                  }}
                  placeholder={tr(
                    lang,
                    "プリセットを選択して適用...",
                    "Select a preset to apply...",
                  )}
                  className="w-full"
                  options={(config.paramPresets ?? []).map((rawPreset) => {
                    const pp = localizeParamPreset(rawPreset, lang);
                    return {
                      value: pp.id,
                      label: pp.name,
                      description: pp.description,
                    };
                  })}
                  ariaLabel="Parameter preset"
                />
              </div>
            )}

            {/* Filled-track precision sliders */}
            <div className="space-y-4">
              <div>
                <div className="mb-1.5 flex items-center justify-between text-[11px]">
                  <span style={{ color: "var(--text-secondary)" }}>
                    Temperature
                  </span>
                  <SamplingNumberInput
                    value={params.temperature}
                    committedValue={params.temperature}
                    min={0}
                    max={2}
                    step={0.01}
                    ariaLabel={tr(
                      lang,
                      "Temperature を数値で入力",
                      "Enter Temperature",
                    )}
                    onCommit={(value) =>
                      void updateParams({ ...params, temperature: value })
                    }
                  />
                </div>
                <input
                  type="range"
                  min={0}
                  max={2}
                  step={0.01}
                  value={params.temperature}
                  style={{
                    ["--range-pct" as string]: `${Math.min(100, Math.max(0, (params.temperature / 2) * 100))}%`,
                  }}
                  onChange={(e) =>
                    void updateParams({
                      ...params,
                      temperature: Number(e.target.value),
                    })
                  }
                  className="w-full"
                />
              </div>

              <div>
                <div className="mb-1.5 flex items-center justify-between text-[11px]">
                  <span style={{ color: "var(--text-secondary)" }}>Top-P</span>
                  <SamplingNumberInput
                    value={params.topP}
                    committedValue={params.topP}
                    min={0.01}
                    max={1}
                    step={0.01}
                    ariaLabel={tr(lang, "Top-P を数値で入力", "Enter Top-P")}
                    onCommit={(value) =>
                      void updateParams({ ...params, topP: value })
                    }
                  />
                </div>
                <input
                  type="range"
                  min={0.01}
                  max={1}
                  step={0.01}
                  value={params.topP}
                  style={{
                    ["--range-pct" as string]: `${Math.min(100, Math.max(0, ((params.topP - 0.01) / 0.99) * 100))}%`,
                  }}
                  onChange={(e) =>
                    void updateParams({
                      ...params,
                      topP: Number(e.target.value),
                    })
                  }
                  className="w-full"
                />
              </div>

              <div className="grid grid-cols-2 gap-2">
                <div>
                  <label
                    className="mb-1 block text-[11px]"
                    style={{ color: "var(--text-secondary)" }}
                  >
                    Max Tokens
                  </label>
                  <input
                    type="number"
                    min={1}
                    value={params.maxTokens ?? ""}
                    onChange={(e) => {
                      const n = Number.parseInt(e.target.value, 10);
                      void updateParams({
                        ...params,
                        maxTokens: Number.isFinite(n) && n > 0 ? n : null,
                      });
                    }}
                    placeholder={tr(lang, "自動", "Auto")}
                    className={`${inputCls} font-mono`}
                    style={inputStyle}
                  />
                </div>
                <div>
                  <label
                    className="mb-1 block text-[11px]"
                    style={{ color: "var(--text-secondary)" }}
                  >
                    DRY Mult.
                  </label>
                  <input
                    type="number"
                    min={0}
                    max={5}
                    step={0.05}
                    value={params.dryMultiplier ?? ""}
                    onChange={(e) => {
                      const n = Number.parseFloat(e.target.value);
                      void updateParams({
                        ...params,
                        dryMultiplier:
                          Number.isFinite(n) && n >= 0 && n <= 5 ? n : null,
                      });
                    }}
                    placeholder="0.8"
                    className={`${inputCls} font-mono`}
                    style={inputStyle}
                  />
                </div>
              </div>
            </div>

            {/* 詳細サンプラー（CSS Grid アコーディオン） */}
            <div className="border-t pt-3" style={hairline}>
              <button
                type="button"
                onClick={() => setAdvancedOpen((v) => !v)}
                className="flex w-full items-center justify-between text-[11px] font-medium"
                style={{ color: "var(--text-secondary)" }}
              >
                <span>{tr(lang, "詳細サンプラー", "Advanced Samplers")}</span>
                {advancedOpen ? (
                  <ChevronDown className="h-3.5 w-3.5" />
                ) : (
                  <ChevronRight className="h-3.5 w-3.5" />
                )}
              </button>
              <div className="accordion-grid" data-open={advancedOpen}>
                <div className="accordion-inner">
                  <div className="mt-2.5 grid grid-cols-2 gap-2">
                    <div>
                      <label
                        className="mb-0.5 block text-[10.5px]"
                        style={{ color: "var(--text-muted)" }}
                      >
                        Top-K
                      </label>
                      <input
                        type="number"
                        min={1}
                        value={params.topK ?? ""}
                        onChange={(e) => {
                          const n = Number.parseInt(e.target.value, 10);
                          void updateParams({
                            ...params,
                            topK: Number.isFinite(n) && n > 0 ? n : null,
                          });
                        }}
                        placeholder="40"
                        className={`${inputCls} font-mono`}
                        style={inputStyle}
                      />
                    </div>
                    <div>
                      <label
                        className="mb-0.5 block text-[10.5px]"
                        style={{ color: "var(--text-muted)" }}
                      >
                        Min-P
                      </label>
                      <input
                        type="number"
                        min={0}
                        max={1}
                        step={0.01}
                        value={params.minP ?? ""}
                        onChange={(e) => {
                          const n = Number.parseFloat(e.target.value);
                          void updateParams({
                            ...params,
                            minP:
                              Number.isFinite(n) && n >= 0 && n <= 1 ? n : null,
                          });
                        }}
                        placeholder="0.05"
                        className={`${inputCls} font-mono`}
                        style={inputStyle}
                      />
                    </div>
                    <div>
                      <label
                        className="mb-0.5 block text-[10.5px]"
                        style={{ color: "var(--text-muted)" }}
                      >
                        Repeat Pen.
                      </label>
                      <input
                        type="number"
                        min={0.5}
                        max={3}
                        step={0.02}
                        value={params.repeatPenalty ?? ""}
                        onChange={(e) => {
                          const n = Number.parseFloat(e.target.value);
                          void updateParams({
                            ...params,
                            repeatPenalty:
                              Number.isFinite(n) && n >= 0.5 && n <= 3
                                ? n
                                : null,
                          });
                        }}
                        placeholder="1.06"
                        className={`${inputCls} font-mono`}
                        style={inputStyle}
                      />
                    </div>
                    <div>
                      <label
                        className="mb-0.5 block text-[10.5px]"
                        style={{ color: "var(--text-muted)" }}
                      >
                        Reasoning
                      </label>
                      <SelectMenu
                        value={params.reasoningEffort ?? ""}
                        onChange={(v) => {
                          void updateParams({
                            ...params,
                            reasoningEffort:
                              v === "low" || v === "medium" || v === "high"
                                ? v
                                : null,
                          });
                        }}
                        size="sm"
                        className="w-full"
                        options={[
                          { value: "", label: tr(lang, "自動", "Auto") },
                          { value: "low", label: "low" },
                          { value: "medium", label: "medium" },
                          { value: "high", label: "high" },
                        ]}
                        ariaLabel="Reasoning effort"
                      />
                    </div>
                  </div>
                </div>
              </div>
            </div>

            {/* Collapsible System Prompt (eliminates gaping empty textarea box) */}
            <div className="border-t pt-3" style={hairline}>
              <button
                type="button"
                onClick={() => setSysPromptOpen((v) => !v)}
                className="flex w-full items-center justify-between text-[11px] font-medium"
                style={{ color: "var(--text-secondary)" }}
              >
                <span className="flex items-center gap-1.5">
                  {tr(lang, "システムプロンプト", "System Prompt")}
                  {config.systemPrompt.trim() && (
                    <span
                      className="rounded px-1.5 py-0.5 font-mono text-[9.5px]"
                      style={{
                        backgroundColor: "var(--nav-active-bg)",
                        color: "var(--text-muted)",
                      }}
                    >
                      {config.systemPrompt.trim().length}c
                    </span>
                  )}
                </span>
                {sysPromptOpen ? (
                  <ChevronDown className="h-3.5 w-3.5" />
                ) : (
                  <ChevronRight className="h-3.5 w-3.5" />
                )}
              </button>
              <div className="accordion-grid" data-open={sysPromptOpen}>
                <div className="accordion-inner">
                  <textarea
                    rows={4}
                    value={config.systemPrompt}
                    onChange={(e) => void setSystemPrompt(e.target.value)}
                    placeholder={tr(
                      lang,
                      "モデルの役割や回答スタイルを指定...",
                      "Define assistant role and response style...",
                    )}
                    className={`${inputCls} mt-2 resize-y`}
                    style={inputStyle}
                  />
                </div>
              </div>
            </div>

            {/* GBNF（折りたたみでスッキリ） */}
            <div className="border-t pt-3" style={hairline}>
              <button
                type="button"
                onClick={() => setGbnfOpen((v) => !v)}
                className="flex w-full items-center justify-between text-[11px] font-medium"
                style={{ color: "var(--text-secondary)" }}
              >
                <span>
                  GBNF Grammar
                  {params.grammar?.trim()
                    ? tr(lang, " (有効)", " (Active)")
                    : ""}
                </span>
                {gbnfOpen ? (
                  <ChevronDown className="h-3.5 w-3.5" />
                ) : (
                  <ChevronRight className="h-3.5 w-3.5" />
                )}
              </button>
              <div className="accordion-grid" data-open={gbnfOpen}>
                <div className="accordion-inner">
                  <div className="mt-2 space-y-2">
                    <div className="flex flex-wrap gap-1">
                      {GBNF_PRESETS.map((gp) => (
                        <button
                          key={gp.label}
                          type="button"
                          onClick={() =>
                            void updateParams({
                              ...params,
                              grammar: gp.grammar || null,
                            })
                          }
                          className={btnCls}
                          style={{
                            borderColor: "var(--border-subtle)",
                            color: "var(--text-secondary)",
                          }}
                        >
                          {lang === "en" ? gp.labelEn : gp.label}
                        </button>
                      ))}
                    </div>
                    <textarea
                      rows={3}
                      value={params.grammar ?? ""}
                      onChange={(e) =>
                        void updateParams({
                          ...params,
                          grammar: e.target.value.trim()
                            ? e.target.value
                            : null,
                        })
                      }
                      placeholder={tr(lang, "空欄で無効", "Empty = disabled")}
                      className={`${inputCls} resize-y font-mono text-[11px]`}
                      style={inputStyle}
                    />
                  </div>
                </div>
              </div>
            </div>
          </>
        )}

        {activeTab === "rag" && (
          <>
            <div
              className="flex items-center justify-between rounded-lg border px-3 py-2.5"
              style={{
                backgroundColor: "var(--bg-surface)",
                borderColor: "var(--border-subtle)",
              }}
            >
              <span className="font-medium">
                {tr(lang, "ローカル RAG", "Local RAG")}
              </span>
              <ToggleSwitch
                checked={config.rag.enabled}
                onChange={(v) => void updateRagConfig({ ...config.rag, enabled: v })}
                ariaLabel={tr(lang, "ローカルRAG切替", "Toggle Local RAG")}
              />
            </div>

            <div className="grid grid-cols-2 gap-2">
              <div>
                <label
                  className="mb-1 block text-[11px]"
                  style={{ color: "var(--text-secondary)" }}
                >
                  Top-K
                </label>
                <input
                  type="number"
                  min={1}
                  max={20}
                  value={config.rag.topK}
                  onChange={(e) => {
                    const n = Number.parseInt(e.target.value, 10);
                    if (Number.isFinite(n) && n >= 1 && n <= 20) {
                      void updateRagConfig({ ...config.rag, topK: n });
                    }
                  }}
                  className={`${inputCls} font-mono`}
                  style={inputStyle}
                />
              </div>
              <div>
                <label
                  className="mb-1 block text-[11px]"
                  style={{ color: "var(--text-secondary)" }}
                >
                  Min Score
                </label>
                <input
                  type="number"
                  min={0}
                  max={5}
                  step={0.05}
                  value={config.rag.minScore}
                  onChange={(e) => {
                    const n = Number.parseFloat(e.target.value);
                    if (Number.isFinite(n) && n >= 0) {
                      void updateRagConfig({ ...config.rag, minScore: n });
                    }
                  }}
                  className={`${inputCls} font-mono`}
                  style={inputStyle}
                />
              </div>
            </div>

            <div className="space-y-1.5">
              <label
                className="block text-[11px]"
                style={{ color: "var(--text-secondary)" }}
              >
                {tr(lang, "フォルダ登録", "Index Folder")}
              </label>
              <div className="flex gap-1.5">
                <input
                  type="text"
                  value={ragPathInput}
                  onChange={(e) => setRagPathInput(e.target.value)}
                  placeholder={tr(lang, "フォルダパス...", "Folder path...")}
                  className={inputCls}
                  style={inputStyle}
                />
                <button
                  type="button"
                  onClick={() => void handlePickRagFolder()}
                  className={btnCls}
                  style={{ borderColor: "var(--border-subtle)" }}
                  aria-label={tr(lang, "フォルダを参照", "Browse folder")}
                >
                  <FolderOpen className="h-3.5 w-3.5" />
                </button>
                <button
                  type="button"
                  onClick={() => void handleIndexPath()}
                  disabled={ragIndexing || !ragPathInput.trim()}
                  className="flex shrink-0 items-center gap-1 rounded-md px-2.5 py-1 text-[11px] font-medium disabled:opacity-40"
                  style={{
                    backgroundColor: "var(--accent)",
                    color: "var(--accent-fg)",
                  }}
                >
                  <FolderPlus className="h-3.5 w-3.5" />
                  {ragIndexing ? "..." : tr(lang, "登録", "Index")}
                </button>
              </div>
              {ragReport && (
                <p className="text-[11px] text-emerald-400">
                  {tr(
                    lang,
                    `${ragReport.filesIndexed} ファイル / ${ragReport.chunksCreated} チャンク`,
                    `${ragReport.filesIndexed} files / ${ragReport.chunksCreated} chunks`,
                  )}
                </p>
              )}
              {ragErr && <p className="text-[11px] text-rose-400">{ragErr}</p>}
            </div>

            <div className="space-y-1.5">
              <label
                className="block text-[11px]"
                style={{ color: "var(--text-secondary)" }}
              >
                {tr(lang, "検索テスト", "Test Search")}
              </label>
              <div className="flex gap-1.5">
                <input
                  type="text"
                  value={ragTestQuery}
                  onChange={(e) => setRagTestQuery(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter") void handleRagTestSearch();
                  }}
                  placeholder={tr(lang, "キーワード...", "Keyword...")}
                  className={inputCls}
                  style={inputStyle}
                />
                <button
                  type="button"
                  onClick={() => void handleRagTestSearch()}
                  className={btnCls}
                  style={{ borderColor: "var(--border-subtle)" }}
                  aria-label={tr(lang, "検索", "Search")}
                >
                  <Search className="h-3.5 w-3.5" />
                </button>
              </div>
              {ragHits.length > 0 && (
                <div
                  className="divide-y rounded-lg border text-[11px]"
                  style={{
                    backgroundColor: "var(--bg-surface)",
                    borderColor: "var(--border-subtle)",
                  }}
                >
                  {ragHits.map((h) => (
                    <div
                      key={`${h.docPath}#${h.chunkIndex}`}
                      className="p-2"
                      style={hairline}
                    >
                      <div className="flex justify-between font-medium">
                        <span className="truncate">{h.docName}</span>
                        <span
                          className="font-mono"
                          style={{ color: "var(--text-muted)" }}
                        >
                          {h.score.toFixed(2)}
                        </span>
                      </div>
                      <p
                        className="mt-0.5 line-clamp-2"
                        style={{ color: "var(--text-secondary)" }}
                      >
                        {h.snippet}
                      </p>
                    </div>
                  ))}
                </div>
              )}
            </div>

            <div className="space-y-1.5">
              <div className="flex items-center justify-between text-[11px]">
                <span style={{ color: "var(--text-secondary)" }}>
                  {tr(lang, "コレクション・登録ソース", "Collections & Sources")} ({ragSources.length})
                </span>
                {ragSources.length > 0 && (
                  <button
                    type="button"
                    onClick={() => void ragClearIndex()}
                    className="text-rose-400 hover:underline"
                  >
                    {tr(lang, "全削除", "Clear all")}
                  </button>
                )}
              </div>
              <div
                className="max-h-60 divide-y overflow-y-auto rounded-lg border"
                style={{
                  backgroundColor: "var(--bg-surface)",
                  borderColor: "var(--border-subtle)",
                }}
              >
                {ragSources.length === 0 ? (
                  <p
                    className="p-3 text-center text-[11px]"
                    style={{ color: "var(--text-muted)" }}
                  >
                    {tr(lang, "登録ソースはありません", "No indexed sources")}
                  </p>
                ) : (
                  (() => {
                    const normKey = (raw: string) =>
                      raw.trim().replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();
                    const disabledList = config.rag.disabledSources ?? [];
                    const disabledSet = new Set(disabledList.map(normKey));
                    const isDocActive = (docPath: string, folderKey: string) => {
                      const dk = normKey(docPath);
                      return !disabledSet.has(dk) && !disabledSet.has(folderKey);
                    };

                    const groups = new Map<
                      string,
                      { folderLabel: string; folderRaw: string; items: typeof ragSources }
                    >();
                    for (const src of ragSources) {
                      const norm = src.docPath.replace(/\\/g, "/");
                      const parts = norm.split("/");
                      const folderRaw = parts.length > 1 ? parts.slice(0, -1).join("/") : "/";
                      const folderLabel =
                        parts.length > 1
                          ? parts[parts.length - 2] || folderRaw
                          : tr(lang, "単体ファイル", "Standalone");
                      const gk = normKey(folderRaw);
                      const existing = groups.get(gk);
                      if (existing) {
                        existing.items.push(src);
                      } else {
                        groups.set(gk, { folderLabel, folderRaw, items: [src] });
                      }
                    }

                    const toggleEntry = (targetRaw: string, enable: boolean) => {
                      const tk = normKey(targetRaw);
                      const nextDisabled = enable
                        ? disabledList.filter((x) => normKey(x) !== tk)
                        : [...disabledList.filter((x) => normKey(x) !== tk), targetRaw];
                      void updateRagConfig({
                        ...config.rag,
                        disabledSources: nextDisabled,
                      });
                    };

                    return Array.from(groups.entries()).map(([folderKey, group]) => {
                      const folderEnabled = !disabledSet.has(folderKey);
                      const activeInGroup = group.items.filter((s) =>
                        isDocActive(s.docPath, folderKey),
                      ).length;
                      return (
                        <div key={folderKey} style={hairline}>
                          <div
                            className="flex items-center justify-between gap-2 px-2.5 py-1.5"
                            style={{ backgroundColor: "var(--bg-muted)" }}
                          >
                            <div className="flex min-w-0 items-center gap-1.5">
                              <FolderOpen
                                className="h-3 w-3 shrink-0"
                                style={{ color: "var(--text-secondary)" }}
                              />
                              <span
                                className="truncate text-[10.5px] font-semibold"
                                title={group.folderRaw}
                              >
                                {group.folderLabel}
                              </span>
                              <span
                                className="shrink-0 font-mono text-[10px]"
                                style={{ color: "var(--text-muted)" }}
                              >
                                {activeInGroup}/{group.items.length}
                              </span>
                            </div>
                            <ToggleSwitch
                              checked={folderEnabled}
                              onChange={(v) => toggleEntry(group.folderRaw, v)}
                              ariaLabel={tr(
                                lang,
                                `コレクション ${group.folderLabel} を検索対象に含める`,
                                `Include collection ${group.folderLabel} in RAG search`,
                              )}
                            />
                          </div>
                          {group.items.map((src) => {
                            const docActive = isDocActive(src.docPath, folderKey);
                            return (
                              <div
                                key={src.docPath}
                                className={`flex items-center justify-between gap-2 border-t px-2.5 py-1.5 ${
                                  docActive ? "" : "opacity-50"
                                }`}
                                style={hairline}
                              >
                                <label className="flex min-w-0 flex-1 cursor-pointer items-center gap-2">
                                  <input
                                    type="checkbox"
                                    checked={docActive}
                                    disabled={!folderEnabled}
                                    onChange={(e) =>
                                      toggleEntry(src.docPath, e.target.checked)
                                    }
                                    className="rounded"
                                  />
                                  <div className="min-w-0">
                                    <p className="truncate text-[11px] font-medium">
                                      {src.docName}
                                    </p>
                                    <p
                                      className="text-[10px]"
                                      style={{ color: "var(--text-muted)" }}
                                    >
                                      {src.chunkCount} chunks
                                    </p>
                                  </div>
                                </label>
                                <button
                                  type="button"
                                  onClick={() => void ragDeleteSource(src.docPath)}
                                  className="hover:text-rose-400"
                                  style={{ color: "var(--text-muted)" }}
                                  aria-label={`Remove ${src.docName}`}
                                >
                                  <Trash2 className="h-3.5 w-3.5" />
                                </button>
                              </div>
                            );
                          })}
                        </div>
                      );
                    });
                  })()
                )}
              </div>
            </div>
          </>
        )}

        {activeTab === "memory" && (
          <>
            <div className="flex gap-1.5">
              <input
                type="text"
                value={memoryInput}
                onChange={(e) => setMemoryInput(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter" && memoryInput.trim()) {
                    void addMemory(memoryInput.trim());
                    setMemoryInput("");
                  }
                }}
                placeholder={tr(lang, "記憶を追加...", "Add a memory...")}
                className={inputCls}
                style={inputStyle}
              />
              <button
                type="button"
                disabled={!memoryInput.trim()}
                onClick={() => {
                  if (!memoryInput.trim()) return;
                  void addMemory(memoryInput.trim());
                  setMemoryInput("");
                }}
                className="flex shrink-0 items-center gap-1 rounded-md px-2.5 py-1 text-[11px] font-medium disabled:opacity-40"
                style={{
                  backgroundColor: "var(--accent)",
                  color: "var(--accent-fg)",
                }}
              >
                <Plus className="h-3.5 w-3.5" />
                {tr(lang, "追加", "Add")}
              </button>
            </div>

            <div className="space-y-1.5">
              <div className="flex items-center justify-between text-[11px]">
                <span style={{ color: "var(--text-secondary)" }}>
                  {tr(lang, "保存済み", "Saved")} ({memories.length})
                </span>
                {memories.length > 0 && (
                  <button
                    type="button"
                    onClick={() => void clearMemories()}
                    className="text-rose-400 hover:underline"
                  >
                    {tr(lang, "全削除", "Clear all")}
                  </button>
                )}
              </div>
              {memories.length === 0 ? (
                <p
                  className="py-6 text-center text-[11px]"
                  style={{ color: "var(--text-muted)" }}
                >
                  {tr(lang, "メモリはありません", "No saved memories")}
                </p>
              ) : (
                <div
                  className="divide-y rounded-lg border"
                  style={{
                    backgroundColor: "var(--bg-surface)",
                    borderColor: "var(--border-subtle)",
                  }}
                >
                  {memories.map((m) => (
                    <div
                      key={m.id}
                      className="flex items-start justify-between gap-2 px-2.5 py-2 text-[11.5px]"
                      style={hairline}
                    >
                      <p className="whitespace-pre-wrap break-words leading-relaxed">
                        {m.content}
                      </p>
                      <button
                        type="button"
                        onClick={() => void deleteMemory(m.id)}
                        className="shrink-0 hover:text-rose-400"
                        style={{ color: "var(--text-muted)" }}
                        aria-label="Delete memory"
                      >
                        <Trash2 className="h-3.5 w-3.5" />
                      </button>
                    </div>
                  ))}
                </div>
              )}
            </div>
          </>
        )}

        {activeTab === "server" && (
          <>
            <div
              className="inspector-server-status rounded-2xl border p-3.5"
              style={{
                backgroundColor: "var(--bg-surface)",
                borderColor: "var(--border-subtle)",
              }}
            >
              <div className="flex items-center justify-between">
                <span className="text-[12px] font-semibold tracking-tight">llama-server</span>
                <span
                  className="server-status-badge rounded-full px-2.5 py-1 text-[10px] font-medium"
                  data-state={serverStatus.phase === "starting" ? "starting" : serverStatus.running ? "running" : "stopped"}
                >
                  {serverStatus.phase === "starting"
                    ? tr(lang, "起動中...", "Starting...")
                    : serverStatus.running
                      ? serverStatus.mainExternal
                        ? tr(lang, "外部稼働中", "External")
                        : `PID ${serverStatus.pid ?? "?"}`
                      : tr(lang, "停止中", "Stopped")}
                </span>
              </div>
              {serverStatus.routerRunning && (
                <div
                  className="server-router-status mt-2 flex items-center justify-between text-[10.5px]"
                >
                  <span>{tr(lang, "126M ルーター", "126M Router")}</span>
                  <span className="server-status-badge rounded-full px-2 py-0.5 text-[10px]" data-state="running">
                    {serverStatus.routerExternal
                      ? tr(lang, "外部稼働中", "External")
                      : `PID ${serverStatus.routerPid ?? "?"}`}
                  </span>
                </div>
              )}
              {threeTierPreset && !config.server.autoStart && (
                <button
                  type="button"
                  onClick={() => void applyThreeTierPresetAndStart()}
                  className="server-secondary-action mt-3 w-full rounded-full border px-3 py-2 text-[11px] font-medium transition-colors duration-100"
                  style={{
                    borderColor: "var(--border-subtle)",
                    color: "var(--text-primary)",
                  }}
                >
                  {tr(
                    lang,
                    "3-Tier 自動起動を適用＆起動",
                    "Apply 3-Tier Auto-Start & Launch",
                  )}
                </button>
              )}
              {serverStatus.running && serverStatus.url && (
                <button
                  type="button"
                  onClick={() => void setApiUrl(serverStatus.url!)}
                  className="server-connect-action mt-3 w-full rounded-full border px-3 py-2 text-[11px] font-medium transition-colors duration-100"
                >
                  {tr(
                    lang,
                    `${serverStatus.url} へ接続`,
                    `Connect to ${serverStatus.url}`,
                  )}
                </button>
              )}
            </div>

            <div className="inspector-server-settings space-y-3.5 rounded-2xl border p-3.5">
              <div className="text-[11px] font-semibold" style={{ color: "var(--text-secondary)" }}>
                {tr(lang, "設定", "Configuration")}
              </div>
              <div>
                <label
                  className="inspector-server-label mb-1.5 block text-[10.5px]"
                  style={{ color: "var(--text-secondary)" }}
                >
                  {tr(lang, "バイナリ", "Binary")}
                </label>
                <div className="flex gap-1.5">
                  <input
                    type="text"
                    value={binPath}
                    onChange={(e) => setBinPath(e.target.value)}
                    onBlur={() => void updateServerConfig(buildServerCfg())}
                    placeholder="llama-server.exe"
                    className={`${inputCls} font-mono`}
                    style={inputStyle}
                  />
                  <button
                    type="button"
                    onClick={() => void handlePickBinary()}
                    className={btnCls}
                    style={{ borderColor: "var(--border-subtle)" }}
                    aria-label={tr(lang, "バイナリを選択", "Browse binary")}
                  >
                    <FolderOpen className="h-3.5 w-3.5" />
                  </button>
                </div>
              </div>

              <div>
                <div className="mb-1.5 flex items-center justify-between text-[10.5px]">
                  <span style={{ color: "var(--text-secondary)" }}>GGUF</span>
                  <button
                    type="button"
                    onClick={() => void scanGgufModels()}
                    className="flex items-center gap-1 text-[10.5px] hover:underline"
                    style={{ color: "var(--text-secondary)" }}
                  >
                    <RefreshCw className="h-3 w-3" />
                    {tr(lang, "スキャン", "Scan")}
                  </button>
                </div>
                <div className="flex gap-1.5">
                  <input
                    type="text"
                    value={modelPath}
                    onChange={(e) => setModelPath(e.target.value)}
                    onBlur={() => void updateServerConfig(buildServerCfg())}
                    placeholder="model.gguf"
                    className={`${inputCls} font-mono`}
                    style={inputStyle}
                  />
                  <button
                    type="button"
                    onClick={() => void handlePickGguf()}
                    className={btnCls}
                    style={{ borderColor: "var(--border-subtle)" }}
                    aria-label={tr(lang, "GGUFを選択", "Browse GGUF")}
                  >
                    <FolderOpen className="h-3.5 w-3.5" />
                  </button>
                </div>
                {ggufModels.length > 0 && (
                  <SelectMenu
                    value={modelPath}
                    onChange={(nextPath) => {
                      setModelPath(nextPath);
                      void updateServerConfig(buildServerCfg(nextPath));
                    }}
                    placeholder={`${tr(lang, "検出済み", "Detected")} (${ggufModels.length})...`}
                    size="sm"
                    className="mt-1.5 w-full"
                    options={ggufModels.map((m) => ({
                      value: m.path,
                      label: m.name,
                      badge: `${(m.sizeMb / 1024).toFixed(1)} GB`,
                    }))}
                    ariaLabel="Detected GGUF models"
                  />
                )}
              </div>

              <div className="grid grid-cols-2 gap-2">
                <div>
                  <label
                    className="inspector-server-label mb-1.5 block text-[10.5px]"
                    style={{ color: "var(--text-secondary)" }}
                  >
                    Port
                  </label>
                  <input
                    type="number"
                    min={1}
                    max={65535}
                    value={portInput}
                    onChange={(e) => {
                      const raw = e.target.value;
                      setPortInput(raw);
                      const parsed = Number.parseInt(raw, 10);
                      if (Number.isFinite(parsed) && parsed >= 1 && parsed <= 65535) {
                        setPort(parsed);
                      }
                    }}
                    onBlur={() => {
                      const parsed = Number.parseInt(portInput.trim(), 10);
                      const valid =
                        Number.isFinite(parsed) && parsed >= 1 && parsed <= 65535
                          ? parsed
                          : port || 1235;
                      setPort(valid);
                      setPortInput(String(valid));
                      void updateServerConfig({ ...buildServerCfg(), port: valid });
                    }}
                    className={`${inputCls} font-mono`}
                    style={inputStyle}
                  />
                </div>
                <div>
                  <label
                    className="inspector-server-label mb-1.5 block text-[10.5px]"
                    style={{ color: "var(--text-secondary)" }}
                  >
                    Context (-c)
                  </label>
                  <input
                    type="number"
                    min={256}
                    step={1024}
                    value={ctxInput}
                    onChange={(e) => {
                      const raw = e.target.value;
                      setCtxInput(raw);
                      const parsed = Number.parseInt(raw, 10);
                      if (Number.isFinite(parsed) && parsed >= 256 && parsed <= 2097152) {
                        setCtxSize(parsed);
                      }
                    }}
                    onBlur={() => {
                      const parsed = Number.parseInt(ctxInput.trim(), 10);
                      const valid =
                        Number.isFinite(parsed) && parsed >= 256
                          ? Math.min(2097152, parsed)
                          : ctxSize || 32768;
                      setCtxSize(valid);
                      setCtxInput(String(valid));
                      void updateServerConfig({ ...buildServerCfg(), ctxSize: valid });
                    }}
                    className={`${inputCls} font-mono`}
                    style={inputStyle}
                  />
                  <div className="mt-1 flex flex-wrap gap-1">
                    {[
                      { label: "32K", value: 32768 },
                      { label: "128K", value: 131072 },
                      { label: "256K", value: 262144 },
                    ].map((preset) => {
                      const active = ctxSize === preset.value;
                      return (
                        <button
                          key={preset.value}
                          type="button"
                          onClick={() => {
                            setCtxSize(preset.value);
                            setCtxInput(String(preset.value));
                            void updateServerConfig({
                              ...buildServerCfg(),
                              ctxSize: preset.value,
                            });
                          }}
                          className="rounded border px-1.5 py-0.5 font-mono text-[9.5px] transition-colors duration-100"
                          style={{
                            backgroundColor: active
                              ? "var(--accent)"
                              : "transparent",
                            color: active
                              ? "var(--accent-fg)"
                              : "var(--text-secondary)",
                            borderColor: active
                              ? "transparent"
                              : "var(--border-subtle)",
                          }}
                        >
                          {preset.label}
                        </button>
                      );
                    })}
                  </div>
                </div>
              </div>

              <div className="inspector-server-toggle-row flex items-center justify-between rounded-xl px-3 py-2.5">
                <span style={{ color: "var(--text-secondary)" }}>
                  Flash Attention
                </span>
                <ToggleSwitch
                  checked={flashAttn}
                  onChange={(v) => {
                    setFlashAttn(v);
                    void updateServerConfig({ ...buildServerCfg(), flashAttn: v });
                  }}
                  ariaLabel="Flash Attention"
                />
              </div>

              {serverStatus.running || serverStatus.phase === "starting" ? (
                <button
                  type="button"
                  onClick={() => void handleStopServer()}
                  disabled={serverBusy}
                  className="server-stop-action flex w-full items-center justify-center gap-1.5 rounded-full border py-2.5 font-medium transition-colors disabled:opacity-40"
                >
                  <Square className="h-3 w-3 fill-current" />
                  {tr(lang, "停止", "Stop")}
                </button>
              ) : (
                <button
                  type="button"
                  onClick={() => void handleStartServer()}
                  disabled={serverBusy}
                  className="server-start-action flex w-full items-center justify-center gap-1.5 rounded-full py-2.5 font-medium transition-colors disabled:opacity-40"
                  style={{
                    backgroundColor: "var(--accent)",
                    color: "var(--accent-fg)",
                  }}
                >
                  <Play className="h-3 w-3 fill-current" />
                  {tr(lang, "起動", "Start")}
                </button>
              )}

              {serverErr && (
                <p className="text-[11px] text-rose-400">{serverErr}</p>
              )}
            </div>

            <div>
              <p
                className="mb-2 text-[11px] font-medium"
                style={{ color: "var(--text-secondary)" }}
              >
                {tr(lang, "ログ", "Logs")} ({serverStatus.logs.length})
              </p>
              <div className="server-logs-panel h-40 overflow-y-auto rounded-xl border p-3 font-mono text-[10px] leading-relaxed">
                {serverStatus.logs.length === 0 ? (
                  <span style={{ color: "var(--text-muted)" }}>
                    {tr(lang, "ログなし", "No logs")}
                  </span>
                ) : (
                  (config.ui.maskServerLogs
                    ? serverStatus.logs.map(maskServerLogLine)
                    : serverStatus.logs
                  ).map((line, i) => (
                    <div key={i} className="break-all">
                      {line}
                    </div>
                  ))
                )}
              </div>
            </div>
          </>
        )}
      </div>
    </aside>
  );
}
