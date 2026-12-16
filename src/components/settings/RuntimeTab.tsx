import { Check, Cpu, Play, RefreshCw, Square } from "lucide-react";
import { useEffect, useState } from "react";
import { resolveLanguage, tr } from "../../lib/i18n";
import { withSyncedModelPath } from "../../lib/settingsUtils";
import { useChatStore } from "../../store/chatStore";
import type { ServerLaunchConfig, VramProtectionLevel } from "../../types/llm";
import { ModelHubPanel } from "../ModelHubPanel";
import {
  DEFAULT_SERVER_CONFIG,
  GroupSheet,
  HAIRLINE_STYLE as hairline,
  INPUT_CLS as inputCls,
  INPUT_STYLE as inputStyle,
  SECONDARY_BTN_CLS as secondaryBtnCls,
  VRAM_PRESETS,
  type SettingsTabProps,
} from "./shared";

export function RuntimeTab({ onSavedPulse }: SettingsTabProps) {
  const config = useChatStore((s) => s.config);
  const serverStatus = useChatStore((s) => s.serverStatus);
  const threeTierPreset = useChatStore((s) => s.threeTierPreset);
  const gpuTelemetry = useChatStore((s) => s.gpuTelemetry);
  const ggufModels = useChatStore((s) => s.ggufModels);
  const setVramProtection = useChatStore((s) => s.setVramProtection);
  const updateServerConfig = useChatStore((s) => s.updateServerConfig);
  const startLocalServer = useChatStore((s) => s.startLocalServer);
  const stopLocalServer = useChatStore((s) => s.stopLocalServer);
  const setApiUrl = useChatStore((s) => s.setApiUrl);
  const refreshGpuTelemetry = useChatStore((s) => s.refreshGpuTelemetry);
  const scanGgufModels = useChatStore((s) => s.scanGgufModels);
  const showToast = useChatStore((s) => s.showToast);

  const [serverDraft, setServerDraft] = useState<ServerLaunchConfig>(
    config?.server ?? DEFAULT_SERVER_CONFIG,
  );
  const [ggufScanDir, setGgufScanDir] = useState("");
  const [scanningGguf, setScanningGguf] = useState(false);
  const [serverBusy, setServerBusy] = useState(false);

  useEffect(() => {
    if (config) setServerDraft(config.server);
  }, [config]);

  useEffect(() => {
    void refreshGpuTelemetry();
  }, [refreshGpuTelemetry]);

  if (!config) return null;
  const lang = resolveLanguage(config.ui.language);
  const activeVram: VramProtectionLevel = config.vramProtection ?? "relaxed";

  const handleScanGguf = async () => {
    setScanningGguf(true);
    try {
      await scanGgufModels(ggufScanDir.trim() || undefined);
    } finally {
      setScanningGguf(false);
    }
  };

  const canQuickStart =
    Boolean(serverDraft.binaryPath.trim()) &&
    Boolean(serverDraft.routerMode ? serverDraft.modelsDir?.trim() : serverDraft.modelPath.trim());

  const handleQuickStart = async () => {
    setServerBusy(true);
    try {
      await updateServerConfig(serverDraft);
      const st = await startLocalServer(serverDraft);
      if (st.url && st.url !== config.apiUrl) {
        await setApiUrl(st.url);
      }
      showToast(
        tr(lang, "ローカルサーバーを起動しました", "Local server started"),
        "success",
      );
    } catch (err) {
      showToast(err instanceof Error ? err.message : String(err), "info");
    } finally {
      setServerBusy(false);
    }
  };

  const handleQuickStop = async () => {
    setServerBusy(true);
    try {
      await stopLocalServer();
      showToast(
        tr(lang, "ローカルサーバーを停止しました", "Local server stopped"),
        "info",
      );
    } catch (err) {
      showToast(err instanceof Error ? err.message : String(err), "info");
    } finally {
      setServerBusy(false);
    }
  };

  return (
  <>
    {canQuickStart && (
      <div
        className="flex flex-wrap items-center justify-between gap-3 rounded-2xl border px-4 py-3"
        style={{
          backgroundColor: "var(--bg-surface)",
          borderColor: "var(--border-subtle)",
        }}
      >
        <div className="min-w-0">
          <p className="text-xs font-medium">
            {serverStatus.running
              ? tr(lang, "ローカルサーバー稼働中", "Local server is running")
              : tr(
                  lang,
                  "ランタイムとモデルの準備が完了しています",
                  "Runtime and model are ready to launch",
                )}
          </p>
          <p
            className="mt-0.5 truncate font-mono text-[11px]"
            style={{ color: "var(--text-secondary)" }}
          >
            {serverDraft.modelPath.split(/[\\/]/).pop() || serverDraft.modelsDir}
          </p>
        </div>
        {serverStatus.running || serverStatus.phase === "starting" ? (
          <button
            type="button"
            disabled={serverBusy}
            onClick={() => void handleQuickStop()}
            className="inline-flex items-center gap-1.5 rounded-lg border border-rose-500/35 px-3 py-1.5 text-xs font-medium text-rose-400 transition hover:bg-rose-500/10 disabled:opacity-40"
          >
            <Square className="h-3 w-3" />
            {tr(lang, "停止", "Stop")}
          </button>
        ) : (
          <button
            type="button"
            disabled={serverBusy}
            onClick={() => void handleQuickStart()}
            className="inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium transition hover:opacity-90 disabled:opacity-40"
            style={{
              backgroundColor: "var(--accent)",
              color: "var(--accent-fg)",
            }}
          >
            <Play className="h-3 w-3" />
            {tr(lang, "サーバーを起動", "Start Server")}
          </button>
        )}
      </div>
    )}

    <GroupSheet
      label={tr(lang, "VRAM 保護プリセット", "VRAM Protection Presets")}
    >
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
            className="runtime-vram-option flex w-full items-center justify-between gap-3 px-4 py-3 text-left transition-colors duration-100 hover:bg-black/[0.03] dark:hover:bg-white/[0.03]"
            data-selected={selected}
            style={hairline}
          >
            <div className="min-w-0">
              <div className="flex items-center gap-2">
                <span className="text-xs font-medium">
                  {lang === "en" ? preset.labelEn : preset.label}
                </span>
                <span
                  className="font-mono text-[10.5px]"
                  style={{ color: "var(--text-secondary)" }}
                >
                  {lang === "en" ? preset.ctxLabelEn : preset.ctxLabel}
                </span>
              </div>
              <p
                className="mt-0.5 text-[11px]"
                style={{ color: "var(--text-secondary)" }}
              >
                {lang === "en" ? preset.descEn : preset.desc}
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
      label={tr(lang, "GPU 状態", "GPU Telemetry")}
      action={
        <button
          type="button"
          onClick={() => void refreshGpuTelemetry()}
          className={secondaryBtnCls}
          style={{ borderColor: "var(--border-subtle)" }}
        >
          <RefreshCw className="h-3 w-3" />
          {tr(lang, "更新", "Refresh")}
        </button>
      }
    >
      <div className="p-4">
        {gpuTelemetry ? (
          <div className="runtime-gpu-panel space-y-3">
            <div className="runtime-gpu-summary">
              <span className="runtime-gpu-name flex items-center gap-2 font-medium">
                <Cpu className="h-3.5 w-3.5" />
                {gpuTelemetry.name}
              </span>
              <div className="runtime-gpu-metrics">
                <span>
                  <strong>
                    {(gpuTelemetry.vramUsedMb / 1024).toFixed(2)} /{" "}
                    {(gpuTelemetry.vramTotalMb / 1024).toFixed(1)} GB
                  </strong>
                  <small>VRAM</small>
                </span>
                <span>
                  <strong>{gpuTelemetry.temperatureC}°C</strong>
                  <small>{tr(lang, "温度", "Temp")}</small>
                </span>
                <span>
                  <strong>{gpuTelemetry.utilizationPct}%</strong>
                  <small>GPU</small>
                </span>
              </div>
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
            {tr(
              lang,
              "GPU 情報を取得できませんでした",
              "Unable to retrieve GPU telemetry",
            )}
          </p>
        )}
      </div>
    </GroupSheet>

    <GroupSheet
      label={tr(lang, "ローカル GGUF モデル探索", "Local GGUF Model Scanner")}
    >
      <div className="space-y-3 p-4">
        <div className="flex gap-2">
          <input
            type="text"
            value={ggufScanDir}
            onChange={(e) => setGgufScanDir(e.target.value)}
            placeholder={tr(
              lang,
              "探索フォルダ（空欄で既定パス）",
              "Scan folder (leave empty for defaults)",
            )}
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
            {scanningGguf
              ? tr(lang, "探索中...", "Scanning...")
              : tr(lang, "スキャン", "Scan")}
          </button>
        </div>
        {ggufModels.length > 0 && (
          <div
            className="gguf-model-results max-h-48 divide-y overflow-y-auto rounded-xl border text-xs"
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
                  const next = withSyncedModelPath(serverDraft, entry.path);
                  setServerDraft(next);
                  void updateServerConfig(next);
                  onSavedPulse();
                }}
                className="gguf-model-row flex w-full items-center justify-between gap-2 px-3 py-2.5 text-left hover:bg-black/[0.04] dark:hover:bg-white/[0.04]"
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

    <ModelHubPanel
      lang={lang}
      gpuName={gpuTelemetry?.name}
      gpuVramGb={
        gpuTelemetry && gpuTelemetry.vramTotalMb > 0
          ? gpuTelemetry.vramTotalMb / 1024
          : undefined
      }
      serverDraft={serverDraft}
      detectedRuntime={Boolean(threeTierPreset?.binaryPath)}
      detectedModelAlias={threeTierPreset?.modelAlias}
      onApplyDownloadedModel={(role, savedPath) => {
        const next =
          role === "runtime"
            ? { ...serverDraft, binaryPath: savedPath }
            : role === "router"
              ? { ...serverDraft, launchRouter: true, routerModelPath: savedPath }
              : role === "vision"
                ? { ...serverDraft, withVision: true, mmprojPath: savedPath }
                : role === "draft"
                  ? {
                      ...serverDraft,
                      specMode: savedPath.toLowerCase().includes("dflash")
                        ? ("dflash" as const)
                        : ("draft" as const),
                      specDraftModelPath: savedPath,
                    }
                  : withSyncedModelPath(serverDraft, savedPath);
        setServerDraft(next);
        void updateServerConfig(next);
        onSavedPulse();
      }}
      onToast={showToast}
    />
  </>
  );
}
