import {
  ArrowDown,
  Check,
  Cloud,
  Cpu,
  Download,
  Radar,
  ShieldAlert,
  Terminal,
  X,
} from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { resolveLanguage, tr } from "../lib/i18n";
import { shouldShowFirstRunSetup } from "../lib/providerPresets";
import type { SettingsTab } from "../lib/settingsNav";
import { useChatStore } from "../store/chatStore";
import { InputBar } from "./InputBar";
import { MessageBubble } from "./MessageBubble";

interface ChatViewProps {
  onOpenSettings?: (tab: SettingsTab) => void;
}

export function ChatView({ onOpenSettings }: ChatViewProps = {}) {
  const currentSession = useChatStore((s) => s.currentSession);
  const streamingMessage = useChatStore((s) =>
    s.currentSession ? s.streamingMessages[s.currentSession.id] : undefined,
  );
  const config = useChatStore((s) => s.config);
  const connectionStatus = useChatStore((s) => s.connectionStatus);
  const discoveredServers = useChatStore((s) => s.discoveredServers);
  const serverStatus = useChatStore((s) => s.serverStatus);
  const threeTierPreset = useChatStore((s) => s.threeTierPreset);
  const regenerateLastResponse = useChatStore((s) => s.regenerateLastResponse);
  const editMessageAndResend = useChatStore((s) => s.editMessageAndResend);
  const deleteMessage = useChatStore((s) => s.deleteMessage);
  const forkSessionFromMessage = useChatStore((s) => s.forkSessionFromMessage);
  const switchBranch = useChatStore((s) => s.switchBranch);
  const setSystemPrompt = useChatStore((s) => s.setSystemPrompt);
  const setApiUrl = useChatStore((s) => s.setApiUrl);
  const setModel = useChatStore((s) => s.setModel);
  const sendMessage = useChatStore((s) => s.sendMessage);
  const openRightDrawerTab = useChatStore((s) => s.openRightDrawerTab);
  const autoDiscoverAndConnect = useChatStore((s) => s.autoDiscoverAndConnect);
  const startLocalServer = useChatStore((s) => s.startLocalServer);
  const applyThreeTierPresetAndStart = useChatStore(
    (s) => s.applyThreeTierPresetAndStart,
  );
  const pendingCommandApproval = useChatStore((s) => s.pendingCommandApproval);
  const respondCommandApproval = useChatStore((s) => s.respondCommandApproval);

  const containerRef = useRef<HTMLDivElement | null>(null);
  const bottomRef = useRef<HTMLDivElement | null>(null);
  const [autoScroll, setAutoScroll] = useState(true);
  const [bannerDismissed, setBannerDismissed] = useState(false);
  const [discovering, setDiscovering] = useState(false);
  const [discoverHint, setDiscoverHint] = useState<string | null>(null);

  const isLight = config?.ui.theme === "light";
  const lang = resolveLanguage(config?.ui.language);
  const fontSizeClass =
    config?.ui.fontSize === "sm"
      ? "text-[13px]"
      : config?.ui.fontSize === "lg"
        ? "text-base"
        : "text-sm";

  const messages = currentSession?.messages ?? [];
  const isStreaming = Boolean(currentSession?.isStreaming || streamingMessage);

  const handleScroll = () => {
    const el = containerRef.current;
    if (!el) return;
    const distanceFromBottom = el.scrollHeight - el.scrollTop - el.clientHeight;
    setAutoScroll(distanceFromBottom < 80);
  };

  const scrollToBottom = () => {
    setAutoScroll(true);
    bottomRef.current?.scrollIntoView({ behavior: "smooth" });
  };

  useEffect(() => {
    if (autoScroll) {
      bottomRef.current?.scrollIntoView({ behavior: "smooth" });
    }
  }, [
    autoScroll,
    messages.length,
    streamingMessage?.content,
    streamingMessage?.reasoning,
    streamingMessage?.toolCalls?.length,
    streamingMessage?.taskProgress?.focus,
    streamingMessage?.taskProgress?.steps.length,
    streamingMessage?.routeDecision?.route,
  ]);

  const handleAutoDiscover = async () => {
    setDiscovering(true);
    setDiscoverHint(null);
    const connected = await autoDiscoverAndConnect();
    setDiscovering(false);
    if (!connected) {
      setDiscoverHint(
        tr(
          lang,
          "稼働中サーバー未検出 (1235/8080/1234/11434) — Server タブから起動できます",
          "No active server detected (1235/8080/1234/11434) — start one from the Server tab",
        ),
      );
    }
  };

  if (!currentSession) {
    return (
      <div className="flex flex-1 items-center justify-center text-sm text-zinc-500">
        Initializing...
      </div>
    );
  }

  // Linear / Raycast / Ollama 準拠の静かで余計な装飾のない空状態
  if (messages.length === 0 && !streamingMessage) {
    const presets = config?.promptPresets ?? [];
    const isServerStarting = serverStatus.phase === "starting";
    const hasConfiguredServer = Boolean(
      config?.server.binaryPath.trim() && config?.server.modelPath.trim(),
    );
    const showOfflineBanner =
      !isServerStarting && connectionStatus === "error" && !bannerDismissed;

    return (
      <div className="flex flex-1 flex-col items-center justify-center px-4 pb-16">
        <div className="mb-5 flex w-full max-w-[740px] flex-col items-center text-center px-4">
          <div className="mb-3 flex h-10 w-10 items-center justify-center rounded-2xl border border-white/[0.08] bg-white/[0.03] shadow-sm">
            <svg
              className="h-5 w-5"
              viewBox="0 0 24 24"
              fill="none"
              aria-hidden="true"
            >
              <defs>
                <linearGradient id="ark-hero-star" x1="0" y1="0" x2="24" y2="24" gradientUnits="userSpaceOnUse">
                  <stop offset="0%" stopColor="#60a5fa" />
                  <stop offset="48%" stopColor="#a78bfa" />
                  <stop offset="100%" stopColor="#34d399" />
                </linearGradient>
              </defs>
              <path
                d="M12 2L14.4 9.6L22 12L14.4 14.4L12 22L9.6 14.4L2 12L9.6 9.6L12 2Z"
                fill="url(#ark-hero-star)"
              />
            </svg>
          </div>
          <h1
            className="text-[22px] font-medium tracking-[-0.025em]"
            style={{ color: "var(--text-primary)" }}
          >
            {tr(lang, "何をお手伝いしましょうか？", "What can I help you with?")}
          </h1>
          <div
            className="mt-1.5 flex items-center gap-2 font-mono text-[11px]"
            style={{ color: "var(--text-muted)" }}
          >
            <span>{currentSession.model || config?.defaultModel || "Noah's Ark"}</span>
            <span>·</span>
            <span>
              {isServerStarting
                ? tr(lang, "ローカルサーバー起動中...", "Starting local server...")
                : connectionStatus === "connected"
                  ? config?.apiUrl
                  : tr(lang, "未接続", "Disconnected")}
            </span>
          </div>
        </div>

        {/* 3-Tier 自動起動中の静かな 1 行ステータス */}
        {isServerStarting && (
          <div className="mb-2.5 w-full max-w-[740px] px-4">
            <div
              className="flex items-center justify-between gap-2 rounded-lg border px-3 py-2 text-xs"
              style={{
                backgroundColor: "var(--bg-surface)",
                borderColor: "var(--border-subtle)",
                color: "var(--text-secondary)",
              }}
            >
              <span className="truncate">
                {tr(
                  lang,
                  `ローカルサーバー（主力モデル${config?.server.launchRouter ? " + 126M ルーター" : ""}）を起動しています...`,
                  `Starting local server (Main${config?.server.launchRouter ? " + 126M Router" : ""})...`,
                )}
              </span>
              <span
                className="shrink-0 font-mono text-[11px]"
                style={{ color: "var(--text-muted)" }}
              >
                {serverStatus.url ?? config?.apiUrl}
              </span>
            </div>
          </div>
        )}

        {/* 未接続時のみ表示する 1 行の静かな再接続バー */}
        {showOfflineBanner && (
          <div className="mb-2.5 w-full max-w-[740px] px-4">
            <div
              className="flex flex-wrap items-center justify-between gap-2 rounded-lg border px-3 py-2 text-xs"
              style={{
                backgroundColor: "var(--bg-surface)",
                borderColor: "var(--border-subtle)",
                color: "var(--text-secondary)",
              }}
            >
              <span className="truncate">
                {discoverHint ??
                  (discoveredServers.length > 0
                    ? `${discoveredServers[0].label} (${discoveredServers[0].apiUrl})`
                    : tr(
                        lang,
                        `接続先に応答がありません (${config?.apiUrl ?? "127.0.0.1:8080"})`,
                        `No response from endpoint (${config?.apiUrl ?? "127.0.0.1:8080"})`,
                      ))}
              </span>
              <div className="flex shrink-0 items-center gap-1.5">
                {discoveredServers.length > 0 ? (
                  <button
                    type="button"
                    onClick={() => {
                      const srv = discoveredServers[0];
                      void (async () => {
                        await setApiUrl(srv.apiUrl);
                        if (srv.models[0]) await setModel(srv.models[0]);
                      })();
                    }}
                    className="flex items-center gap-1 rounded-md px-2.5 py-1 text-[11px] font-medium transition-opacity duration-75 hover:opacity-90"
                    style={{
                      backgroundColor: "var(--accent)",
                      color: "var(--accent-fg)",
                    }}
                  >
                    <Radar className="h-3 w-3" />
                    {tr(lang, "接続", "Connect")}
                  </button>
                ) : hasConfiguredServer ? (
                  <button
                    type="button"
                    onClick={() => void startLocalServer()}
                    className="flex items-center gap-1 rounded-md px-2.5 py-1 text-[11px] font-medium transition-opacity duration-75 hover:opacity-90"
                    style={{
                      backgroundColor: "var(--accent)",
                      color: "var(--accent-fg)",
                    }}
                  >
                    <Cpu className="h-3 w-3" />
                    {tr(lang, "サーバー起動", "Start Server")}
                  </button>
                ) : threeTierPreset ? (
                  <button
                    type="button"
                    onClick={() => void applyThreeTierPresetAndStart()}
                    className="flex items-center gap-1 rounded-md px-2.5 py-1 text-[11px] font-medium transition-opacity duration-75 hover:opacity-90"
                    style={{
                      backgroundColor: "var(--accent)",
                      color: "var(--accent-fg)",
                    }}
                  >
                    <Cpu className="h-3 w-3" />
                    {tr(lang, "3-Tier 自動起動を有効化", "Enable 3-Tier Auto-Start")}
                  </button>
                ) : (
                  <button
                    type="button"
                    onClick={() => void handleAutoDiscover()}
                    disabled={discovering}
                    className="flex items-center gap-1 rounded-md px-2.5 py-1 text-[11px] font-medium transition-opacity duration-75 hover:opacity-90 disabled:opacity-50"
                    style={{
                      backgroundColor: "var(--accent)",
                      color: "var(--accent-fg)",
                    }}
                  >
                    <Radar className="h-3 w-3" />
                    {discovering
                      ? tr(lang, "検出中...", "Scanning...")
                      : tr(lang, "自動検出", "Auto-Discover")}
                  </button>
                )}
                <button
                  type="button"
                  onClick={() => void openRightDrawerTab("server")}
                  className="flex items-center gap-1 rounded-md border px-2 py-1 text-[11px] transition-colors duration-75 hover:bg-white/[0.04]"
                  style={{
                    borderColor: "var(--border-subtle)",
                    color: "var(--text-secondary)",
                  }}
                >
                  <Cpu className="h-3 w-3" />
                  Server
                </button>
                <button
                  type="button"
                  onClick={() => setBannerDismissed(true)}
                  className="rounded p-0.5 opacity-60 transition-opacity duration-75 hover:opacity-100"
                  aria-label={tr(lang, "閉じる", "Close")}
                >
                  <X className="h-3.5 w-3.5" />
                </button>
              </div>
            </div>
            {shouldShowFirstRunSetup({
              connectionStatus,
              isServerStarting,
              bannerDismissed,
              hasConfiguredServer,
              hasDiscoveredServer: discoveredServers.length > 0,
              hasThreeTierPreset: Boolean(threeTierPreset),
              hasMessages: false,
            }) &&
              onOpenSettings && (
                <div
                  className="mt-2 flex flex-wrap items-center justify-between gap-2 rounded-lg border px-3 py-2 text-[11.5px]"
                  style={{
                    backgroundColor: "var(--bg-surface)",
                    borderColor: "var(--border-subtle)",
                    color: "var(--text-secondary)",
                  }}
                >
                  <span>
                    {tr(
                      lang,
                      "初回セットアップ：ローカル推論の 1 クリック導入、またはクラウド API 接続を選択できます",
                      "Quick Setup: Install local llama-server + model in 1 click, or connect a Cloud API",
                    )}
                  </span>
                  <div className="flex flex-wrap items-center gap-1.5">
                    <button
                      type="button"
                      onClick={() => onOpenSettings("runtime")}
                      className="inline-flex items-center gap-1 rounded-md border px-2.5 py-1 text-[11px] font-medium transition-colors duration-75 hover:bg-black/[0.04] dark:hover:bg-white/[0.06]"
                      style={{
                        borderColor: "var(--border-strong)",
                        color: "var(--text-primary)",
                      }}
                    >
                      <Download className="h-3 w-3" />
                      {tr(lang, "ランタイム＆モデル導入", "Install Runtime & Model")}
                    </button>
                    <button
                      type="button"
                      onClick={() => onOpenSettings("connection")}
                      className="inline-flex items-center gap-1 rounded-md border px-2.5 py-1 text-[11px] font-medium transition-colors duration-75 hover:bg-black/[0.04] dark:hover:bg-white/[0.06]"
                      style={{
                        borderColor: "var(--border-subtle)",
                        color: "var(--text-secondary)",
                      }}
                    >
                      <Cloud className="h-3 w-3" />
                      {tr(lang, "クラウド API 接続", "Connect Cloud API")}
                    </button>
                  </div>
                </div>
              )}
          </div>
        )}

        <InputBar centered />

        {presets.length > 0 && (
          <div className="mt-3 flex w-full max-w-[740px] flex-wrap items-center justify-center gap-1.5 px-4">
            {presets.map((preset) => {
              const active = config?.systemPrompt === preset.content;
              return (
                <button
                  key={preset.id}
                  type="button"
                  onClick={() => void setSystemPrompt(preset.content)}
                  className="rounded-full border px-3 py-1 text-[11.5px] transition-colors duration-100 hover:bg-black/[0.04] dark:hover:bg-white/[0.06]"
                  style={{
                    backgroundColor: active
                      ? "var(--nav-active-bg)"
                      : "transparent",
                    borderColor: active
                      ? "var(--border-strong)"
                      : "var(--border-subtle)",
                    color: active
                      ? "var(--text-primary)"
                      : "var(--text-secondary)",
                    fontWeight: active ? 500 : 400,
                  }}
                >
                  {preset.name}
                </button>
              );
            })}
          </div>
        )}
      </div>
    );
  }

  return (
    <div className="relative flex flex-1 flex-col overflow-hidden">
      <div
        ref={containerRef}
        onScroll={handleScroll}
        className={`flex-1 overflow-y-auto px-4 py-7 ${fontSizeClass}`}
      >
        <div className="mx-auto flex max-w-[740px] flex-col gap-7">
          {messages.map((msg, idx) => {
            const isLastAssistant =
              !isStreaming &&
              msg.role === "assistant" &&
              idx === messages.length - 1;
            return (
              <MessageBubble
                key={msg.id}
                message={msg}
                isLight={isLight}
                permissionLevel={config?.permissionLevel ?? "off"}
                canRegenerate={isLastAssistant}
                onRegenerate={
                  isLastAssistant
                    ? () => void regenerateLastResponse()
                    : undefined
                }
                onEditResend={
                  !isStreaming && msg.role === "user"
                    ? (id, content) => void editMessageAndResend(id, content)
                    : undefined
                }
                onDelete={
                  !isStreaming ? (id) => void deleteMessage(id) : undefined
                }
                onFork={
                  !isStreaming
                    ? (id) => void forkSessionFromMessage(id)
                    : undefined
                }
                onSwitchBranch={
                  !isStreaming ? (id) => void switchBranch(id) : undefined
                }
                onSendCommandOutput={
                  !isStreaming
                    ? (out) => void sendMessage(out)
                    : undefined
                }
              />
            );
          })}
          {streamingMessage && (
            <MessageBubble
              message={streamingMessage}
              isLight={isLight}
              isStreaming
            />
          )}
          <div ref={bottomRef} />
        </div>
      </div>

      {!autoScroll && (
        <button
          type="button"
          onClick={scrollToBottom}
          className={`absolute bottom-32 right-6 flex items-center gap-1 rounded-full border px-3 py-1.5 text-xs shadow-md transition-colors duration-100 ${
            isLight
              ? "border-black/10 bg-white text-zinc-700 hover:bg-zinc-100"
              : "border-white/[0.1] bg-[#16171a] text-zinc-200 hover:bg-[#1f2025]"
          }`}
        >
          <ArrowDown className="h-3.5 w-3.5" />
          {tr(lang, "最新へ", "Latest")}
        </button>
      )}

      {pendingCommandApproval && (
        <div className="mx-auto mb-2 w-full max-w-[780px] px-4">
          <div
            className="rounded-lg border px-3.5 py-2.5 text-xs"
            style={{
              backgroundColor: "var(--bg-surface)",
              borderColor:
                pendingCommandApproval.risk === "high_risk"
                  ? "rgba(239, 68, 68, 0.45)"
                  : "rgba(245, 158, 11, 0.4)",
            }}
          >
            <div className="mb-1.5 flex items-center justify-between gap-2">
              <div className="flex items-center gap-1.5 font-medium">
                {pendingCommandApproval.risk === "high_risk" ? (
                  <ShieldAlert className="h-3.5 w-3.5 text-red-400" />
                ) : (
                  <Terminal className="h-3.5 w-3.5 text-amber-400" />
                )}
                <span style={{ color: "var(--text-primary)" }}>
                  {pendingCommandApproval.risk === "high_risk"
                    ? tr(
                        lang,
                        "高リスクコマンドの実行確認",
                        "High-risk command approval required",
                      )
                    : tr(
                        lang,
                        "エージェントからのコマンド実行確認",
                        "Agent command approval required",
                      )}
                </span>
              </div>
              {pendingCommandApproval.cwd && (
                <span
                  className="max-w-[260px] truncate font-mono text-[10px]"
                  style={{ color: "var(--text-muted)" }}
                  title={pendingCommandApproval.cwd}
                >
                  {pendingCommandApproval.cwd}
                </span>
              )}
            </div>
            <pre
              className="mb-2.5 max-h-28 overflow-auto whitespace-pre-wrap break-all rounded-md border px-2.5 py-1.5 font-mono text-[11px]"
              style={{
                backgroundColor: "var(--bg-base)",
                borderColor: "var(--border-subtle)",
                color: "var(--text-primary)",
              }}
            >
              {pendingCommandApproval.command}
            </pre>
            <div className="flex items-center justify-end gap-2">
              <button
                type="button"
                onClick={() => void respondCommandApproval(false)}
                className="flex items-center gap-1 rounded-md border px-2.5 py-1 text-[11px] font-medium transition-colors duration-75"
                style={{
                  borderColor: "var(--border-subtle)",
                  color: "var(--text-secondary)",
                }}
              >
                <X className="h-3 w-3" />
                {tr(lang, "拒否", "Deny")}
              </button>
              <button
                type="button"
                onClick={() => void respondCommandApproval(true)}
                className="flex items-center gap-1 rounded-md px-2.5 py-1 text-[11px] font-medium transition-opacity duration-75 hover:opacity-90"
                style={{
                  backgroundColor:
                    pendingCommandApproval.risk === "high_risk"
                      ? "#dc2626"
                      : "var(--accent)",
                  color:
                    pendingCommandApproval.risk === "high_risk"
                      ? "#ffffff"
                      : "var(--accent-fg)",
                }}
              >
                <Check className="h-3 w-3" />
                {tr(lang, "許可して実行", "Allow & Run")}
              </button>
            </div>
          </div>
        </div>
      )}

      <InputBar />
    </div>
  );
}
