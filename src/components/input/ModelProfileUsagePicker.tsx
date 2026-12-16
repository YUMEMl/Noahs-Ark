import {
  Check,
  ChevronDown,
  ChevronRight,
  Gauge,
  HardDrive,
  RefreshCw,
} from "lucide-react";
import { useEffect, useRef, useState, type RefObject } from "react";
import { tr } from "../../lib/i18n";
import {
  deriveModelAliasFromPath,
  formatCompactCtx,
  isRunnableMainGgufName,
} from "../../lib/settingsUtils";
import { useChatStore } from "../../store/chatStore";
import {
  DEFAULT_AUTO_ROUTER_CONFIG,
  type LanguageMode,
} from "../../types/llm";

interface ModelProfileUsagePickerProps {
  lang: LanguageMode;
  isLight: boolean;
  ctxPct: number;
  ctxLimit: number;
  estTokens: number;
  modelMenuOpen: boolean;
  setModelMenuOpen: (v: boolean | ((prev: boolean) => boolean)) => void;
  usagePanelOpen: boolean;
  setUsagePanelOpen: (v: boolean | ((prev: boolean) => boolean)) => void;
  setPlusMenuOpen: (v: boolean) => void;
  setPermMenuOpen: (v: boolean) => void;
  modelMenuRef: RefObject<HTMLDivElement | null>;
}

export function ModelProfileUsagePicker({
  lang,
  isLight,
  ctxPct,
  ctxLimit,
  estTokens,
  modelMenuOpen,
  setModelMenuOpen,
  usagePanelOpen,
  setUsagePanelOpen,
  setPlusMenuOpen,
  setPermMenuOpen,
  modelMenuRef,
}: ModelProfileUsagePickerProps) {
  const config = useChatStore((s) => s.config);
  const currentSession = useChatStore((s) => s.currentSession);
  const models = useChatStore((s) => s.models);
  const modelsLoading = useChatStore((s) => s.modelsLoading);
  const modelsError = useChatStore((s) => s.modelsError);
  const gpuTelemetry = useChatStore((s) => s.gpuTelemetry);
  const setModel = useChatStore((s) => s.setModel);
  const applyProfile = useChatStore((s) => s.applyProfile);
  const refreshModels = useChatStore((s) => s.refreshModels);
  const ggufModels = useChatStore((s) => s.ggufModels);
  const scanGgufModels = useChatStore((s) => s.scanGgufModels);
  const switchLocalGgufModel = useChatStore((s) => s.switchLocalGgufModel);
  const serverStatus = useChatStore((s) => s.serverStatus);
  const isStreaming = useChatStore(
    (s) =>
      Boolean(s.currentSession?.isStreaming) ||
      Object.keys(s.streamingMessages).length > 0,
  );
  const [scanningLocalGguf, setScanningLocalGguf] = useState(false);

  // The usage card shows only while the pointer (or keyboard focus) is on "View Usage" or on
  // the card itself. Closing waits a moment so the pointer can cross the gap between them.
  const usageCloseTimer = useRef<number | null>(null);
  const cancelUsageClose = () => {
    if (usageCloseTimer.current !== null) {
      window.clearTimeout(usageCloseTimer.current);
      usageCloseTimer.current = null;
    }
  };
  const showUsage = () => {
    cancelUsageClose();
    setUsagePanelOpen(true);
  };
  const hideUsageSoon = () => {
    cancelUsageClose();
    usageCloseTimer.current = window.setTimeout(() => {
      usageCloseTimer.current = null;
      setUsagePanelOpen(false);
    }, 150);
  };
  useEffect(() => cancelUsageClose, []);
  const [switchingGgufPath, setSwitchingGgufPath] = useState<string | null>(null);
  const routerCfg = config?.router ?? DEFAULT_AUTO_ROUTER_CONFIG;

  useEffect(() => {
    if (!modelMenuOpen || ggufModels.length > 0) return;
    let cancelled = false;
    setScanningLocalGguf(true);
    void scanGgufModels().finally(() => {
      if (!cancelled) setScanningLocalGguf(false);
    });
    return () => {
      cancelled = true;
    };
  }, [modelMenuOpen, ggufModels.length, scanGgufModels]);

  const runnableLocalGgufs = ggufModels.filter((entry) =>
    isRunnableMainGgufName(entry.name),
  );
  const normalizeWinPath = (p?: string) =>
    (p ?? "").trim().replace(/\\/g, "/").toLowerCase();
  const configuredModelPathNorm = normalizeWinPath(config?.server.modelPath);

  const activeProfile = (config?.profiles ?? []).find(
    (p) =>
      p.apiUrl.replace(/\/+$/, "") ===
      (config?.apiUrl ?? "").replace(/\/+$/, ""),
  );
  const isLocalEndpoint =
    /^https?:\/\/(127\.0\.0\.1|localhost|\[::1\])(?::\d+)?(\/|$)/i.test(
      config?.apiUrl ?? "",
    );
  const activeModelName =
    currentSession?.model ||
    models[0] ||
    tr(lang, "モデル未選択", "No model");
  const allModels =
    currentSession?.model && !models.includes(currentSession.model)
      ? [currentSession.model, ...models]
      : models;
  const ctxLeftPct = Math.max(0, 100 - ctxPct);
  const vramFreePct =
    gpuTelemetry && gpuTelemetry.vramTotalMb > 0
      ? Math.max(
          0,
          Math.min(
            100,
            Math.round(
              ((gpuTelemetry.vramTotalMb - gpuTelemetry.vramUsedMb) /
                gpuTelemetry.vramTotalMb) *
                100,
            ),
          ),
        )
      : null;
  const renderUsageRing = (pctLeft: number) => {
    const r = 7;
    const c = 2 * Math.PI * r;
    const offset = c * (1 - pctLeft / 100);
    const stroke =
      pctLeft <= 15
        ? "#f43f5e"
        : pctLeft <= 35
          ? "#f59e0b"
          : "#4ade80";
    return (
      <svg
        width="18"
        height="18"
        viewBox="0 0 18 18"
        className="shrink-0 -rotate-90"
      >
        <circle
          cx="9"
          cy="9"
          r={r}
          fill="none"
          stroke={
            isLight
              ? "rgba(0,0,0,0.1)"
              : "rgba(255,255,255,0.14)"
          }
          strokeWidth="2"
        />
        <circle
          cx="9"
          cy="9"
          r={r}
          fill="none"
          stroke={stroke}
          strokeWidth="2"
          strokeLinecap="round"
          strokeDasharray={c}
          strokeDashoffset={offset}
        />
      </svg>
    );
  };

  return (
    <div ref={modelMenuRef} className="relative">
      <button
        type="button"
        onClick={() => {
          setModelMenuOpen((v) => {
            if (v) setUsagePanelOpen(false);
            return !v;
          });
          setPlusMenuOpen(false);
          setPermMenuOpen(false);
        }}
        className={`flex h-7 max-w-[380px] min-w-0 items-center gap-1.5 rounded-lg px-2 text-[12.5px] transition-colors duration-100 ${
          modelMenuOpen
            ? isLight
              ? "bg-black/[0.07]"
              : "bg-white/[0.09]"
            : isLight
              ? "hover:bg-black/[0.05]"
              : "hover:bg-white/[0.06]"
        }`}
        style={{ color: "var(--text-primary)" }}
        title={[
          tr(lang, `モデル: ${activeModelName}`, `Model: ${activeModelName}`),
          activeProfile
            ? tr(
                lang,
                `接続プロファイル: ${activeProfile.name}`,
                `Connection profile: ${activeProfile.name}`,
              )
            : null,
          tr(lang, "クリックして切替", "Click to switch"),
        ]
          .filter(Boolean)
          .join(" · ")}
      >
        <span className="truncate font-semibold tracking-tight">
          {activeModelName}
        </span>
        <span
          className="hidden min-w-0 truncate text-[11px] font-normal sm:inline"
          style={{ color: "var(--text-muted)" }}
        >
          {activeProfile
            ? tr(lang, `プロファイル: ${activeProfile.name}`, `Profile: ${activeProfile.name}`)
            :
            (isLocalEndpoint
              ? tr(lang, "ローカル", "Local")
              : tr(lang, "クラウド", "Cloud"))}
        </span>
        <ChevronDown
          className={`h-3.5 w-3.5 shrink-0 transition-transform duration-100 ${
            modelMenuOpen ? "rotate-180" : ""
          }`}
          style={{ color: "var(--text-muted)" }}
        />
      </button>

      {modelMenuOpen && (
        <div className="animate-popover-in absolute bottom-full left-0 z-50 mb-2.5 flex items-end gap-2">
          {/* Main Unified Model + Profile Popover (LEFT) */}
          <div className="ui-popover w-[300px] p-1.5">
            <div className="max-h-[210px] overflow-y-auto">
              <div className="flex items-center justify-between px-2.5 py-1">
                <span
                  className="text-[10px] font-medium uppercase tracking-wider"
                  style={{ color: "var(--text-muted)" }}
                >
                  {tr(lang, `使用可能なモデル (${allModels.length})`, `Available models (${allModels.length})`)}
                </span>
                <button
                  type="button"
                  onClick={() => void refreshModels()}
                  disabled={modelsLoading}
                  className="inline-flex items-center gap-1 rounded-md px-1.5 py-1 text-[10px] transition-colors hover:bg-white/[0.06] disabled:opacity-50"
                  style={{ color: "var(--text-secondary)" }}
                  title={tr(lang, "接続先からモデル一覧を再取得", "Reload models from this server")}
                >
                  <RefreshCw className={`h-3 w-3 ${modelsLoading ? "animate-spin" : ""}`} />
                  {tr(lang, "更新", "Refresh")}
                </button>
              </div>
              {allModels.length > 0 ? (
                allModels.map((m) => {
                  const isActive =
                    (currentSession?.model ?? "") === m;
                  return (
                    <button
                      key={m}
                      type="button"
                      onClick={() => {
                        void setModel(m);
                        setModelMenuOpen(false);
                        setUsagePanelOpen(false);
                      }}
                      className={`flex w-full items-center justify-between gap-2 rounded-lg px-2.5 py-2 text-left text-[12.5px] transition-colors duration-75 ${
                        isActive
                          ? isLight
                            ? "bg-black/[0.06]"
                            : "bg-white/[0.08]"
                          : isLight
                            ? "hover:bg-black/[0.04]"
                            : "hover:bg-white/[0.05]"
                      }`}
                    >
                      <div className="flex min-w-0 items-center gap-2">
                        <span className="truncate font-semibold">
                          {m}
                        </span>
                        <span
                          className={`shrink-0 rounded-md px-1.5 py-0.5 text-[10px] font-medium ${
                            isLight
                              ? "bg-black/[0.06] text-zinc-600"
                              : "bg-white/[0.09] text-zinc-300"
                          }`}
                        >
                          {isLocalEndpoint
                            ? tr(lang, "ローカル", "Local")
                            : tr(lang, "クラウド", "Cloud")}
                        </span>
                      </div>
                      {isActive && (
                        <Check className="h-3.5 w-3.5 shrink-0" style={{ color: "var(--text-secondary)" }} />
                      )}
                    </button>
                  );
                })
              ) : (
                <p className="px-2.5 py-2 text-[11px]" style={{ color: "var(--text-muted)" }}>
                  {modelsLoading
                    ? tr(lang, "モデル読込中...", "Loading models...")
                    : tr(lang, "モデルがありません。接続先を確認してください。", "No models found. Check the active server.")}
                </p>
              )}
              {modelsError && (
                <p className="px-2.5 pb-2 text-[10px] leading-relaxed" style={{ color: "var(--status-error)" }}>
                  {modelsError}
                </p>
              )}
            </div>

            {(runnableLocalGgufs.length > 0 || scanningLocalGguf) && (
              <>
                <div
                  className="my-1.5 border-t"
                  style={{ borderColor: "var(--border-subtle)" }}
                />
                <div className="flex items-center justify-between px-2.5 py-1">
                  <span
                    className="flex items-center gap-1 text-[10px] font-medium uppercase tracking-wider"
                    style={{ color: "var(--text-muted)" }}
                  >
                    <HardDrive className="h-3 w-3" />
                    {tr(
                      lang,
                      `ローカル GGUF 切替 (${runnableLocalGgufs.length})`,
                      `Local GGUF Hot-Swap (${runnableLocalGgufs.length})`,
                    )}
                  </span>
                  <button
                    type="button"
                    disabled={scanningLocalGguf || Boolean(switchingGgufPath)}
                    onClick={() => {
                      setScanningLocalGguf(true);
                      void scanGgufModels().finally(() =>
                        setScanningLocalGguf(false),
                      );
                    }}
                    className="inline-flex items-center gap-1 rounded-md px-1.5 py-0.5 text-[10px] transition-colors hover:bg-black/[0.05] dark:hover:bg-white/[0.06] disabled:opacity-50"
                    style={{ color: "var(--text-secondary)" }}
                    title={tr(
                      lang,
                      "PC 内の .gguf モデルを再スキャン",
                      "Rescan local .gguf models",
                    )}
                  >
                    <RefreshCw
                      className={`h-2.5 w-2.5 ${scanningLocalGguf ? "animate-spin" : ""}`}
                    />
                  </button>
                </div>
                <div className="max-h-[155px] overflow-y-auto">
                  {runnableLocalGgufs.map((entry) => {
                    const entryNorm = normalizeWinPath(entry.path);
                    const isConfigured =
                      configuredModelPathNorm.length > 0 &&
                      configuredModelPathNorm === entryNorm;
                    const isThisSwitching = switchingGgufPath === entry.path;
                    const busy =
                      isStreaming ||
                      Boolean(switchingGgufPath) ||
                      serverStatus.phase === "starting";
                    const displayAlias =
                      deriveModelAliasFromPath(entry.path) || entry.name;
                    return (
                      <button
                        key={entry.path}
                        type="button"
                        disabled={busy}
                        onClick={async () => {
                          setSwitchingGgufPath(entry.path);
                          try {
                            await switchLocalGgufModel(entry.path);
                            setModelMenuOpen(false);
                            setUsagePanelOpen(false);
                          } finally {
                            setSwitchingGgufPath(null);
                          }
                        }}
                        className={`flex w-full items-center justify-between gap-2 rounded-lg px-2.5 py-1.5 text-left text-[12px] transition-colors duration-75 disabled:opacity-55 ${
                          isConfigured
                            ? isLight
                              ? "bg-black/[0.06]"
                              : "bg-white/[0.08]"
                            : isLight
                              ? "hover:bg-black/[0.04]"
                              : "hover:bg-white/[0.05]"
                        }`}
                        title={
                          isStreaming
                            ? tr(
                                lang,
                                "応答生成中はローカル GGUF を切り替えられません",
                                "Cannot switch local GGUF while streaming",
                              )
                            : entry.path
                        }
                      >
                        <div className="flex min-w-0 flex-col">
                          <span className="truncate font-medium">
                            {displayAlias}
                          </span>
                          <span
                            className="font-mono text-[10px]"
                            style={{ color: "var(--text-muted)" }}
                          >
                            {(entry.sizeMb / 1024).toFixed(1)} GB
                          </span>
                        </div>
                        {isThisSwitching ? (
                          <RefreshCw
                            className="h-3.5 w-3.5 shrink-0 animate-spin"
                            style={{ color: "var(--text-secondary)" }}
                          />
                        ) : isConfigured ? (
                          <Check
                            className="h-3.5 w-3.5 shrink-0"
                            style={{ color: "var(--text-secondary)" }}
                          />
                        ) : null}
                      </button>
                    );
                  })}
                </div>
              </>
            )}

            {(config?.profiles?.length ?? 0) > 0 && (
              <>
                <div
                  className="my-1.5 border-t"
                  style={{ borderColor: "var(--border-subtle)" }}
                />
                <div
                  className="px-2.5 py-1 text-[10px] font-medium uppercase tracking-wider"
                  style={{ color: "var(--text-muted)" }}
                >
                  {tr(lang, "接続プロファイル", "Profiles")}
                </div>
                <div className="max-h-[145px] overflow-y-auto">
                  {(config?.profiles ?? []).map((p) => {
                    const isProfActive =
                      activeProfile?.id === p.id;
                    return (
                      <button
                        key={p.id}
                        type="button"
                        onClick={() => {
                          void applyProfile(p);
                          setModelMenuOpen(false);
                          setUsagePanelOpen(false);
                        }}
                        className={`flex w-full items-center justify-between gap-2 rounded-lg px-2.5 py-1.5 text-left text-[12px] transition-colors duration-75 ${
                          isProfActive
                            ? isLight
                              ? "bg-black/[0.06]"
                              : "bg-white/[0.08]"
                            : isLight
                              ? "hover:bg-black/[0.04]"
                              : "hover:bg-white/[0.05]"
                        }`}
                      >
                        <div className="flex min-w-0 items-center gap-2">
                          <span className="flex min-w-0 flex-col items-start">
                            <span className="max-w-full truncate">{p.name}</span>
                            {p.defaultModel.trim() && (
                              <span className="max-w-full truncate text-[10px]" style={{ color: "var(--text-muted)" }}>
                                {p.defaultModel}
                              </span>
                            )}
                          </span>
                        </div>
                        {isProfActive ? (
                          <Check className="h-3.5 w-3.5 shrink-0" style={{ color: "var(--text-secondary)" }} />
                        ) : (
                          <ChevronRight className="h-3.5 w-3.5 shrink-0 opacity-35" />
                        )}
                      </button>
                    );
                  })}
                </div>
              </>
            )}

            <div
              className="my-1.5 border-t"
              style={{ borderColor: "var(--border-subtle)" }}
            />
            <button
              type="button"
              onMouseEnter={showUsage}
              onMouseLeave={hideUsageSoon}
              onFocus={showUsage}
              onBlur={hideUsageSoon}
              onClick={showUsage}
              className={`flex w-full items-center justify-between gap-2 rounded-lg px-2.5 py-2 text-left text-[12.5px] font-medium transition-colors duration-75 ${
                usagePanelOpen
                  ? isLight
                    ? "bg-black/[0.07]"
                    : "bg-white/[0.09]"
                  : isLight
                    ? "hover:bg-black/[0.04]"
                    : "hover:bg-white/[0.05]"
              }`}
            >
              <span className="flex items-center gap-2">
                <Gauge className="h-3.5 w-3.5" />
                {tr(lang, "使用状況を表示", "View Usage")}
              </span>
              <ChevronRight
                className="h-3.5 w-3.5"
                style={{ color: "var(--text-muted)" }}
              />
            </button>
          </div>

          {/* Side Usage Flyout Card (RIGHT) */}
          {usagePanelOpen && (
            <div
              className="ui-popover w-[256px] p-3.5"
              onMouseEnter={cancelUsageClose}
              onMouseLeave={hideUsageSoon}
            >
              <div
                className="mb-2.5 text-[11px] font-medium"
                style={{ color: "var(--text-muted)" }}
              >
                {tr(lang, "使用状況", "Usage")}
              </div>

              <div className="mb-3">
                <div className="mb-1.5 text-[12.5px] font-semibold">
                  {tr(lang, "コンテキスト", "Context Window")}
                </div>
                <div className="flex items-center justify-between gap-2">
                  <div>
                    <div
                      className="text-[11.5px]"
                      style={{ color: "var(--text-secondary)" }}
                    >
                      {tr(lang, "残り容量", "Remaining")}
                    </div>
                    <div
                      className="font-mono text-[10.5px] tabular-nums"
                      style={{ color: "var(--text-muted)" }}
                    >
                      {estTokens.toLocaleString()} /{" "}
                      {formatCompactCtx(ctxLimit)} tok
                    </div>
                  </div>
                  <div className="flex items-center gap-2">
                    <span className="font-mono text-[11.5px] tabular-nums">
                      {ctxLeftPct}% {tr(lang, "残", "left")}
                    </span>
                    {renderUsageRing(ctxLeftPct)}
                  </div>
                </div>
              </div>

              {gpuTelemetry && vramFreePct !== null && (
                <div
                  className="border-t pt-2.5"
                  style={{ borderColor: "var(--border-subtle)" }}
                >
                  <div className="mb-1.5 truncate text-[12.5px] font-semibold">
                    {gpuTelemetry.name}
                  </div>
                  <div className="flex items-center justify-between gap-2">
                    <div>
                      <div
                        className="text-[11.5px]"
                        style={{ color: "var(--text-secondary)" }}
                      >
                        {tr(lang, "VRAM 空き", "VRAM Free")}
                      </div>
                      <div
                        className="font-mono text-[10.5px] tabular-nums"
                        style={{ color: "var(--text-muted)" }}
                      >
                        {(gpuTelemetry.vramUsedMb / 1024).toFixed(
                          1,
                        )}{" "}
                        /{" "}
                        {(
                          gpuTelemetry.vramTotalMb / 1024
                        ).toFixed(1)}{" "}
                        GiB · {gpuTelemetry.temperatureC}°C
                      </div>
                    </div>
                    <div className="flex items-center gap-2">
                      <span className="font-mono text-[11.5px] tabular-nums">
                        {vramFreePct}% {tr(lang, "残", "left")}
                      </span>
                      {renderUsageRing(vramFreePct)}
                    </div>
                  </div>
                </div>
              )}

              <div
                className="mt-2.5 flex items-center justify-between border-t pt-2 text-[11px]"
                style={{
                  borderColor: "var(--border-subtle)",
                  color: "var(--text-muted)",
                }}
              >
                <span>
                  {tr(lang, "126M ルーター", "126M Router")}
                </span>
                <span className="font-mono">
                  {routerCfg.enabled
                    ? tr(lang, "有効", "ON")
                    : tr(lang, "無効", "OFF")}
                </span>
              </div>
            </div>
          )}
        </div>
      )}
    </div>
  );
}
