import { Check, ChevronDown, Cpu, Download, ExternalLink, Package, Search, X } from "lucide-react";
import { useEffect, useState } from "react";
import { tr } from "../lib/i18n";
import {
  recommendMainModelId,
  recommendRuntimeBackend,
} from "../lib/modelRecommendations";
import { tauriApi } from "../lib/tauri";
import type { ChatStoreToast } from "../store/chatStore";
import { SelectMenu } from "./ui/SelectMenu";
import type {
  DownloadProgressEvent,
  HfGgufFileEntry,
  HfGgufRepoResult,
  HubCatalogItem,
  LanguageMode,
  RuntimeBackend,
  RuntimeReleaseInfo,
  ServerLaunchConfig,
  VramFitReport,
} from "../types/llm";

const RUNTIME_DOWNLOAD_ID = "runtime-llama-cpp";
const HF_SEARCH_LIMIT = 10;
/** Files shown per repository before "Show all". Most repos list 10-30 quantizations. */
const HF_FILES_COLLAPSED = 4;

type HfFitState =
  | { loading: true }
  | { loading: false; report: VramFitReport }
  | { loading: false; error: string };

interface ModelHubPanelProps {
  lang: LanguageMode;
  gpuName?: string;
  gpuVramGb?: number;
  serverDraft: ServerLaunchConfig;
  detectedRuntime?: boolean;
  detectedModelAlias?: string;
  onApplyDownloadedModel: (role: string, savedPath: string) => void;
  onToast: ChatStoreToast;
}

export function ModelHubPanel({
  lang,
  gpuName,
  gpuVramGb,
  serverDraft,
  detectedRuntime = false,
  detectedModelAlias,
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
  const [runtimeBackend, setRuntimeBackend] = useState<RuntimeBackend>(() =>
    recommendRuntimeBackend(gpuName, gpuVramGb),
  );
  const [userPickedBackend, setUserPickedBackend] = useState(false);
  const [runtimeRelease, setRuntimeRelease] = useState<RuntimeReleaseInfo | null>(
    null,
  );
  const [checkingRuntime, setCheckingRuntime] = useState(false);
  const [runtimeErr, setRuntimeErr] = useState<string | null>(null);
  const [hfQuery, setHfQuery] = useState("");
  const [hfSearching, setHfSearching] = useState(false);
  const [hfResults, setHfResults] = useState<HfGgufRepoResult[]>([]);
  const [hfError, setHfError] = useState<string | null>(null);
  const [hfSearched, setHfSearched] = useState(false);
  const [hfFits, setHfFits] = useState<Record<string, HfFitState>>({});
  const [hfExpanded, setHfExpanded] = useState<Record<string, boolean>>({});

  useEffect(() => {
    if (!userPickedBackend) {
      setRuntimeBackend(recommendRuntimeBackend(gpuName, gpuVramGb));
    }
  }, [gpuName, gpuVramGb, userPickedBackend]);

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
        `${tr(lang, `${item.name} をダウンロードできませんでした`, `Couldn't download ${item.name}`)}: ${err instanceof Error ? err.message : String(err)}`,
        "error",
      );
    }
  };

  const handleSearchHf = async () => {
    const q = hfQuery.trim();
    if (!q) return;
    setHfSearching(true);
    setHfError(null);
    try {
      const res = await tauriApi.searchHfGgufModels(q, HF_SEARCH_LIMIT);
      setHfResults(res);
      setHfSearched(true);
      setHfExpanded({});
    } catch (err) {
      setHfError(err instanceof Error ? err.message : String(err));
    } finally {
      setHfSearching(false);
    }
  };

  const clearHfSearch = () => {
    setHfQuery("");
    setHfResults([]);
    setHfSearched(false);
    setHfError(null);
  };

  // Fit check for one search result, shown under that file instead of in the
  // VRAM panel further up the page (which would leave the result off screen).
  const handleCheckHfFit = async (file: HfGgufFileEntry) => {
    setHfFits((prev) => ({ ...prev, [file.id]: { loading: true } }));
    try {
      const report = await tauriApi.inspectGguf(file.url, inspectCtx, inspectKv, gpuVramGb);
      setHfFits((prev) => ({ ...prev, [file.id]: { loading: false, report } }));
    } catch (err) {
      setHfFits((prev) => ({
        ...prev,
        [file.id]: { loading: false, error: err instanceof Error ? err.message : String(err) },
      }));
    }
  };

  const handleDownloadHfFile = async (repoId: string, file: HfGgufFileEntry) => {
    setDownloads((prev) => ({
      ...prev,
      [file.id]: {
        id: file.id,
        filename: file.filename,
        downloadedBytes: 0,
        totalBytes: 0,
        percent: 0,
        phase: "downloading",
        savedPath: null,
        sha256: null,
        error: null,
      },
    }));
    try {
      const saved = await tauriApi.downloadHubModel({
        id: file.id,
        url: file.url,
        filename: file.filename,
      });
      onToast(
        tr(
          lang,
          `${repoId} / ${file.filename} のダウンロードが完了しました`,
          `Downloaded ${repoId} / ${file.filename}`,
        ),
        "success",
      );
      onApplyDownloadedModel(file.role, saved);
    } catch (err) {
      onToast(
        `${tr(lang, `${file.filename} をダウンロードできませんでした`, `Couldn't download ${file.filename}`)}: ${err instanceof Error ? err.message : String(err)}`,
        "error",
      );
    }
  };

  const handleCheckRuntime = async (backendOverride?: RuntimeBackend) => {
    const target = backendOverride ?? runtimeBackend;
    setCheckingRuntime(true);
    setRuntimeErr(null);
    try {
      const info = await tauriApi.checkLlamaRuntimeRelease(target);
      setRuntimeRelease(info);
    } catch (err) {
      setRuntimeErr(err instanceof Error ? err.message : String(err));
    } finally {
      setCheckingRuntime(false);
    }
  };

  const handleInstallRuntime = async () => {
    setRuntimeErr(null);
    setDownloads((prev) => ({
      ...prev,
      [RUNTIME_DOWNLOAD_ID]: {
        id: RUNTIME_DOWNLOAD_ID,
        filename: `llama.cpp (${runtimeBackend})`,
        downloadedBytes: 0,
        totalBytes: 0,
        percent: 0,
        phase: "fetching",
        savedPath: null,
        sha256: null,
        error: null,
      },
    }));
    try {
      const res = await tauriApi.installLlamaRuntime(runtimeBackend);
      onApplyDownloadedModel("runtime", res.binaryPath);
      onToast(
        tr(
          lang,
          `llama-server (${res.tag} · ${res.backend.toUpperCase()}) を導入し実行ファイルへ設定しました`,
          `Installed llama-server (${res.tag} · ${res.backend.toUpperCase()}) and applied binary path`,
        ),
        "success",
      );
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      setRuntimeErr(msg);
      onToast(
        `${tr(lang, "ランタイムを導入できませんでした", "Couldn't install the runtime")}: ${msg}`,
        "error",
      );
    }
  };

  const runtimeProg = downloads[RUNTIME_DOWNLOAD_ID];
  const recommendedMainModelId = recommendMainModelId(catalog, gpuVramGb);
  const displayCatalog = recommendedMainModelId
    ? [...catalog].sort(
        (a, b) =>
          Number(b.id === recommendedMainModelId) -
          Number(a.id === recommendedMainModelId),
      )
    : catalog;
  const isInstallingRuntime =
    runtimeProg?.phase === "fetching" ||
    runtimeProg?.phase === "downloading" ||
    runtimeProg?.phase === "verifying" ||
    runtimeProg?.phase === "extracting";

  const inputStyle = {
    backgroundColor: "var(--bg-input)",
    borderColor: "var(--border-subtle)",
    color: "var(--text-primary)",
  };

  return (
    <div className="space-y-4">
      {/* Official llama.cpp Runtime 1-Click Installer */}
      <div
        className="model-hub-panel rounded-2xl border"
        style={{
          backgroundColor: "var(--bg-surface)",
          borderColor: "var(--border-subtle)",
        }}
      >
        <div
          className="model-hub-panel-heading flex flex-wrap items-center justify-between gap-2 border-b px-4 py-3 text-xs font-medium"
          style={{ borderColor: "var(--border-subtle)" }}
        >
          <span className="flex items-center gap-1.5">
            <Package className="h-3.5 w-3.5" />
            {tr(
              lang,
              "推論ランタイム 1 クリック導入（公式 ggml-org/llama.cpp）",
              "1-Click Inference Runtime Installer (Official ggml-org/llama.cpp)",
            )}
          </span>
          <span
            className="rounded px-1.5 py-0.5 font-mono text-[10px]"
            style={{
              backgroundColor: serverDraft.binaryPath.trim() || detectedRuntime
                ? "var(--accent-soft)"
                : "var(--bg-input)",
              color: serverDraft.binaryPath.trim() || detectedRuntime
                ? "var(--text-primary)"
                : "var(--text-muted)",
            }}
          >
            {serverDraft.binaryPath.trim()
              ? tr(lang, "設定済み", "Configured")
              : detectedRuntime
                ? tr(lang, "PC内で検出", "Detected on this PC")
              : tr(lang, "未導入", "Not Installed")}
          </span>
        </div>
        <div className="space-y-3 p-4 text-xs">
          <p className="text-[11px]" style={{ color: "var(--text-secondary)" }}>
            {tr(
              lang,
              "GitHub 公式リリースから Windows x64 版 llama-server.exe（CUDA 時は対応 cudart DLL を含む）を安全検証・展開し、そのままサーバーパスへ自動反映します。",
              "Downloads, SHA-256 checks, and securely extracts the official Windows x64 llama-server.exe (plus matching cudart DLLs for CUDA) from GitHub Releases and configures it automatically.",
            )}
          </p>
          {detectedRuntime && !serverDraft.binaryPath.trim() && (
            <p
              className="rounded-lg border px-3 py-2 text-[11px] leading-relaxed"
              style={{
                borderColor: "var(--border-subtle)",
                color: "var(--text-secondary)",
              }}
            >
              {tr(
                lang,
                `このPCに既存のランタイム${detectedModelAlias ? `と「${detectedModelAlias}」` : ""}が見つかりました。チャット画面の「検出したモデルを設定して起動」から接続できます。`,
                `An existing runtime${detectedModelAlias ? ` and “${detectedModelAlias}”` : ""} was found on this PC. Choose “Configure and start detected model” on the chat screen to use it.`,
              )}
            </p>
          )}
          <div className="flex flex-wrap items-center gap-2">
            <SelectMenu
              value={runtimeBackend}
              onChange={(v) => {
                const next = v as RuntimeBackend;
                setUserPickedBackend(true);
                setRuntimeBackend(next);
                setRuntimeRelease(null);
              }}
              size="sm"
              className="w-[210px]"
              options={[
                {
                  value: "cuda",
                  label: tr(lang, "NVIDIA CUDA 12（推奨・DLL同梱）", "NVIDIA CUDA 12 (with cudart)"),
                },
                {
                  value: "vulkan",
                  label: tr(lang, "Vulkan（AMD / Intel / 汎用GPU）", "Vulkan (AMD / Intel / Any GPU)"),
                },
                {
                  value: "cpu",
                  label: tr(lang, "CPU のみ（GPU なし環境）", "CPU Only (No GPU required)"),
                },
              ]}
              ariaLabel={tr(lang, "推論ランタイム", "Inference runtime")}
            />
            <button
              type="button"
              disabled={checkingRuntime || isInstallingRuntime}
              onClick={() => void handleCheckRuntime()}
              className="rounded-md border px-2.5 py-1.5 text-[11px] transition hover:bg-black/[0.05] dark:hover:bg-white/[0.05] disabled:opacity-40"
              style={{ borderColor: "var(--border-subtle)" }}
            >
              {checkingRuntime
                ? tr(lang, "確認中...", "Checking...")
                : tr(lang, "最新版を確認", "Check Latest")}
            </button>
            {isInstallingRuntime ? (
              <button
                type="button"
                onClick={() => void tauriApi.cancelHubDownload(RUNTIME_DOWNLOAD_ID)}
                className="inline-flex items-center gap-1 rounded-md border border-rose-500/30 bg-rose-500/10 px-2.5 py-1.5 text-[11px] text-rose-400"
              >
                <X className="h-3 w-3" />
                {tr(lang, "中止", "Cancel")}
              </button>
            ) : (
              <button
                type="button"
                onClick={() => void handleInstallRuntime()}
                className="inline-flex items-center gap-1 rounded-md px-3 py-1.5 text-[11px] font-medium transition hover:opacity-90"
                style={{
                  backgroundColor: "var(--accent)",
                  color: "var(--accent-fg)",
                }}
              >
                <Download className="h-3 w-3" />
                {tr(lang, "llama-server.exe を導入", "Install llama-server.exe")}
              </button>
            )}
          </div>

          {runtimeRelease && (
            <div
              className="rounded-md border px-3 py-2 font-mono text-[10.5px]"
              style={{
                backgroundColor: "var(--bg-input)",
                borderColor: "var(--border-subtle)",
                color: "var(--text-secondary)",
              }}
            >
              <div>
                {tr(lang, "最新リリース", "Latest Release")}:{" "}
                <strong style={{ color: "var(--text-primary)" }}>
                  {runtimeRelease.tag}
                </strong>{" "}
                · {runtimeRelease.primaryAsset.name} (
                {(runtimeRelease.primaryAsset.sizeBytes / (1024 * 1024)).toFixed(1)} MB)
              </div>
              {runtimeRelease.cudartAsset && (
                <div>
                  + {runtimeRelease.cudartAsset.name} (
                  {(runtimeRelease.cudartAsset.sizeBytes / (1024 * 1024)).toFixed(1)} MB)
                </div>
              )}
            </div>
          )}

          {runtimeProg && runtimeProg.phase !== "cancelled" && (
            <div className="space-y-1">
              <div
                className="h-1.5 w-full overflow-hidden rounded-full"
                style={{ backgroundColor: "var(--slider-track)" }}
              >
                <div
                  className="h-full rounded-full transition-all duration-150"
                  style={{
                    width: `${Math.min(100, Math.round(runtimeProg.percent))}%`,
                    backgroundColor:
                      runtimeProg.phase === "error" ? "#f43f5e" : "var(--accent)",
                  }}
                />
              </div>
              <div
                className="flex items-center justify-between font-mono text-[10.5px]"
                style={{ color: "var(--text-muted)" }}
              >
                <span>
                  {runtimeProg.phase === "fetching"
                    ? tr(lang, "公式リリース情報を取得中...", "Fetching official release...")
                    : runtimeProg.phase === "verifying"
                      ? tr(lang, "SHA-256 検証中...", "Verifying SHA-256...")
                      : runtimeProg.phase === "extracting"
                        ? tr(lang, "安全展開中...", "Extracting securely...")
                        : runtimeProg.phase === "done"
                          ? tr(lang, "導入完了", "Installed")
                          : runtimeProg.phase === "error"
                            ? tr(lang, "失敗しました", "Failed")
                            : `${runtimeProg.percent.toFixed(1)}%`}
                </span>
                {runtimeProg.totalBytes > 0 && (
                  <span>
                    {(runtimeProg.downloadedBytes / (1024 * 1024)).toFixed(1)} /{" "}
                    {(runtimeProg.totalBytes / (1024 * 1024)).toFixed(1)} MB
                  </span>
                )}
              </div>
            </div>
          )}

          {runtimeErr && <p className="text-[11px] text-rose-400">{runtimeErr}</p>}
        </div>
      </div>

      {/* GGUF VRAM & KV Cache Fit Calculator */}
      <div
        className="model-hub-panel rounded-2xl border"
        style={{
          backgroundColor: "var(--bg-surface)",
          borderColor: "var(--border-subtle)",
        }}
      >
        <div
          className="model-hub-panel-heading flex items-center justify-between border-b px-4 py-3 text-xs font-medium"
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
              ariaLabel={tr(lang, "コンテキスト長", "Context size")}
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
              ariaLabel={tr(lang, "KVキャッシュ量子化", "KV cache quantization")}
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

      {/* Hugging Face Arbitrary GGUF Search */}
      <div
        className="model-hub-panel rounded-2xl border"
        style={{
          backgroundColor: "var(--bg-surface)",
          borderColor: "var(--border-subtle)",
        }}
      >
        <div
          className="model-hub-panel-heading flex items-center justify-between border-b px-4 py-3 text-xs font-medium"
          style={{ borderColor: "var(--border-subtle)" }}
        >
          <span className="flex items-center gap-1.5">
            <Search className="h-3.5 w-3.5" />
            {tr(
              lang,
              "Hugging Face GGUF モデル検索・直接導入",
              "Search & Install Hugging Face GGUF Models",
            )}
          </span>
        </div>
        <div className="space-y-3 p-4 text-xs">
          <div className="flex flex-wrap gap-2">
            <div className="relative min-w-[220px] flex-1">
            <input
              type="search"
              value={hfQuery}
              onChange={(e) => setHfQuery(e.target.value)}
              onKeyDown={(e) => {
                if (e.nativeEvent.isComposing) return;
                if (e.key === "Enter") {
                  e.preventDefault();
                  void handleSearchHf();
                } else if (e.key === "Escape" && hfQuery) {
                  e.preventDefault();
                  e.stopPropagation();
                  clearHfSearch();
                }
              }}
              placeholder={tr(
                lang,
                "モデル名やキーワード（例: Qwen3 9B, Gemma 3, DeepSeek R1）",
                "Search GGUF repos (e.g. Qwen3 9B, Gemma 3, DeepSeek R1)",
              )}
              className="hf-search-input w-full rounded-md border py-1.5 pl-2.5 pr-7 text-xs outline-none focus:border-[var(--accent)]"
              style={inputStyle}
            />
            {hfQuery && (
              <button
                type="button"
                onClick={clearHfSearch}
                className="absolute right-1.5 top-1/2 flex h-5 w-5 -translate-y-1/2 items-center justify-center rounded transition hover:bg-black/[0.06] dark:hover:bg-white/[0.08]"
                style={{ color: "var(--text-muted)" }}
                title={tr(lang, "検索をクリア (Esc)", "Clear search (Esc)")}
                aria-label={tr(lang, "検索をクリア", "Clear search")}
              >
                <X className="h-3 w-3" />
              </button>
            )}
            </div>
            <button
              type="button"
              disabled={hfSearching || !hfQuery.trim()}
              onClick={() => void handleSearchHf()}
              className="inline-flex items-center gap-1.5 rounded-md border px-3 py-1.5 text-xs font-medium transition hover:bg-black/[0.05] dark:hover:bg-white/[0.05] disabled:opacity-40"
              style={{ borderColor: "var(--border-subtle)" }}
            >
              <Search className="h-3.5 w-3.5" />
              {hfSearching
                ? tr(lang, "検索中...", "Searching...")
                : tr(lang, "HF 検索", "Search HF")}
            </button>
          </div>

          {hfError && <p className="text-[11px] text-rose-400">{hfError}</p>}

          {hfSearched && !hfSearching && hfResults.length === 0 && !hfError && (
            <p className="text-[11px]" style={{ color: "var(--text-muted)" }}>
              {tr(
                lang,
                "単体実行可能な GGUF ファイルを含むリポジトリが見つかりませんでした。",
                "No repositories with single-file runnable GGUFs matched your query.",
              )}
            </p>
          )}

          {hfResults.length > 0 && (
            <div className="space-y-2.5">
              <p className="text-[11px]" style={{ color: "var(--text-muted)" }}>
                {tr(
                  lang,
                  `${hfResults.length} 件（ダウンロード数順）。「事前診断」は ctx ${inspectCtx.toLocaleString()}・KV ${inspectKv} で、GPU に収まるかを調べます。`,
                  `${hfResults.length} repositories, most downloaded first. Check Fit tests ctx ${inspectCtx.toLocaleString()} with ${inspectKv} KV against your GPU.`,
                )}
              </p>
              {hfResults.map((repo) => {
                const expanded = hfExpanded[repo.repoId] ?? false;
                const visibleFiles = expanded
                  ? repo.files
                  : repo.files.slice(0, HF_FILES_COLLAPSED);
                const hiddenCount = repo.files.length - visibleFiles.length;
                return (
                <div
                  key={repo.repoId}
                  className="rounded-xl border p-3"
                  style={{
                    backgroundColor: "var(--bg-input)",
                    borderColor: "var(--border-subtle)",
                  }}
                >
                  <div className="mb-2 flex flex-wrap items-center justify-between gap-2">
                    <button
                      type="button"
                      onClick={() =>
                        void tauriApi.openExternalUrl(`https://huggingface.co/${repo.repoId}`)
                      }
                      className="inline-flex min-w-0 items-center gap-1 font-mono text-xs font-semibold hover:underline"
                      title={tr(lang, "Hugging Face で開く", "Open on Hugging Face")}
                    >
                      <span className="truncate">{repo.repoId}</span>
                      <ExternalLink className="h-3 w-3 shrink-0 opacity-60" />
                    </button>
                    <span
                      className="font-mono text-[10.5px]"
                      style={{ color: "var(--text-muted)" }}
                    >
                      DL {repo.downloads.toLocaleString()} · ★ {repo.likes.toLocaleString()}
                      {repo.updatedAt ? ` · ${repo.updatedAt.slice(0, 10)}` : ""}
                    </span>
                  </div>
                  <div className="divide-y" style={{ borderColor: "var(--border-subtle)" }}>
                    {visibleFiles.map((file) => {
                      const prog = downloads[file.id];
                      const fit = hfFits[file.id];
                      const isDownloading =
                        prog?.phase === "downloading" || prog?.phase === "verifying";
                      return (
                        <div key={file.id} className="space-y-1.5 py-2 first:pt-0 last:pb-0">
                          <div className="flex flex-wrap items-center justify-between gap-2">
                            <div className="flex min-w-0 flex-wrap items-center gap-1.5">
                              <span className="truncate font-mono text-[11px]">
                                {file.filename}
                              </span>
                              <span
                                className="rounded px-1.5 py-0.5 font-mono text-[10px]"
                                style={{
                                  backgroundColor: "var(--bg-surface)",
                                  color: "var(--text-secondary)",
                                }}
                              >
                                {file.quantization}
                              </span>
                              {file.role !== "main" && (
                                <span
                                  className="rounded px-1.5 py-0.5 text-[10px] font-medium"
                                  style={{
                                    backgroundColor: "var(--accent-soft)",
                                    color: "var(--text-primary)",
                                  }}
                                >
                                  {file.role === "vision"
                                    ? "Vision mmproj"
                                    : file.role === "draft"
                                      ? "Draft / DFlash"
                                      : "Router"}
                                </span>
                              )}
                            </div>
                            <div className="flex items-center gap-1.5">
                              <button
                                type="button"
                                disabled={fit?.loading}
                                onClick={() => void handleCheckHfFit(file)}
                                className="rounded-md border px-2 py-1 text-[11px] transition hover:bg-black/[0.05] dark:hover:bg-white/[0.05] disabled:opacity-50"
                                style={{ borderColor: "var(--border-subtle)" }}
                              >
                                {fit?.loading
                                  ? tr(lang, "診断中...", "Checking...")
                                  : tr(lang, "事前診断", "Check Fit")}
                              </button>
                              {isDownloading ? (
                                <button
                                  type="button"
                                  onClick={() => void tauriApi.cancelHubDownload(file.id)}
                                  className="inline-flex items-center gap-1 rounded-md border border-rose-500/30 bg-rose-500/10 px-2.5 py-1 text-[11px] text-rose-400"
                                >
                                  <X className="h-3 w-3" />
                                  {tr(lang, "中止", "Cancel")}
                                </button>
                              ) : prog?.phase === "done" && prog.savedPath ? (
                                <button
                                  type="button"
                                  onClick={() =>
                                    onApplyDownloadedModel(file.role, prog.savedPath!)
                                  }
                                  className="inline-flex items-center gap-1 rounded-md bg-emerald-500/15 px-2.5 py-1 text-[11px] font-medium text-emerald-400"
                                >
                                  <Check className="h-3 w-3" />
                                  {tr(lang, "設定に適用", "Apply")}
                                </button>
                              ) : (
                                <button
                                  type="button"
                                  onClick={() => void handleDownloadHfFile(repo.repoId, file)}
                                  className="inline-flex items-center gap-1 rounded-full border px-2.5 py-1 text-[11px] font-medium transition-colors"
                                  style={{
                                    backgroundColor: "var(--accent-soft)",
                                    borderColor: "var(--accent-border)",
                                    color: "var(--text-primary)",
                                  }}
                                >
                                  <Download className="h-3 w-3" />
                                  {tr(lang, "導入", "Download")}
                                </button>
                              )}
                            </div>
                          </div>

                          {fit && !fit.loading && (
                            "error" in fit ? (
                              <p className="text-[10.5px] text-rose-400">{fit.error}</p>
                            ) : (
                              <div
                                className="flex flex-wrap items-center gap-x-2 gap-y-1 font-mono text-[10.5px]"
                                style={{ color: "var(--text-secondary)" }}
                              >
                                <span
                                  className={`rounded px-1.5 py-0.5 font-sans font-medium ${
                                    fit.report.fitStatus === "fits_comfortably"
                                      ? "bg-emerald-500/15 text-emerald-500"
                                      : fit.report.fitStatus === "tight_fit"
                                        ? "bg-amber-500/15 text-amber-500"
                                        : "bg-rose-500/15 text-rose-500"
                                  }`}
                                >
                                  {fit.report.fitStatus === "fits_comfortably"
                                    ? tr(lang, "余裕で動作", "Fits comfortably")
                                    : fit.report.fitStatus === "tight_fit"
                                      ? tr(lang, "ギリギリ収まる", "Tight fit")
                                      : tr(lang, "VRAM 超過", "Too big for VRAM")}
                                </span>
                                <span>
                                  {fit.report.totalVramGb} / {fit.report.availableVramGb} GB
                                </span>
                                <span style={{ color: "var(--text-muted)" }}>
                                  {tr(lang, "重み", "weights")} {fit.report.weightsGb} GB ·{" "}
                                  {tr(lang, "推奨", "recommended")} ctx{" "}
                                  {fit.report.recommendedCtx.toLocaleString()} · kv{" "}
                                  {fit.report.recommendedKvType}
                                </span>
                              </div>
                            )
                          )}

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
                                    ? tr(lang, "SHA-256 計算中...", "Computing SHA-256...")
                                    : prog.phase === "done"
                                      ? tr(lang, "完了", "Done")
                                      : prog.phase === "error"
                                        ? tr(lang, "失敗しました", "Failed")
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
                  {(hiddenCount > 0 || expanded) && repo.files.length > HF_FILES_COLLAPSED && (
                    <button
                      type="button"
                      onClick={() =>
                        setHfExpanded((prev) => ({ ...prev, [repo.repoId]: !expanded }))
                      }
                      className="mt-1.5 inline-flex items-center gap-1 rounded-md px-1.5 py-1 text-[11px] transition hover:bg-black/[0.05] dark:hover:bg-white/[0.05]"
                      style={{ color: "var(--text-secondary)" }}
                    >
                      <ChevronDown
                        className={`h-3 w-3 transition-transform ${expanded ? "rotate-180" : ""}`}
                      />
                      {expanded
                        ? tr(lang, "折りたたむ", "Show fewer")
                        : tr(
                            lang,
                            `残り ${hiddenCount} ファイルを表示`,
                            `Show ${hiddenCount} more files`,
                          )}
                    </button>
                  )}
                </div>
                );
              })}
            </div>
          )}
        </div>
      </div>

      {/* Curated Model & Runtime Hub */}
      <div
        className="model-hub-panel rounded-2xl border"
        style={{
          backgroundColor: "var(--bg-surface)",
          borderColor: "var(--border-subtle)",
        }}
      >
        <div
          className="model-hub-panel-heading border-b px-4 py-3 text-xs font-medium"
          style={{ borderColor: "var(--border-subtle)" }}
        >
          {tr(
            lang,
            "内蔵 Model Hub（レジューム・SHA-256 検証付き 1 クリック導入）",
            "Built-in Model Hub (Resumable & SHA-256 Verified 1-Click Download)",
          )}
        </div>
        {recommendedMainModelId && (
          <p
            className="border-b px-4 py-2 text-[11px] leading-relaxed"
            style={{
              borderColor: "var(--border-subtle)",
              color: "var(--text-secondary)",
            }}
          >
            {tr(
              lang,
              `搭載VRAM ${gpuVramGb?.toFixed(1)} GB を目安に、対応する主力モデルを先頭に表示しています。実際の空き容量やコンテキスト長により必要量は変わります。導入前に事前診断してください。`,
              `The main model matching your ${gpuVramGb?.toFixed(1)} GB GPU is shown first. Actual memory needs vary with free VRAM and context length; run Check Fit before downloading.`,
            )}
          </p>
        )}
        <div className="model-hub-list">
          {displayCatalog.map((item) => {
            const prog = downloads[item.id];
            const isDownloading =
              prog?.phase === "downloading" || prog?.phase === "verifying";
            const fitsGpu = !gpuVramGb || gpuVramGb >= item.minVramGb;
            return (
              <div key={item.id} className="model-hub-row space-y-2 p-4 text-xs">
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
                      {item.id === recommendedMainModelId && (
                        <span
                          className="rounded px-1.5 py-0.5 text-[10px] font-medium"
                          style={{
                            backgroundColor: "var(--accent-soft)",
                            color: "var(--accent)",
                          }}
                        >
                          {tr(lang, "このPC向け候補", "Suggested for this PC")}
                        </span>
                      )}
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
                        className="model-hub-download inline-flex items-center gap-1 rounded-full border px-3 py-1.5 text-[11px] font-medium transition-colors"
                        style={{
                          backgroundColor: "var(--accent-soft)",
                          borderColor: "var(--accent-border)",
                          color: "var(--text-primary)",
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
                              ? tr(lang, "失敗しました", "Failed")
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
