import { Check, Cpu, Download, Search, X } from "lucide-react";
import { useEffect, useState } from "react";
import { tr } from "../lib/i18n";
import { tauriApi } from "../lib/tauri";
import { SelectMenu } from "./ui/SelectMenu";
import type {
  DownloadProgressEvent,
  HubCatalogItem,
  LanguageMode,
  ServerLaunchConfig,
  VramFitReport,
} from "../types/llm";

interface ModelHubPanelProps {
  lang: LanguageMode;
  gpuVramGb?: number;
  serverDraft: ServerLaunchConfig;
  onApplyDownloadedModel: (role: string, savedPath: string) => void;
  onToast: (message: string, kind?: "success" | "info") => void;
}

export function ModelHubPanel({
  lang,
  gpuVramGb,
  serverDraft,
  onApplyDownloadedModel,
  onToast,
}: ModelHubPanelProps) {
  const [catalog, setCatalog] = useState<HubCatalogItem[]>([]);
  const [downloads, setDownloads] = useState<Record<string, DownloadProgressEvent>>({});
  const [inspectTarget, setInspectTarget] = useState(serverDraft.modelPath || "");
  const [inspectCtx, setInspectCtx] = useState(16384);
  const [inspectKv, setInspectKv] = useState("q8_0");
  const [inspecting, setInspecting] = useState(false);
  const [fitReport, setFitReport] = useState<VramFitReport | null>(null);
  const [inspectErr, setInspectErr] = useState<string | null>(null);

  useEffect(() => {
    void tauriApi.getHubCatalog().then(setCatalog).catch(() => {});
    let unlisten: (() => void) | undefined;
    void tauriApi
      .onDownloadProgress((ev) => {
        setDownloads((prev) => ({ ...prev, [ev.id]: ev }));
      })
      .then((fn) => {
        unlisten = fn;
      })
      .catch(() => {});
    return () => {
      unlisten?.();
    };
  }, []);

  const handleInspect = async (overrideTarget?: string) => {
    const target = (overrideTarget ?? inspectTarget).trim();
    if (!target) return;
    setInspecting(true);
    setInspectErr(null);
    try {
      const report = await tauriApi.inspectGguf(
        target,
        inspectCtx,
        inspectKv,
        gpuVramGb,
      );
      setFitReport(report);
    } catch (err) {
      setInspectErr(err instanceof Error ? err.message : String(err));
    } finally {
      setInspecting(false);
    }
  };

  const handleDownload = async (item: HubCatalogItem) => {
    setDownloads((prev) => ({
      ...prev,
      [item.id]: {
        id: item.id,
        filename: item.filename,
        downloadedBytes: 0,
        totalBytes: Math.round(item.sizeGb * 1024 * 1024 * 1024),
        percent: 0,
        phase: "downloading",
        savedPath: null,
        sha256: null,
        error: null,
      },
    }));
    try {
      const saved = await tauriApi.downloadHubModel({
        id: item.id,
        url: item.url,
        filename: item.filename,
        expectedSha256: item.sha256 ?? undefined,
      });
      onToast(
        tr(
          lang,
          `${item.name} のダウンロードが完了しました`,
          `Downloaded ${item.name}`,
        ),
        "success",
      );
      onApplyDownloadedModel(item.role, saved);
    } catch (err) {
      onToast(
        err instanceof Error ? err.message : String(err),
        "info",
      );
    }
  };

  const inputStyle = {
    backgroundColor: "var(--bg-input)",
    borderColor: "var(--border-subtle)",
    color: "var(--text-primary)",
  };

  return (
    <div className="space-y-4">
      {/* GGUF VRAM & KV Cache Fit Calculator */}
      <div
        className="overflow-hidden rounded-lg border"
        style={{
          backgroundColor: "var(--bg-surface)",
          borderColor: "var(--border-subtle)",
        }}
      >
        <div
          className="flex items-center justify-between border-b px-4 py-2.5 text-xs font-medium"
          style={{ borderColor: "var(--border-subtle)" }}
        >
          <span className="flex items-center gap-1.5">
            <Cpu className="h-3.5 w-3.5" />
            {tr(
              lang,
              "GGUF ヘッダー事前 VRAM / KV キャッシュ診断",
              "GGUF Header VRAM & KV Cache Fit Calculator",
            )}
          </span>
          {gpuVramGb ? (
            <span
              className="font-mono text-[10.5px]"
              style={{ color: "var(--text-muted)" }}
            >
              GPU: {gpuVramGb.toFixed(1)} GB
            </span>
          ) : null}
        </div>
        <div className="space-y-3 p-4 text-xs">
          <div className="flex flex-wrap gap-2">
            <input
              type="text"
              value={inspectTarget}
              onChange={(e) => setInspectTarget(e.target.value)}
              placeholder={tr(
                lang,
                "ローカル .gguf パス または Hugging Face GGUF URL",
                "Local .gguf path or Hugging Face GGUF URL",
              )}
              className="min-w-[220px] flex-1 rounded-md border px-2.5 py-1.5 font-mono text-xs outline-none focus:border-[var(--accent)]"
              style={inputStyle}
            />
            <SelectMenu
              value={String(inspectCtx)}
              onChange={(v) => setInspectCtx(Number(v))}
              size="sm"
              className="w-[96px] font-mono"
              options={[
                { value: "4096", label: "4K ctx" },
                { value: "8192", label: "8K ctx" },
                { value: "16384", label: "16K ctx" },
                { value: "32768", label: "32K ctx" },
                { value: "65536", label: "64K ctx" },
                { value: "131072", label: "128K ctx" },
                { value: "262144", label: "256K ctx" },
              ]}
              ariaLabel="Context size"
            />
            <SelectMenu
              value={inspectKv}
              onChange={setInspectKv}
              size="sm"
              className="w-[104px] font-mono"
              options={[
                { value: "q8_0", label: "KV Q8_0" },
                { value: "q4_0", label: "KV Q4_0" },
                { value: "f16", label: "KV FP16" },
              ]}
              ariaLabel="KV cache quantization"
            />
            <button
              type="button"
              disabled={inspecting || !inspectTarget.trim()}
              onClick={() => void handleInspect()}
              className="inline-flex items-center gap-1.5 rounded-md border px-3 py-1.5 text-xs font-medium transition hover:bg-black/[0.05] dark:hover:bg-white/[0.05] disabled:opacity-40"
              style={{ borderColor: "var(--border-subtle)" }}
            >
              <Search className="h-3.5 w-3.5" />
              {inspecting
                ? tr(lang, "解析中...", "Inspecting...")
                : tr(lang, "VRAM 診断", "Inspect VRAM")}
            </button>
          </div>

          {inspectErr && <p className="text-[11px] text-rose-400">{inspectErr}</p>}

          {fitReport && (
            <div
              className="space-y-2 rounded-md border p-3 font-mono text-[11px]"
              style={{
                backgroundColor: "var(--bg-input)",
                borderColor: "var(--border-subtle)",
              }}
            >
              <div className="flex flex-wrap items-center justify-between gap-2">
                <span className="font-sans text-xs font-medium">
                  {fitReport.metadata.name} ({fitReport.metadata.architecture} ·{" "}
                  {fitReport.metadata.fileTypeLabel})
                </span>
                <span
                  className={`rounded px-1.5 py-0.5 text-[10.5px] font-medium ${
                    fitReport.fitStatus === "fits_comfortably"
                      ? "bg-emerald-500/15 text-emerald-400"
                      : fitReport.fitStatus === "tight_fit"
                        ? "bg-amber-500/15 text-amber-400"
                        : "bg-rose-500/15 text-rose-400"
                  }`}
                >
                  {fitReport.fitStatus === "fits_comfortably"
                    ? tr(lang, "余裕で動作", "Fits Comfortably")
                    : fitReport.fitStatus === "tight_fit"
                      ? tr(lang, "ギリギリ収まる", "Tight Fit")
                      : tr(lang, "VRAM 超過", "VRAM Overflow")}
                </span>
              </div>
              <div style={{ color: "var(--text-secondary)" }}>
                {tr(lang, "重み", "Weights")}: {fitReport.weightsGb} GB + KV (
                {fitReport.kvCacheType}): {fitReport.kvCacheGb} GB +{" "}
                {tr(lang, "ランタイム", "Runtime")}: {fitReport.runtimeOverheadGb} GB ={" "}
                <strong style={{ color: "var(--text-primary)" }}>
                  {fitReport.totalVramGb} / {fitReport.availableVramGb} GB
                </strong>
              </div>
              <div style={{ color: "var(--text-muted)" }}>
                {tr(lang, "推奨設定", "Recommended")}: ctx=
                {fitReport.recommendedCtx.toLocaleString()} · kv=
                {fitReport.recommendedKvType} · layers={fitReport.metadata.blockCount}
                {fitReport.metadata.kvLayerCount &&
                fitReport.metadata.kvLayerCount < fitReport.metadata.blockCount
                  ? ` (KV ${fitReport.metadata.kvLayerCount})`
                  : ""}{" "}
                · max={fitReport.metadata.contextLength.toLocaleString()} · kv_heads=
                {fitReport.metadata.headCountKv}
              </div>
            </div>
          )}
        </div>
      </div>

      {/* Curated Model & Runtime Hub */}
      <div
        className="overflow-hidden rounded-lg border"
        style={{
          backgroundColor: "var(--bg-surface)",
          borderColor: "var(--border-subtle)",
        }}
      >
        <div
          className="border-b px-4 py-2.5 text-xs font-medium"
          style={{ borderColor: "var(--border-subtle)" }}
        >
          {tr(
            lang,
            "内蔵 Model Hub（レジューム・SHA-256 検証付き 1 クリック導入）",
            "Built-in Model Hub (Resumable & SHA-256 Verified 1-Click Download)",
          )}
        </div>
        <div className="divide-y" style={{ borderColor: "var(--border-subtle)" }}>
          {catalog.map((item) => {
            const prog = downloads[item.id];
            const isDownloading =
              prog?.phase === "downloading" || prog?.phase === "verifying";
            const fitsGpu = !gpuVramGb || gpuVramGb >= item.minVramGb;
            return (
              <div key={item.id} className="space-y-2 p-4 text-xs">
                <div className="flex flex-wrap items-start justify-between gap-2">
                  <div className="min-w-0 flex-1">
                    <div className="flex flex-wrap items-center gap-1.5">
                      <span className="font-medium">{item.name}</span>
                      <span
                        className="rounded px-1.5 py-0.5 font-mono text-[10px]"
                        style={{
                          backgroundColor: "var(--bg-input)",
                          color: "var(--text-secondary)",
                        }}
                      >
                        {item.sizeGb} GB · {item.quantization}
                      </span>
                      <span
                        className={`rounded px-1.5 py-0.5 text-[10px] ${
                          fitsGpu
                            ? "bg-emerald-500/12 text-emerald-400"
                            : "bg-amber-500/12 text-amber-400"
                        }`}
                      >
                        {tr(lang, `推奨 ${item.minVramGb}GB+`, `${item.minVramGb}GB+ VRAM`)}
                      </span>
                    </div>
                    <p
                      className="mt-1 text-[11px]"
                      style={{ color: "var(--text-secondary)" }}
                    >
                      {lang === "en" ? item.descriptionEn : item.descriptionJa}
                    </p>
                  </div>

                  <div className="flex items-center gap-1.5">
                    <button
                      type="button"
                      onClick={() => {
                        setInspectTarget(item.url);
                        void handleInspect(item.url);
                      }}
                      className="rounded-md border px-2 py-1 text-[11px] transition hover:bg-black/[0.05] dark:hover:bg-white/[0.05]"
                      style={{ borderColor: "var(--border-subtle)" }}
                    >
                      {tr(lang, "事前診断", "Check Fit")}
                    </button>
                    {isDownloading ? (
                      <button
                        type="button"
                        onClick={() => void tauriApi.cancelHubDownload(item.id)}
                        className="inline-flex items-center gap-1 rounded-md border border-rose-500/30 bg-rose-500/10 px-2.5 py-1 text-[11px] text-rose-400"
                      >
                        <X className="h-3 w-3" />
                        {tr(lang, "中止", "Cancel")}
                      </button>
                    ) : prog?.phase === "done" && prog.savedPath ? (
                      <button
                        type="button"
                        onClick={() => onApplyDownloadedModel(item.role, prog.savedPath!)}
                        className="inline-flex items-center gap-1 rounded-md bg-emerald-500/15 px-2.5 py-1 text-[11px] font-medium text-emerald-400"
                      >
                        <Check className="h-3 w-3" />
                        {tr(lang, "設定に適用", "Apply")}
                      </button>
                    ) : (
                      <button
                        type="button"
                        onClick={() => void handleDownload(item)}
                        className="inline-flex items-center gap-1 rounded-md px-2.5 py-1 text-[11px] font-medium transition hover:opacity-90"
                        style={{
                          backgroundColor: "var(--accent)",
                          color: "var(--accent-fg)",
                        }}
                      >
                        <Download className="h-3 w-3" />
                        {tr(lang, "導入", "Download")}
                      </button>
                    )}
                  </div>
                </div>

                {prog && prog.phase !== "cancelled" && (
                  <div className="space-y-1">
                    <div
                      className="h-1.5 w-full overflow-hidden rounded-full"
                      style={{ backgroundColor: "var(--slider-track)" }}
                    >
                      <div
                        className="h-full rounded-full transition-all duration-150"
                        style={{
                          width: `${Math.min(100, Math.round(prog.percent))}%`,
                          backgroundColor:
                            prog.phase === "error" ? "#f43f5e" : "var(--accent)",
                        }}
                      />
                    </div>
                    <div
                      className="flex items-center justify-between font-mono text-[10.5px]"
                      style={{ color: "var(--text-muted)" }}
                    >
                      <span>
                        {prog.phase === "verifying"
                          ? tr(lang, "SHA-256 検証中...", "Verifying SHA-256...")
                          : prog.phase === "done"
                            ? tr(lang, "完了", "Done")
                            : prog.phase === "error"
                              ? prog.error || "Error"
                              : `${prog.percent.toFixed(1)}%`}
                      </span>
                      {prog.totalBytes > 0 && (
                        <span>
                          {(prog.downloadedBytes / (1024 * 1024)).toFixed(1)} /{" "}
                          {(prog.totalBytes / (1024 * 1024)).toFixed(1)} MB
                        </span>
                      )}
                    </div>
                  </div>
                )}
              </div>
            );
          })}
        </div>
      </div>
    </div>
  );
}
