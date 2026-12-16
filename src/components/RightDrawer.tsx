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
import {
  applyDownloadedModelToServerConfig,
  isRunnableMainGgufName,
  maskServerLogLine,
  withSyncedModelPath,
} from "../lib/settingsUtils";
import { type RightDrawerTab, useChatStore } from "../store/chatStore";
import { ConfirmButton } from "./ui/ConfirmButton";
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
  // 入力中は下書きだけを持ち、フォーカスが外れたときに 1 回保存する（設定画面と同じ）
  const [sysPromptDraft, setSysPromptDraft] = useState(config?.systemPrompt ?? "");
  const [logsOpen, setLogsOpen] = useState(false);

  useEffect(() => {
    setSysPromptDraft(config?.systemPrompt ?? "");
  }, [config?.systemPrompt]);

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

  const vramRatio = gpuTelemetry
    ? gpuTelemetry.vramUsedMb / Math.max(1, gpuTelemetry.vramTotalMb)
    : 0;
  // Port the running server actually listens on (falls back to the configured one).
  const runningPort = (() => {
    if (!serverStatus.url) return port;
    try {
      return new URL(serverStatus.url).port || port;
    } catch {
      return port;
    }
  })();
  // Offer "Use this server" only when the chat is pointed somewhere else.
  const canConnectToServer = Boolean(
    serverStatus.running &&
      serverStatus.url &&
      serverStatus.url.replace(/\/+$/, "") !== config.apiUrl.replace(/\/+$/, ""),
  );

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

  const runnableGgufModels = ggufModels.filter((m) =>
    isRunnableMainGgufName(m.name),
  );

  const buildServerCfg = (overrideModelPath?: string) => {
    const nextModelPath = (overrideModelPath ?? modelPath).trim();
    const prevModelPath = (config.server.modelPath ?? "").trim();
    const modelChanged =
      nextModelPath.replace(/\\/g, "/").toLowerCase() !==
      prevModelPath.replace(/\\/g, "/").toLowerCase();
    const base = !nextModelPath
      ? config.server
      : modelChanged
        ? applyDownloadedModelToServerConfig(config.server, "main", nextModelPath)
        : withSyncedModelPath(config.server, nextModelPath);
    return {
      ...base,
      modelPath: nextModelPath,
      binaryPath: binPath.trim(),
      host: config.server.host || "127.0.0.1",
      port,
      ctxSize,
      gpuLayers,
      kvCacheType: kvType,
      flashAttn,
    };
  };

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
          <>
            <div className="insp-summary">
              <div className="flex items-center justify-between gap-3">
                <span className="text-[13px] font-medium">
                  {tr(lang, "ファイル変更", "File changes")}
                </span>
                <span className="insp-meta">{fileChanges.length}</span>
              </div>
              <div className="insp-meta mt-1 leading-relaxed">
                {tr(
                  lang,
                  "エージェントが編集したファイルの差分を確認し、必要なら元に戻せます。",
                  "Review agent file edits and restore a file to its saved checkpoint.",
                )}
              </div>
            </div>

            {fileChanges.length === 0 ? (
              <div className="py-8 text-center">
                <FileCode2
                  className="mx-auto mb-2 h-4 w-4"
                  style={{ color: "var(--text-muted)" }}
                />
                <p className="text-xs font-medium">
                  {tr(lang, "ファイル変更はありません", "No file changes yet")}
                </p>
                <p className="insp-meta mt-1">
                  {tr(
                    lang,
                    "エージェントがワークスペースのファイルを編集すると、ここに表示されます。",
                    "Workspace edits made by the agent will appear here.",
                  )}
                </p>
              </div>
            ) : (
              <div className="insp-list">
                {fileChanges.map(({ id, call }) => {
                  const diff = call.diff ?? "";
                  const additions = diff
                    .split("\n")
                    .filter((line) => line.startsWith("+") && !line.startsWith("+++ ")).length;
                  const deletions = diff
                    .split("\n")
                    .filter((line) => line.startsWith("-") && !line.startsWith("--- ")).length;
                  const expanded = expandedChangeId === id;
                  const reverting = revertingChangeId === id;

                  return (
                    <article key={id} className="insp-stack">
                      <p
                        className="break-all font-mono text-[11px] font-medium leading-relaxed"
                        title={call.filePath ?? call.name}
                      >
                        {call.filePath || call.name}
                      </p>
                      <div className="mt-1 flex flex-wrap items-center gap-x-2.5 gap-y-1 text-[10.5px] tabular-nums">
                        <span style={{ color: "var(--activity-success)" }}>
                          +{additions}
                        </span>
                        <span style={{ color: "var(--activity-error)" }}>
                          −{deletions}
                        </span>
                        <span className="insp-meta">
                          {call.reverted
                            ? tr(lang, "復元済み", "Restored")
                            : tr(lang, "チェックポイント保存済み", "Checkpoint saved")}
                        </span>
                      </div>

                      <div className="mt-2.5 flex flex-wrap items-center justify-between gap-2">
                        <button
                          type="button"
                          onClick={() => setExpandedChangeId(expanded ? null : id)}
                          className="insp-btn"
                          aria-expanded={expanded}
                        >
                          {expanded ? (
                            <ChevronDown className="h-3 w-3" />
                          ) : (
                            <ChevronRight className="h-3 w-3" />
                          )}
                          {expanded
                            ? tr(lang, "差分を閉じる", "Hide changes")
                            : tr(lang, "変更内容を表示", "Show changes")}
                        </button>
                        {call.checkpointId && !call.reverted && (
                          <button
                            type="button"
                            disabled={reverting}
                            onClick={() => {
                              if (!call.checkpointId) return;
                              setRevertingChangeId(id);
                              void revertFileCheckpoint(call.checkpointId).finally(() =>
                                setRevertingChangeId(null),
                              );
                            }}
                            className="insp-btn"
                            title={tr(
                              lang,
                              "このチェックポイントからファイルを復元",
                              "Restore this file from its checkpoint",
                            )}
                          >
                            <RotateCcw
                              className={`h-3 w-3 ${reverting ? "animate-spin" : ""}`}
                            />
                            {reverting
                              ? tr(lang, "復元中...", "Restoring...")
                              : tr(lang, "元に戻す", "Revert")}
                          </button>
                        )}
                      </div>

                      {expanded && (
                        <div
                          className="inspector-change-diff mt-2.5 max-h-72 overflow-auto rounded-md border py-1 font-mono text-[10px] leading-relaxed"
                          style={{
                            borderColor: "var(--code-border)",
                            background: "var(--code-bg)",
                          }}
                        >
                          {diff ? (
                            diff.split("\n").map((line, index) => {
                              const added =
                                line.startsWith("+") && !line.startsWith("+++");
                              const removed =
                                line.startsWith("-") && !line.startsWith("---");
                              const hunk = line.startsWith("@@");
                              return (
                                <div
                                  key={index}
                                  className={`whitespace-pre px-2.5 py-0.5 ${
                                    added
                                      ? "activity-diff-add"
                                      : removed
                                        ? "activity-diff-delete"
                                        : hunk
                                          ? "activity-diff-hunk"
                                          : ""
                                  }`}
                                  style={
                                    !added && !removed && !hunk
                                      ? { color: "var(--text-secondary)" }
                                      : undefined
                                  }
                                >
                                  {line || " "}
                                </div>
                              );
                            })
                          ) : (
                            <p className="insp-meta px-3 py-2 font-sans">
                              {tr(lang, "差分データはありません", "No diff data available")}
                            </p>
                          )}
                        </div>
                      )}
                    </article>
                  );
                })}
              </div>
            )}
          </>
        )}

        {activeTab === "params" && (
          <>
            {/* Model summary: plain text status, VRAM as a thin neutral meter */}
            <div className="insp-summary">
              <div className="flex items-center justify-between gap-3">
                <span className="min-w-0 truncate text-[13px] font-medium">
                  {currentSession?.model || tr(lang, "モデル未選択", "No model selected")}
                </span>
                <span
                  className="insp-meta flex shrink-0 items-center gap-1.5"
                  title={
                    connectionStatus === "connected" && lastLatencyMs
                      ? `${lastLatencyMs} ms`
                      : undefined
                  }
                >
                  <span
                    className="insp-dot"
                    data-state={connectionStatus === "connected" ? "running" : "stopped"}
                  />
                  {connectionStatus === "connected"
                    ? tr(lang, "接続済み", "Connected")
                    : tr(lang, "未接続", "Offline")}
                </span>
              </div>
              {gpuTelemetry && (
                <>
                  <div className="insp-meta mt-1">
                    {tr(
                      lang,
                      `VRAM ${(gpuTelemetry.vramUsedMb / 1024).toFixed(1)} / ${(gpuTelemetry.vramTotalMb / 1024).toFixed(1)} GB 使用中`,
                      `VRAM ${(gpuTelemetry.vramUsedMb / 1024).toFixed(1)} of ${(gpuTelemetry.vramTotalMb / 1024).toFixed(1)} GB`,
                    )}
                    {gpuTelemetry.temperatureC > 0 && `, ${gpuTelemetry.temperatureC}°C`}
                  </div>
                  <div
                    className="mt-2 h-[3px] w-full overflow-hidden rounded-full"
                    style={{ backgroundColor: "var(--slider-track)" }}
                  >
                    <div
                      className="h-full rounded-full transition-[width] duration-150"
                      style={{
                        width: `${Math.min(100, Math.round(vramRatio * 100))}%`,
                        backgroundColor:
                          vramRatio > 0.88
                            ? "var(--activity-error)"
                            : vramRatio > 0.72
                              ? "#f59e0b"
                              : "var(--text-secondary)",
                      }}
                    />
                  </div>
                </>
              )}
            </div>

            <div className="insp-list">
              {(config.paramPresets?.length ?? 0) > 0 && (
                <div className="insp-row">
                  <span className="insp-label">{tr(lang, "プリセット", "Preset")}</span>
                  <SelectMenu
                    value=""
                    onChange={(val) => {
                      const found = (config.paramPresets ?? []).find(
                        (p) => p.id === val,
                      );
                      if (found) void updateParams(found.params);
                    }}
                    placeholder={tr(lang, "適用する…", "Apply…")}
                    size="sm"
                    className="w-40"
                    align="right"
                    options={(config.paramPresets ?? []).map((rawPreset) => {
                      const pp = localizeParamPreset(rawPreset, lang);
                      return {
                        value: pp.id,
                        label: pp.name,
                        description: pp.description,
                      };
                    })}
                    ariaLabel={tr(lang, "パラメータのプリセット", "Parameter preset")}
                  />
                </div>
              )}

              <div className="insp-stack">
                <div className="flex items-center justify-between">
                  <span className="insp-label">Temperature</span>
                  <SamplingNumberInput
                    value={params.temperature}
                    committedValue={params.temperature}
                    min={0}
                    max={2}
                    step={0.01}
                    className="insp-value-input"
                    ariaLabel={tr(lang, "Temperature を数値で入力", "Enter Temperature")}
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
                    void updateParams({ ...params, temperature: Number(e.target.value) })
                  }
                  className="insp-range"
                  aria-label="Temperature"
                />
              </div>

              <div className="insp-stack">
                <div className="flex items-center justify-between">
                  <span className="insp-label">Top P</span>
                  <SamplingNumberInput
                    value={params.topP}
                    committedValue={params.topP}
                    min={0.01}
                    max={1}
                    step={0.01}
                    className="insp-value-input"
                    ariaLabel={tr(lang, "Top-P を数値で入力", "Enter Top-P")}
                    onCommit={(value) => void updateParams({ ...params, topP: value })}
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
                    void updateParams({ ...params, topP: Number(e.target.value) })
                  }
                  className="insp-range"
                  aria-label="Top P"
                />
              </div>

              <div className="insp-row">
                <span className="insp-label">{tr(lang, "最大トークン", "Max tokens")}</span>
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
                  className="insp-value-input"
                  aria-label={tr(lang, "最大トークン", "Max tokens")}
                />
              </div>

              <div className="insp-row">
                <span className="insp-label">
                  {tr(lang, "繰り返し抑制 (DRY)", "Repetition penalty (DRY)")}
                </span>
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
                      dryMultiplier: Number.isFinite(n) && n >= 0 && n <= 5 ? n : null,
                    });
                  }}
                  placeholder="0.8"
                  className="insp-value-input"
                  aria-label="DRY multiplier"
                />
              </div>

              <div>
                <button
                  type="button"
                  onClick={() => setAdvancedOpen((v) => !v)}
                  className="insp-disclosure"
                  aria-expanded={advancedOpen}
                >
                  <span>{tr(lang, "その他のサンプラー", "More samplers")}</span>
                  {advancedOpen ? (
                    <ChevronDown className="h-3.5 w-3.5" />
                  ) : (
                    <ChevronRight className="h-3.5 w-3.5" />
                  )}
                </button>
                <div className="accordion-grid" data-open={advancedOpen}>
                  <div className="accordion-inner">
                    <div className="mb-2 pl-3">
                      <div className="insp-row">
                        <span className="insp-label">Top K</span>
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
                          className="insp-value-input"
                          aria-label="Top K"
                        />
                      </div>
                      <div className="insp-row">
                        <span className="insp-label">Min P</span>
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
                              minP: Number.isFinite(n) && n >= 0 && n <= 1 ? n : null,
                            });
                          }}
                          placeholder="0.05"
                          className="insp-value-input"
                          aria-label="Min P"
                        />
                      </div>
                      <div className="insp-row">
                        <span className="insp-label">
                          {tr(lang, "繰り返しペナルティ", "Repeat penalty")}
                        </span>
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
                                Number.isFinite(n) && n >= 0.5 && n <= 3 ? n : null,
                            });
                          }}
                          placeholder="1.06"
                          className="insp-value-input"
                          aria-label="Repeat penalty"
                        />
                      </div>
                      <div className="insp-row">
                        <span className="insp-label">
                          {tr(lang, "推論の深さ", "Reasoning effort")}
                        </span>
                        <SelectMenu
                          value={params.reasoningEffort ?? ""}
                          onChange={(v) => {
                            void updateParams({
                              ...params,
                              reasoningEffort:
                                v === "low" || v === "medium" || v === "high" ? v : null,
                            });
                          }}
                          size="sm"
                          className="w-28"
                          align="right"
                          options={[
                            { value: "", label: tr(lang, "自動", "Auto") },
                            { value: "low", label: tr(lang, "低", "Low") },
                            { value: "medium", label: tr(lang, "中", "Medium") },
                            { value: "high", label: tr(lang, "高", "High") },
                          ]}
                          ariaLabel="Reasoning effort"
                        />
                      </div>
                    </div>
                  </div>
                </div>
              </div>

              <div>
                <button
                  type="button"
                  onClick={() => setSysPromptOpen((v) => !v)}
                  className="insp-disclosure"
                  aria-expanded={sysPromptOpen}
                >
                  <span>{tr(lang, "システムプロンプト", "System prompt")}</span>
                  <span className="flex items-center gap-1.5">
                    {config.systemPrompt.trim() && (
                      <span className="insp-meta">
                        {tr(
                          lang,
                          `${config.systemPrompt.trim().length} 文字`,
                          `${config.systemPrompt.trim().length} chars`,
                        )}
                      </span>
                    )}
                    {sysPromptOpen ? (
                      <ChevronDown className="h-3.5 w-3.5" />
                    ) : (
                      <ChevronRight className="h-3.5 w-3.5" />
                    )}
                  </span>
                </button>
                <div className="accordion-grid" data-open={sysPromptOpen}>
                  <div className="accordion-inner">
                    <textarea
                      rows={4}
                      value={sysPromptDraft}
                      onChange={(e) => setSysPromptDraft(e.target.value)}
                      onBlur={() => {
                        if (sysPromptDraft !== config.systemPrompt) {
                          void setSystemPrompt(sysPromptDraft);
                        }
                      }}
                      placeholder={tr(
                        lang,
                        "モデルの役割や回答スタイルを指定",
                        "Describe the assistant's role and tone",
                      )}
                      className={`${inputCls} mb-3 resize-y`}
                      style={inputStyle}
                    />
                  </div>
                </div>
              </div>

              <div>
                <button
                  type="button"
                  onClick={() => setGbnfOpen((v) => !v)}
                  className="insp-disclosure"
                  aria-expanded={gbnfOpen}
                >
                  <span>{tr(lang, "出力文法 (GBNF)", "Output grammar (GBNF)")}</span>
                  <span className="flex items-center gap-1.5">
                    {params.grammar?.trim() && (
                      <span className="insp-meta">{tr(lang, "有効", "On")}</span>
                    )}
                    {gbnfOpen ? (
                      <ChevronDown className="h-3.5 w-3.5" />
                    ) : (
                      <ChevronRight className="h-3.5 w-3.5" />
                    )}
                  </span>
                </button>
                <div className="accordion-grid" data-open={gbnfOpen}>
                  <div className="accordion-inner">
                    <div className="mb-3 space-y-2">
                      <div className="flex flex-wrap gap-1.5">
                        {GBNF_PRESETS.map((gp) => (
                          <button
                            key={gp.label}
                            type="button"
                            onClick={() =>
                              void updateParams({ ...params, grammar: gp.grammar || null })
                            }
                            className="insp-btn"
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
                            grammar: e.target.value.trim() ? e.target.value : null,
                          })
                        }
                        placeholder={tr(lang, "空欄で無効", "Leave empty to turn off")}
                        className={`${inputCls} resize-y font-mono text-[11px]`}
                        style={inputStyle}
                      />
                    </div>
                  </div>
                </div>
              </div>
            </div>
          </>
        )}

        {activeTab === "rag" && (
          <>
            <div className="insp-summary">
              <div className="flex items-center justify-between gap-3">
                <span className="text-[13px] font-medium">
                  {tr(lang, "ローカル RAG", "Local RAG")}
                </span>
                <ToggleSwitch
                  checked={config.rag.enabled}
                  onChange={(v) => void updateRagConfig({ ...config.rag, enabled: v })}
                  ariaLabel={tr(lang, "ローカルRAG切替", "Toggle Local RAG")}
                />
              </div>
              <div className="insp-meta mt-1">
                {tr(
                  lang,
                  `登録ソース ${ragSources.length} 件`,
                  `${ragSources.length} indexed sources`,
                )}
              </div>
            </div>

            <div className="insp-list">
              <div className="insp-row">
                <span className="insp-label">Top K</span>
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
                  className="insp-value-input"
                  aria-label="RAG Top K"
                />
              </div>

              <div className="insp-row">
                <span className="insp-label">{tr(lang, "最小スコア", "Min score")}</span>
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
                  className="insp-value-input"
                  aria-label="RAG Min score"
                />
              </div>

              <div className="insp-stack">
                <div className="flex items-center justify-between gap-2">
                  <span className="insp-label">
                    {tr(lang, "フォルダ登録", "Index folder")}
                  </span>
                  <div className="flex items-center gap-1.5">
                    <button
                      type="button"
                      onClick={() => void handlePickRagFolder()}
                      className="insp-icon-btn"
                      title={tr(lang, "フォルダを参照", "Browse folder")}
                      aria-label={tr(lang, "フォルダを参照", "Browse folder")}
                    >
                      <FolderOpen className="h-3.5 w-3.5" />
                    </button>
                    <button
                      type="button"
                      onClick={() => void handleIndexPath()}
                      disabled={ragIndexing || !ragPathInput.trim()}
                      className="insp-btn is-primary"
                    >
                      <FolderPlus className="h-3 w-3" />
                      {ragIndexing ? "..." : tr(lang, "登録", "Index")}
                    </button>
                  </div>
                </div>
                <input
                  type="text"
                  value={ragPathInput}
                  onChange={(e) => setRagPathInput(e.target.value)}
                  placeholder={tr(lang, "フォルダパス...", "Folder path...")}
                  className="insp-field"
                  spellCheck={false}
                />
                {ragReport && (
                  <p
                    className="mt-1.5 text-[11px]"
                    style={{ color: "var(--activity-success)" }}
                  >
                    {tr(
                      lang,
                      `${ragReport.filesIndexed} ファイル / ${ragReport.chunksCreated} チャンク`,
                      `${ragReport.filesIndexed} files / ${ragReport.chunksCreated} chunks`,
                    )}
                  </p>
                )}
                {ragErr && (
                  <p
                    className="mt-1.5 text-[11px]"
                    style={{ color: "var(--activity-error)" }}
                  >
                    {ragErr}
                  </p>
                )}
              </div>

              <div className="insp-stack">
                <div className="flex items-center justify-between gap-2">
                  <span className="insp-label">
                    {tr(lang, "検索テスト", "Test search")}
                  </span>
                  <button
                    type="button"
                    onClick={() => void handleRagTestSearch()}
                    className="insp-icon-btn"
                    title={tr(lang, "検索", "Search")}
                    aria-label={tr(lang, "検索", "Search")}
                  >
                    <Search className="h-3.5 w-3.5" />
                  </button>
                </div>
                <input
                  type="text"
                  value={ragTestQuery}
                  onChange={(e) => setRagTestQuery(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter") void handleRagTestSearch();
                  }}
                  placeholder={tr(lang, "キーワード...", "Keyword...")}
                  className="insp-field"
                  style={{ fontFamily: "inherit" }}
                />
                {ragHits.length > 0 && (
                  <div className="mt-2 divide-y text-[11px]" style={hairline}>
                    {ragHits.map((h) => (
                      <div
                        key={`${h.docPath}#${h.chunkIndex}`}
                        className="py-1.5"
                        style={hairline}
                      >
                        <div className="flex justify-between gap-2 font-medium">
                          <span className="truncate">{h.docName}</span>
                          <span className="insp-meta shrink-0">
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

              <div className="insp-stack">
                <div className="flex items-center justify-between">
                  <span className="insp-label">
                    {tr(lang, "コレクション・登録ソース", "Collections & sources")} (
                    {ragSources.length})
                  </span>
                  {ragSources.length > 0 && (
                    <ConfirmButton
                      onConfirm={() => {
                        ragClearIndex().catch((err) =>
                          useChatStore
                            .getState()
                            .showError("RAG のソースを削除できませんでした", "Couldn't remove RAG sources", err),
                        );
                      }}
                      className="insp-text-btn hover:text-rose-400"
                      armedStyle={{ color: "var(--status-error)" }}
                      confirmTitle={tr(
                        lang,
                        `もう一度押すと ${ragSources.length} 件のソースをすべて削除します（取り消せません）`,
                        `Click again to remove all ${ragSources.length} sources. This can't be undone.`,
                      )}
                      confirmLabel={tr(lang, "もう一度押して削除", "Click again to remove")}
                    >
                      {tr(lang, "全削除", "Clear all")}
                    </ConfirmButton>
                  )}
                </div>
                <div className="mt-2 max-h-60 overflow-y-auto">
                  {ragSources.length === 0 ? (
                    <p className="insp-meta py-3 text-center">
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
                          <div key={folderKey} className="mb-2 last:mb-0">
                            <div className="flex items-center justify-between gap-2 py-1">
                              <div className="flex min-w-0 items-center gap-1.5">
                                <FolderOpen
                                  className="h-3 w-3 shrink-0"
                                  style={{ color: "var(--text-secondary)" }}
                                />
                                <span
                                  className="truncate text-[11px] font-medium"
                                  title={group.folderRaw}
                                >
                                  {group.folderLabel}
                                </span>
                                <span className="insp-meta shrink-0">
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
                                  className={`flex items-center justify-between gap-2 border-t py-1.5 pl-3 ${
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
                                      <p className="truncate text-[11px]">
                                        {src.docName}
                                      </p>
                                      <p className="insp-meta text-[10px]">
                                        {tr(lang, `${src.chunkCount} チャンク`, `${src.chunkCount} chunks`)}
                                      </p>
                                    </div>
                                  </label>
                                  <button
                                    type="button"
                                    onClick={() => void ragDeleteSource(src.docPath)}
                                    className="insp-icon-btn hover:text-rose-400"
                                    aria-label={tr(lang, `${src.docName} を削除`, `Remove ${src.docName}`)}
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
            </div>
          </>
        )}

        {activeTab === "memory" && (
          <>
            <div className="insp-summary">
              <div className="flex items-center justify-between gap-3">
                <span className="text-[13px] font-medium">
                  {tr(lang, "長期メモリ", "Saved memories")}
                </span>
                <div className="flex items-center gap-2">
                  <span className="insp-meta">{memories.length}</span>
                  {memories.length > 0 && (
                    <ConfirmButton
                      onConfirm={() => void clearMemories()}
                      className="insp-text-btn hover:text-rose-400"
                      armedStyle={{ color: "var(--status-error)" }}
                      confirmTitle={tr(
                        lang,
                        `もう一度押すと ${memories.length} 件のメモリをすべて削除します（取り消せません）`,
                        `Click again to delete all ${memories.length} memories. This can't be undone.`,
                      )}
                      confirmLabel={tr(lang, "もう一度押して削除", "Click again to delete")}
                    >
                      {tr(lang, "全削除", "Clear all")}
                    </ConfirmButton>
                  )}
                </div>
              </div>
              <div className="mt-2.5 flex items-center gap-1.5">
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
                  className="insp-field !mt-0 flex-1"
                  style={{ fontFamily: "inherit" }}
                />
                <button
                  type="button"
                  disabled={!memoryInput.trim()}
                  onClick={() => {
                    if (!memoryInput.trim()) return;
                    void addMemory(memoryInput.trim());
                    setMemoryInput("");
                  }}
                  className="insp-btn is-primary"
                >
                  <Plus className="h-3 w-3" />
                  {tr(lang, "追加", "Add")}
                </button>
              </div>
            </div>

            {memories.length === 0 ? (
              <p className="insp-meta py-6 text-center">
                {tr(lang, "メモリはありません", "No saved memories")}
              </p>
            ) : (
              <div className="insp-list">
                {memories.map((m) => (
                  <div
                    key={m.id}
                    className="flex items-start justify-between gap-2 py-2.5 text-[11.5px]"
                  >
                    <p className="whitespace-pre-wrap break-words leading-relaxed">
                      {m.content}
                    </p>
                    <button
                      type="button"
                      onClick={() => void deleteMemory(m.id)}
                      className="insp-icon-btn shrink-0 hover:text-rose-400"
                      aria-label={tr(lang, "記憶を削除", "Delete memory")}
                    >
                      <Trash2 className="h-3.5 w-3.5" />
                    </button>
                  </div>
                ))}
              </div>
            )}
          </>
        )}

        {activeTab === "server" && (
          <>
            {/* Server summary: name + plain status line; the one action sits on the right */}
            <div className="insp-summary">
              <div className="flex items-center justify-between gap-3">
                <span className="text-[13px] font-medium">llama-server</span>
                {serverStatus.running || serverStatus.phase === "starting" ? (
                  <button
                    type="button"
                    onClick={() => void handleStopServer()}
                    disabled={serverBusy}
                    className="insp-btn is-danger"
                  >
                    <Square className="h-2.5 w-2.5" />
                    {tr(lang, "停止", "Stop")}
                  </button>
                ) : (
                  <button
                    type="button"
                    onClick={() => void handleStartServer()}
                    disabled={serverBusy}
                    className="insp-btn is-primary"
                  >
                    <Play className="h-2.5 w-2.5 fill-current" />
                    {tr(lang, "起動", "Start")}
                  </button>
                )}
              </div>
              <div
                className="insp-meta mt-1 flex items-center gap-1.5"
                title={
                  serverStatus.running && serverStatus.pid
                    ? `PID ${serverStatus.pid}`
                    : undefined
                }
              >
                <span
                  className="insp-dot"
                  data-state={
                    serverStatus.phase === "starting"
                      ? "starting"
                      : serverStatus.running
                        ? "running"
                        : serverStatus.phase === "error"
                          ? "error"
                          : "stopped"
                  }
                />
                {serverStatus.phase === "starting"
                  ? tr(lang, "起動中…", "Starting…")
                  : !serverStatus.running && serverStatus.phase === "error"
                    ? tr(lang, "起動に失敗しました", "Failed to start")
                  : serverStatus.running
                    ? serverStatus.mainExternal
                      ? tr(lang, "外部プロセスで稼働中", "Running externally")
                      : tr(
                          lang,
                          `ポート ${runningPort} で稼働中`,
                          `Running on port ${runningPort}`,
                        )
                    : tr(lang, "停止中", "Stopped")}
              </div>
              {serverStatus.routerRunning && (
                <div className="insp-meta mt-1 flex items-center gap-1.5">
                  <span className="insp-dot" data-state="running" />
                  {tr(lang, "自動振り分け用のモデルも動作中", "Routing model running")}
                </div>
              )}
              {(canConnectToServer || (threeTierPreset && !config.server.autoStart)) && (
                <div className="mt-2.5 flex flex-wrap gap-1.5">
                  {canConnectToServer && (
                    <button
                      type="button"
                      onClick={() => void setApiUrl(serverStatus.url!)}
                      className="insp-btn"
                    >
                      {tr(lang, "このサーバーに接続", "Use this server")}
                    </button>
                  )}
                  {threeTierPreset && !config.server.autoStart && (
                    <button
                      type="button"
                      onClick={async () => {
                        setServerBusy(true);
                        setServerErr(null);
                        try {
                          // 失敗の通知はストア側（エラートースト）で行う
                          await applyThreeTierPresetAndStart();
                        } finally {
                          setServerBusy(false);
                        }
                      }}
                      disabled={serverBusy}
                      className="insp-btn"
                    >
                      {tr(lang, "3-Tier 構成で起動", "Start 3-tier setup")}
                    </button>
                  )}
                </div>
              )}
              {(serverErr ||
                (!serverStatus.running &&
                  serverStatus.phase === "error" &&
                  serverStatus.lastError)) && (
                <p
                  className="mt-2 break-words text-[11px]"
                  style={{ color: "var(--activity-error)" }}
                >
                  {serverErr ?? serverStatus.lastError}
                </p>
              )}
            </div>

            <div className="insp-list">
              <div className="insp-stack">
                <div className="flex items-center justify-between">
                  <span className="insp-label">
                    {tr(lang, "サーバープログラム", "Server program")}
                  </span>
                  <button
                    type="button"
                    onClick={() => void handlePickBinary()}
                    className="insp-icon-btn"
                    title={tr(lang, "ファイルを選択", "Browse")}
                    aria-label={tr(lang, "バイナリを選択", "Browse binary")}
                  >
                    <FolderOpen className="h-3.5 w-3.5" />
                  </button>
                </div>
                <input
                  type="text"
                  value={binPath}
                  onChange={(e) => setBinPath(e.target.value)}
                  onBlur={() => void updateServerConfig(buildServerCfg())}
                  placeholder="llama-server.exe"
                  className="insp-field"
                  spellCheck={false}
                />
              </div>

              <div className="insp-stack">
                <div className="flex items-center justify-between">
                  <span className="insp-label">
                    {tr(lang, "モデルファイル", "Model file")}
                  </span>
                  <div className="flex items-center gap-1">
                    <button
                      type="button"
                      onClick={() => void scanGgufModels()}
                      className="insp-icon-btn"
                      title={tr(lang, "GGUF をスキャン", "Scan for GGUF files")}
                      aria-label={tr(lang, "GGUF をスキャン", "Scan for GGUF files")}
                    >
                      <RefreshCw className="h-3.5 w-3.5" />
                    </button>
                    <button
                      type="button"
                      onClick={() => void handlePickGguf()}
                      className="insp-icon-btn"
                      title={tr(lang, "ファイルを選択", "Browse")}
                      aria-label={tr(lang, "GGUFを選択", "Browse GGUF")}
                    >
                      <FolderOpen className="h-3.5 w-3.5" />
                    </button>
                  </div>
                </div>
                <input
                  type="text"
                  value={modelPath}
                  onChange={(e) => setModelPath(e.target.value)}
                  onBlur={() => void updateServerConfig(buildServerCfg())}
                  placeholder="model.gguf"
                  className="insp-field"
                  spellCheck={false}
                />
                {runnableGgufModels.length > 0 && (
                  <SelectMenu
                    value={modelPath}
                    onChange={(nextPath) => {
                      setModelPath(nextPath);
                      void updateServerConfig(buildServerCfg(nextPath));
                    }}
                    placeholder={tr(
                      lang,
                      `検出したモデルから選ぶ (${runnableGgufModels.length})`,
                      `Choose a detected model (${runnableGgufModels.length})`,
                    )}
                    size="sm"
                    className="mt-1.5 w-full"
                    options={runnableGgufModels.map((m) => ({
                      value: m.path,
                      label: m.name,
                      badge: `${(m.sizeMb / 1024).toFixed(1)} GB`,
                    }))}
                    ariaLabel={tr(lang, "見つかった GGUF モデル", "Detected GGUF models")}
                  />
                )}
              </div>

              <div className="insp-row">
                <span className="insp-label">{tr(lang, "ポート", "Port")}</span>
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
                  className="insp-value-input"
                  aria-label={tr(lang, "ポート", "Port")}
                />
              </div>

              <div className="insp-stack">
                <div className="flex items-center justify-between gap-3">
                  <span className="insp-label">
                    {tr(lang, "コンテキスト長", "Context length")}
                  </span>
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
                    className="insp-value-input"
                    aria-label={tr(lang, "コンテキスト長", "Context length")}
                  />
                </div>
                <div className="mt-1 flex justify-end gap-3 pr-1.5">
                  {[
                    { label: "32K", value: 32768 },
                    { label: "128K", value: 131072 },
                    { label: "256K", value: 262144 },
                  ].map((preset) => (
                    <button
                      key={preset.value}
                      type="button"
                      aria-pressed={ctxSize === preset.value}
                      onClick={() => {
                        setCtxSize(preset.value);
                        setCtxInput(String(preset.value));
                        void updateServerConfig({
                          ...buildServerCfg(),
                          ctxSize: preset.value,
                        });
                      }}
                      className="insp-text-btn"
                    >
                      {preset.label}
                    </button>
                  ))}
                </div>
              </div>

              <div className="insp-row">
                <span className="insp-label">Flash attention</span>
                <ToggleSwitch
                  checked={flashAttn}
                  onChange={(v) => {
                    setFlashAttn(v);
                    void updateServerConfig({ ...buildServerCfg(), flashAttn: v });
                  }}
                  ariaLabel="Flash Attention"
                />
              </div>

              <div>
                <button
                  type="button"
                  onClick={() => setLogsOpen((v) => !v)}
                  className="insp-disclosure"
                  aria-expanded={logsOpen}
                >
                  <span>{tr(lang, "ログ", "Logs")}</span>
                  <span className="flex items-center gap-1.5">
                    <span className="insp-meta">
                      {tr(
                        lang,
                        `${serverStatus.logs.length} 行`,
                        `${serverStatus.logs.length} lines`,
                      )}
                    </span>
                    {logsOpen ? (
                      <ChevronDown className="h-3.5 w-3.5" />
                    ) : (
                      <ChevronRight className="h-3.5 w-3.5" />
                    )}
                  </span>
                </button>
                <div className="accordion-grid" data-open={logsOpen}>
                  <div className="accordion-inner">
                    <div className="server-logs-panel mb-3 h-48 overflow-y-auto rounded-md border p-2.5 font-mono text-[10px] leading-relaxed">
                      {serverStatus.logs.length === 0 ? (
                        <span style={{ color: "var(--text-muted)" }}>
                          {tr(lang, "まだログはありません", "No logs yet")}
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
                </div>
              </div>
            </div>
          </>
        )}
      </div>
    </aside>
  );
}
