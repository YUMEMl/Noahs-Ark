import { open as openDialog } from "@tauri-apps/plugin-dialog";
import {
  Ban,
  Cpu,
  FolderOpen,
  Hand,
  Keyboard,
  Loader2,
  ShieldAlert,
  ShieldCheck,
  Sliders,
} from "lucide-react";
import { estimateSessionContextTokens } from "../lib/tokenEstimate";
import { useChatStore } from "../store/chatStore";
import type { PermissionLevel } from "../types/llm";

interface StatusBarProps {
  onOpenPalette: () => void;
  onOpenSettings: (initialTab?: string) => void;
}

const PERMISSION_LABEL: Record<PermissionLevel, string> = {
  off: "権限: オフ",
  ask: "権限: 毎回確認",
  auto_review: "権限: 自動レビュー",
  allow_all: "権限: すべて許可",
};

function PermissionMiniIcon({ level }: { level: PermissionLevel }) {
  if (level === "off") return <Ban className="h-3 w-3 opacity-60" />;
  if (level === "ask") return <Hand className="h-3 w-3 text-sky-400" />;
  if (level === "auto_review") {
    return <ShieldCheck className="h-3 w-3 text-emerald-400" />;
  }
  return <ShieldAlert className="h-3 w-3 text-amber-400" />;
}

export function StatusBar({ onOpenPalette, onOpenSettings }: StatusBarProps) {
  const config = useChatStore((s) => s.config);
  const currentSession = useChatStore((s) => s.currentSession);
  const streamingProgress = useChatStore((s) =>
    s.currentSession
      ? s.streamingMessages[s.currentSession.id]?.taskProgress ?? null
      : null,
  );
  const streamingRoute = useChatStore((s) =>
    s.currentSession
      ? s.streamingMessages[s.currentSession.id]?.routeDecision ?? null
      : null,
  );
  const connectionStatus = useChatStore((s) => s.connectionStatus);
  const lastLatencyMs = useChatStore((s) => s.lastLatencyMs);
  const serverCtxSize = useChatStore((s) => s.serverCtxSize);
  const gpuTelemetry = useChatStore((s) => s.gpuTelemetry);

  const refreshModels = useChatStore((s) => s.refreshModels);
  const setWorkspaceDir = useChatStore((s) => s.setWorkspaceDir);
  const openRightDrawerTab = useChatStore((s) => s.openRightDrawerTab);

  if (!config || config.ui.showStatusBar !== true) return null;

  const params = currentSession?.params ?? config.defaultParams;
  const activeModel =
    currentSession?.model || config.defaultModel || "モデル未選択";
  const wsLabel = config.workspaceDir
    ? config.workspaceDir.split(/[/\\]/).filter(Boolean).pop() ??
      config.workspaceDir
    : "フォルダ未選択";
  const perm = config.permissionLevel ?? "off";
  const sendOnEnter = config.ui.sendOnEnter ?? true;

  const estTokens = estimateSessionContextTokens(
    config.systemPrompt,
    currentSession?.messages ?? [],
    "",
  );
  const ctxCap =
    params.contextLimit ?? serverCtxSize ?? config.server.ctxSize ?? 8192;
  const ctxSource = params.contextLimit
    ? "手動上限"
    : serverCtxSize
      ? "/props 実測上限"
      : "設定既定値";
  const ctxPct = Math.min(100, Math.round((estTokens / Math.max(1, ctxCap)) * 100));

  const hasAdvancedSampler = Boolean(
    (params.dryMultiplier && params.dryMultiplier > 0) ||
      (params.mirostat && params.mirostat > 0) ||
      (params.xtcProbability && params.xtcProbability > 0) ||
      params.grammar?.trim(),
  );

  const handlePickWorkspace = async () => {
    try {
      const selected = await openDialog({ directory: true, multiple: false });
      if (typeof selected === "string" && selected) {
        await setWorkspaceDir(selected);
      }
    } catch {
      // ダイアログキャンセル時は無視
    }
  };

  const itemCls =
    "flex h-full items-center gap-1.5 px-2.5 text-[11.5px] transition hover:bg-black/5 dark:hover:bg-white/[0.06]";

  return (
    <footer
      className="flex h-[26px] shrink-0 select-none items-center justify-between border-t font-mono"
      style={{
        backgroundColor: "var(--bg-statusbar)",
        borderColor: "var(--border-subtle)",
        color: "var(--text-secondary)",
      }}
    >
      {/* 左クラスタ: 接続 / 作業フォルダ / 権限 / ライブ作業要約 */}
      <div className="flex h-full min-w-0 items-center">
        <button
          type="button"
          onClick={() => void refreshModels()}
          className={itemCls}
          title={`接続先: ${config.apiUrl}（クリックで再接続テスト）`}
        >
          <span
            className={`h-1.5 w-1.5 rounded-full ${
              connectionStatus === "connected"
                ? "bg-emerald-400"
                : connectionStatus === "error"
                  ? "bg-rose-400"
                  : "bg-zinc-500"
            }`}
          />
          <span className="font-sans">
            {connectionStatus === "connected"
              ? `接続中 ${lastLatencyMs ?? 0}ms`
              : connectionStatus === "error"
                ? "未接続"
                : "待機中"}
          </span>
        </button>

        <div
          className="h-3 w-px"
          style={{ backgroundColor: "var(--border-subtle)" }}
        />

        <button
          type="button"
          onClick={() => void handlePickWorkspace()}
          className={`${itemCls} max-w-[165px]`}
          title={
            config.workspaceDir
              ? `作業フォルダ: ${config.workspaceDir}（クリックで変更）`
              : "作業フォルダを選択"
          }
        >
          <FolderOpen className="h-3 w-3 shrink-0 opacity-80" />
          <span className="truncate font-sans">{wsLabel}</span>
        </button>

        <div
          className="hidden h-3 w-px sm:block"
          style={{ backgroundColor: "var(--border-subtle)" }}
        />

        <span
          className="hidden h-full items-center gap-1.5 px-2.5 font-sans text-[11.5px] sm:flex"
          title="現在の AI コマンド実行権限レベル"
        >
          <PermissionMiniIcon level={perm} />
          <span>{PERMISSION_LABEL[perm]}</span>
        </span>

        {config.router?.enabled && (
          <>
            <div
              className="hidden h-3 w-px sm:block"
              style={{ backgroundColor: "var(--border-subtle)" }}
            />
            <button
              type="button"
              onClick={() => onOpenSettings("connection")}
              className={`${itemCls} hidden sm:flex`}
              title={`Auto-Router 有効 (${config.router.model} · ${config.router.apiUrl}) — クリックで設定`}
            >
              <span
                className="h-1.5 w-1.5 shrink-0 rounded-full"
                style={{ backgroundColor: "var(--accent)" }}
              />
              <span>
                {streamingRoute
                  ? `Auto → ${streamingRoute.route} ${streamingRoute.latencyMs}ms`
                  : "Auto"}
              </span>
            </button>
          </>
        )}

        {streamingProgress && (
          <>
            <div
              className="h-3 w-px"
              style={{ backgroundColor: "var(--border-subtle)" }}
            />
            <span
              className="flex h-full max-w-[260px] items-center gap-1.5 px-2.5 font-sans text-[11.5px] font-medium"
              style={{ color: "var(--text-primary)" }}
              title={streamingProgress.focus}
            >
              <Loader2 className="h-3 w-3 shrink-0 animate-spin" />
              <span className="truncate">{streamingProgress.focus}</span>
              {streamingProgress.steps.length > 0 && (
                <span
                  className="shrink-0 font-mono text-[10px]"
                  style={{ color: "var(--text-muted)" }}
                >
                  {
                    streamingProgress.steps.filter((s) => s.status === "done")
                      .length
                  }
                  /{streamingProgress.steps.length}
                </span>
              )}
            </span>
          </>
        )}
      </div>

      {/* 右クラスタ: モデル / サンプリング / コンテキスト / GPU / 送信キー */}
      <div className="flex h-full shrink-0 items-center">
        <button
          type="button"
          onClick={onOpenPalette}
          className={`${itemCls} max-w-[180px]`}
          title={`モデル: ${activeModel}（クリックでコマンドパレット）`}
        >
          <span
            className="h-1.5 w-1.5 shrink-0 rounded-full"
            style={{ backgroundColor: "var(--accent)" }}
          />
          <span className="truncate">{activeModel}</span>
        </button>

        <div
          className="hidden h-3 w-px md:block"
          style={{ backgroundColor: "var(--border-subtle)" }}
        />

        <button
          type="button"
          onClick={() => void openRightDrawerTab("params")}
          className={`${itemCls} hidden md:flex`}
          title="推論パラメータ・サンプラーを開く"
        >
          <Sliders className="h-3 w-3 opacity-75" />
          <span>
            T:{params.temperature.toFixed(2)} P:{params.topP.toFixed(2)}
            {hasAdvancedSampler ? " +" : ""}
          </span>
        </button>

        <div
          className="hidden h-3 w-px sm:block"
          style={{ backgroundColor: "var(--border-subtle)" }}
        />

        <button
          type="button"
          onClick={() => onOpenSettings("params")}
          className={`${itemCls} hidden sm:flex`}
          title={`推定コンテキスト使用量: 約 ${estTokens.toLocaleString()} / ${ctxCap.toLocaleString()} tokens (${ctxPct}% · ${ctxSource})`}
        >
          <span
            className={
              ctxPct > 85 ? "text-amber-400" : undefined
            }
          >
            CTX {estTokens >= 1000 ? `${(estTokens / 1000).toFixed(1)}k` : estTokens}/
            {Math.round(ctxCap / 1024)}k
          </span>
        </button>

        {gpuTelemetry && (
          <>
            <div
              className="hidden h-3 w-px lg:block"
              style={{ backgroundColor: "var(--border-subtle)" }}
            />
            <button
              type="button"
              onClick={() => void openRightDrawerTab("params")}
              className={`${itemCls} hidden lg:flex`}
              title={`${gpuTelemetry.name} · GPU ${gpuTelemetry.utilizationPct}% · ${gpuTelemetry.temperatureC}°C`}
            >
              <Cpu className="h-3 w-3 opacity-75" />
              <span>
                {(gpuTelemetry.vramUsedMb / 1024).toFixed(1)}/
                {(gpuTelemetry.vramTotalMb / 1024).toFixed(0)}GB ·{" "}
                {gpuTelemetry.temperatureC}°C
              </span>
            </button>
          </>
        )}

        <div
          className="hidden h-3 w-px xl:block"
          style={{ backgroundColor: "var(--border-subtle)" }}
        />

        <button
          type="button"
          onClick={() => onOpenSettings("keybindings")}
          className={`${itemCls} hidden font-sans xl:flex`}
          title="送信キー・ショートカット設定を開く"
        >
          <Keyboard className="h-3 w-3 opacity-75" />
          <span>{sendOnEnter ? "Enter 送信" : "Ctrl+Enter 送信"}</span>
        </button>
      </div>
    </footer>
  );
}
