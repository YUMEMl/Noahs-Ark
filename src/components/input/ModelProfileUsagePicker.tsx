import {
  Check,
  ChevronDown,
  ChevronRight,
  Cloud,
  Cpu,
  Gauge,
  RefreshCw,
  Server,
} from "lucide-react";
import type { RefObject } from "react";
import { tr } from "../../lib/i18n";
import { formatCompactCtx } from "../../lib/settingsUtils";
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
  const connectionStatus = useChatStore((s) => s.connectionStatus);
  const gpuTelemetry = useChatStore((s) => s.gpuTelemetry);
  const setModel = useChatStore((s) => s.setModel);
  const applyProfile = useChatStore((s) => s.applyProfile);
  const refreshModels = useChatStore((s) => s.refreshModels);
  const routerCfg = config?.router ?? DEFAULT_AUTO_ROUTER_CONFIG;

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
        className={`flex h-7 max-w-[270px] items-center gap-1.5 rounded-lg px-2 text-[12.5px] transition-colors duration-100 ${
          modelMenuOpen
            ? isLight
              ? "bg-black/[0.07]"
              : "bg-white/[0.09]"
            : isLight
              ? "hover:bg-black/[0.05]"
              : "hover:bg-white/[0.06]"
        }`}
        style={{ color: "var(--text-primary)" }}
        title={tr(
          lang,
          "モデル・プロファイル・使用状況を切替",
          "Switch model, profile, and inspect usage",
        )}
      >
        <svg
          width="14"
          height="14"
          viewBox="0 0 16 16"
          className="shrink-0"
          aria-hidden="true"
        >
          <path
            d="M8 1.2L9.8 6.2L14.8 8L9.8 9.8L8 14.8L6.2 9.8L1.2 8L6.2 6.2L8 1.2Z"
            fill={
              connectionStatus === "connected"
                ? "#4ade80"
                : connectionStatus === "error"
                  ? "#f43f5e"
                  : "#71717a"
            }
          />
        </svg>
        <span className="truncate font-semibold tracking-tight">
          {activeModelName}
        </span>
        <span
          className="hidden shrink-0 text-[12px] font-normal sm:inline"
          style={{ color: "var(--text-muted)" }}
        >
          {activeProfile?.name ??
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
                        {isLocalEndpoint ? (
                          <Cpu className="h-3.5 w-3.5 shrink-0 text-emerald-400" />
                        ) : (
                          <Cloud className="h-3.5 w-3.5 shrink-0 text-sky-400" />
                        )}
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
                      {isActive ? (
                        <Check className="h-3.5 w-3.5 shrink-0 text-emerald-400" />
                      ) : (
                        <ChevronRight
                          className="h-3.5 w-3.5 shrink-0 opacity-35"
                        />
                      )}
                    </button>
                  );
                })
              ) : (
                <button
                  type="button"
                  onClick={() => void refreshModels()}
                  disabled={modelsLoading}
                  className={`flex w-full items-center justify-between gap-2 rounded-lg px-2.5 py-2 text-left text-[12px] ${
                    isLight
                      ? "hover:bg-black/[0.04]"
                      : "hover:bg-white/[0.05]"
                  }`}
                  style={{ color: "var(--text-secondary)" }}
                >
                  <span className="flex items-center gap-2">
                    <RefreshCw
                      className={`h-3.5 w-3.5 ${modelsLoading ? "animate-spin" : ""}`}
                    />
                    {modelsLoading
                      ? tr(lang, "モデル読込中...", "Loading models...")
                      : tr(
                          lang,
                          "サーバーからモデル一覧を取得",
                          "Fetch models from server",
                        )}
                  </span>
                </button>
              )}
            </div>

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
                    const profLocal =
                      /^https?:\/\/(127\.0\.0\.1|localhost|\[::1\])(?::\d+)?(\/|$)/i.test(
                        p.apiUrl,
                      );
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
                          {profLocal ? (
                            <Server
                              className="h-3.5 w-3.5 shrink-0"
                              style={{
                                color: "var(--text-muted)",
                              }}
                            />
                          ) : (
                            <Cloud className="h-3.5 w-3.5 shrink-0 text-sky-400" />
                          )}
                          <span className="truncate">
                            {p.name}
                          </span>
                        </div>
                        {isProfActive ? (
                          <Check className="h-3.5 w-3.5 shrink-0 text-emerald-400" />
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
              onMouseEnter={() => setUsagePanelOpen(true)}
              onClick={() => setUsagePanelOpen((v) => !v)}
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
            <div className="ui-popover w-[256px] p-3.5">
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
