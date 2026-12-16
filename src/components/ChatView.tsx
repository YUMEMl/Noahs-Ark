import {
  ArrowDown,
  AlertCircle,
  Check,
  ChevronDown,
  ChevronUp,
  Cloud,
  Cpu,
  Download,
  Radar,
  RotateCcw,
  Search,
  ShieldAlert,
  Terminal,
  X,
} from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { formatCommandForApproval } from "../lib/commandDisplay";
import { resolveLanguage, tr } from "../lib/i18n";
import {
  isPromptPresetActive,
  localizePromptPreset,
} from "../lib/presetLocalization";
import { shouldShowFirstRunSetup } from "../lib/providerPresets";
import type { SettingsTab } from "../lib/settingsNav";
import { pickWelcomeMessage } from "../lib/welcomeMessages";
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
  const enableVisionAndRetry = useChatStore((s) => s.enableVisionAndRetry);
  const ggufModels = useChatStore((s) => s.ggufModels);
  const applyThreeTierPresetAndStart = useChatStore(
    (s) => s.applyThreeTierPresetAndStart,
  );
  const pendingCommandApproval = useChatStore((s) => s.pendingCommandApproval);
  const respondCommandApproval = useChatStore((s) => s.respondCommandApproval);
  const lastError = useChatStore((s) => s.lastError);
  const clearError = useChatStore((s) => s.clearError);

  const containerRef = useRef<HTMLDivElement | null>(null);
  const bottomRef = useRef<HTMLDivElement | null>(null);
  const searchInputRef = useRef<HTMLInputElement | null>(null);
  const [autoScroll, setAutoScroll] = useState(true);
  const [bannerDismissed, setBannerDismissed] = useState(false);
  const [discovering, setDiscovering] = useState(false);
  const [discoverHint, setDiscoverHint] = useState<string | null>(null);
  const [chatSearchOpen, setChatSearchOpen] = useState(false);
  const [chatSearchQuery, setChatSearchQuery] = useState("");
  const [chatSearchIdx, setChatSearchIdx] = useState(0);
  const [enablingVision, setEnablingVision] = useState(false);

  const isLight = config?.ui.theme === "light";
  const lang = resolveLanguage(config?.ui.language);
  const fontSizeClass =
    config?.ui.fontSize === "sm"
      ? "text-[13px]"
      : config?.ui.fontSize === "lg"
        ? "text-base"
        : "text-sm";

  const messages = currentSession?.messages ?? [];
  const normalizedChatQuery = chatSearchQuery.trim().toLowerCase();
  const matchingMessageIds = useMemo(() => {
    if (!chatSearchOpen || !normalizedChatQuery) return [];
    return messages
      .filter((m) => {
        if (m.content.toLowerCase().includes(normalizedChatQuery)) return true;
        if ((m.reasoning ?? "").toLowerCase().includes(normalizedChatQuery)) {
          return true;
        }
        if (
          (m.toolCalls ?? []).some(
            (tc) =>
              tc.name.toLowerCase().includes(normalizedChatQuery) ||
              tc.arguments.toLowerCase().includes(normalizedChatQuery) ||
              tc.result.toLowerCase().includes(normalizedChatQuery),
          )
        ) {
          return true;
        }
        return false;
      })
      .map((m) => m.id);
  }, [chatSearchOpen, messages, normalizedChatQuery]);
  const safeSearchIdx =
    matchingMessageIds.length > 0
      ? Math.min(chatSearchIdx, matchingMessageIds.length - 1)
      : 0;
  const activeMatchedMsgId = matchingMessageIds[safeSearchIdx] ?? null;

  useEffect(() => {
    setChatSearchIdx(0);
    if (messages.length === 0) {
      setChatSearchOpen(false);
    }
  }, [currentSession?.id, messages.length]);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (
        (e.ctrlKey || e.metaKey) &&
        !e.shiftKey &&
        !e.altKey &&
        e.key.toLowerCase() === "f"
      ) {
        if (messages.length === 0) return;
        e.preventDefault();
        setChatSearchOpen(true);
        window.requestAnimationFrame(() => {
          searchInputRef.current?.focus();
          searchInputRef.current?.select();
        });
      } else if (e.key === "Escape" && chatSearchOpen) {
        setChatSearchOpen(false);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [chatSearchOpen, messages.length]);

  useEffect(() => {
    if (!chatSearchOpen || !activeMatchedMsgId) return;
    const container = containerRef.current;
    if (!container) return;
    const target = Array.from(
      container.querySelectorAll<HTMLElement>("[data-chat-msg-id]"),
    ).find((el) => el.dataset.chatMsgId === activeMatchedMsgId);
    if (target) {
      setAutoScroll(false);
      target.scrollIntoView({ behavior: "smooth", block: "center" });
    }
  }, [activeMatchedMsgId, chatSearchOpen]);
  const lastUserMessage = [...messages].reverse().find((message) => message.role === "user");
  const showConversationError = Boolean(lastError && messages.length > 0);
  const isVisionDisabledError = Boolean(
    lastError && /mmproj|image input is not supported/i.test(lastError),
  );
  const hasDetectedMmproj = Boolean(
    config?.server.mmprojPath?.trim() ||
      threeTierPreset?.mmprojPath?.trim() ||
      ggufModels.some((g) => g.name.toLowerCase().includes("mmproj")),
  );
  const isStreaming = Boolean(currentSession?.isStreaming || streamingMessage);
  const hasConfiguredLocalServer = Boolean(
    config?.server.binaryPath.trim() && config?.server.modelPath.trim(),
  );
  const isLocalEndpoint = /^(https?:\/\/)?(localhost|127\.0\.0\.1|\[::1\])(?::|\/|$)/i.test(
    config?.apiUrl ?? "",
  );
  const isServerStarting = serverStatus.phase === "starting";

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

  const handleRegenerate = useCallback(() => {
    void regenerateLastResponse();
  }, [regenerateLastResponse]);
  const handleEditResend = useCallback(
    (id: string, content: string) => {
      void editMessageAndResend(id, content);
    },
    [editMessageAndResend],
  );
  const handleDeleteMessage = useCallback(
    (id: string) => {
      void deleteMessage(id);
    },
    [deleteMessage],
  );
  const handleForkMessage = useCallback(
    (id: string) => {
      void forkSessionFromMessage(id);
    },
    [forkSessionFromMessage],
  );
  const handleSwitchBranch = useCallback(
    (id: string) => {
      void switchBranch(id);
    },
    [switchBranch],
  );
  const handleSendCommandOutput = useCallback(
    (out: string) => {
      void sendMessage(out);
    },
    [sendMessage],
  );

  useEffect(() => {
    if (!autoScroll) return;
    if (isStreaming) {
      if (typeof window === "undefined") return;
      const rafId = window.requestAnimationFrame(() => {
        const el = containerRef.current;
        if (el) {
          el.scrollTop = el.scrollHeight;
        }
      });
      return () => window.cancelAnimationFrame(rafId);
    }
    bottomRef.current?.scrollIntoView({ behavior: "smooth" });
  }, [
    autoScroll,
    isStreaming,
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
    const detectedModelAlias =
      threeTierPreset?.modelAlias?.trim() ||
      tr(lang, "モデル名未設定", "unnamed model");
    const detectedModelMatch = detectedModelAlias.match(
      /(?:^|[-_\s])(\d+(?:\.\d+)?B)(?:-A(\d+(?:\.\d+)?B))?(?:[-_\s]|$)/i,
    );
    const detectedModelSize = detectedModelMatch?.[1]?.toUpperCase();
    const detectedActiveSize = detectedModelMatch?.[2]?.toUpperCase();
    const detectedLargeModel =
      detectedModelSize != null && Number.parseFloat(detectedModelSize) >= 20;
    const showOfflineBanner =
      !isServerStarting && connectionStatus === "error" && !bannerDismissed;

    return (
      <div className="chat-empty-state flex flex-1 flex-col items-center justify-center pb-20">
        {/* Ollama / ChatGPT calm typographic hero */}
        <div className="mb-8 flex w-full max-w-[768px] flex-col items-center px-4 text-center">
          <h1
            className="select-none text-[28px] font-semibold tracking-[-0.03em] sm:text-[32px]"
            style={{ color: "var(--text-primary)" }}
          >
            {pickWelcomeMessage(currentSession.id, lang)}
          </h1>
          {isServerStarting && (
            <p
              className="mt-2 text-xs"
              style={{ color: "var(--text-muted)" }}
            >
              {tr(lang, "ローカルサーバー起動中...", "Starting local server...")}
            </p>
          )}
        </div>

        {/* 3-Tier 自動起動中の静かな 1 行ステータス */}
        {isServerStarting && (
          <div className="mb-3 w-full max-w-[768px] px-4">
            <div
              className="flex items-center justify-between gap-2 rounded-2xl border px-4 py-2.5 text-xs"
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
          <div className="mb-3 w-full max-w-[768px] px-4">
            <div
              className="flex flex-wrap items-center justify-between gap-2 rounded-2xl border px-4 py-2.5 text-xs"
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
                    {detectedModelSize
                      ? tr(
                          lang,
                          `検出した ${detectedModelSize} モデルを設定して起動`,
                          `Configure and start detected ${detectedModelSize} model`,
                        )
                      : tr(
                          lang,
                          "検出したモデルを設定して起動",
                          "Configure and start detected model",
                        )}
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
                  {tr(lang, "サーバー設定", "Server settings")}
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
            {threeTierPreset && !hasConfiguredServer && (
              <div
                className="mt-2 rounded-xl border px-3 py-2 text-[11px] leading-relaxed"
                style={{
                  backgroundColor: "var(--bg-surface)",
                  borderColor: "var(--border-subtle)",
                  color: "var(--text-secondary)",
                }}
              >
                <>
                  <span>
                    {tr(
                      lang,
                      `このPCで llama-server と「${detectedModelAlias}」を検出しました。`,
                      `Found llama-server and “${detectedModelAlias}” on this PC.`,
                    )}
                  </span>
                  {detectedModelSize && (
                    <span className="ml-2 inline-flex items-center rounded-md border px-1.5 py-0.5 font-mono text-[10px] font-semibold">
                      {detectedModelSize}
                      {detectedActiveSize && (
                        <>
                          {" · "}
                          {tr(lang, "有効", "active")} {detectedActiveSize}
                        </>
                      )}
                    </span>
                  )}
                  <span className="ml-1">
                    {tr(
                      lang,
                      "上のボタンで設定を適用して起動できます。",
                      "Use the button above to apply the setup and start it.",
                    )}
                  </span>
                  {detectedLargeModel && (
                    <p
                      className="mt-1"
                      style={{ color: "var(--text-primary)" }}
                    >
                      {tr(
                        lang,
                        `大規模${detectedActiveSize ? " MoE" : ""}モデルです。${detectedActiveSize ? `1トークンの推論で動く規模は約${detectedActiveSize}ですが、VRAMには総重み ${detectedModelSize} 分が必要です。` : `総重み ${detectedModelSize} 分のVRAMが必要です。`} 9B級より動作が遅くなる場合があります。`,
                        `This is a large${detectedActiveSize ? " MoE" : ""} model. ${detectedActiveSize ? `About ${detectedActiveSize} are active per token, but VRAM still needs to hold all ${detectedModelSize} of weights.` : `VRAM needs to hold all ${detectedModelSize} of weights.`} It may run slower than a 9B model.`,
                      )}
                    </p>
                  )}
                </>
              </div>
            )}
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
          <div className="mt-5 flex w-full max-w-[768px] flex-wrap items-center justify-center gap-2 px-4">
            {presets.map((rawPreset) => {
              const preset = localizePromptPreset(rawPreset, lang);
              const active = isPromptPresetActive(config?.systemPrompt, rawPreset);
              return (
                <button
                  key={preset.id}
                  type="button"
                  onClick={() => void setSystemPrompt(preset.content)}
                  className="prompt-chip px-3.5 py-1.5 text-[12px] transition-colors duration-100"
                  style={
                    active
                      ? {
                          backgroundColor: "var(--nav-active-bg)",
                          borderColor: "var(--accent-border)",
                          color: "var(--text-primary)",
                          fontWeight: 500,
                        }
                      : undefined
                  }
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
      {chatSearchOpen && (
        <div
          className="animate-popover-in absolute right-4 top-3 z-30 flex items-center gap-1.5 rounded-xl border px-2.5 py-1.5 shadow-lg sm:right-6"
          style={{
            backgroundColor: "var(--bg-elevated)",
            borderColor: "var(--border-strong)",
            color: "var(--text-primary)",
          }}
        >
          <Search
            className="h-3.5 w-3.5 shrink-0"
            style={{ color: "var(--text-muted)" }}
          />
          <input
            ref={searchInputRef}
            type="text"
            value={chatSearchQuery}
            onChange={(e) => {
              setChatSearchQuery(e.target.value);
              setChatSearchIdx(0);
            }}
            onKeyDown={(e) => {
              if (e.key === "Escape") {
                e.preventDefault();
                setChatSearchOpen(false);
              } else if (e.key === "Enter" && matchingMessageIds.length > 0) {
                e.preventDefault();
                setChatSearchIdx((prev) =>
                  e.shiftKey
                    ? (prev - 1 + matchingMessageIds.length) %
                      matchingMessageIds.length
                    : (prev + 1) % matchingMessageIds.length,
                );
              }
            }}
            placeholder={tr(lang, "この会話内を検索...", "Find in conversation...")}
            className="w-40 bg-transparent text-xs outline-none sm:w-52"
            style={{ color: "var(--text-primary)" }}
          />
          <span
            className="min-w-[38px] text-right font-mono text-[10.5px] tabular-nums"
            style={{ color: "var(--text-muted)" }}
          >
            {normalizedChatQuery
              ? `${matchingMessageIds.length > 0 ? safeSearchIdx + 1 : 0}/${matchingMessageIds.length}`
              : "0/0"}
          </span>
          <button
            type="button"
            disabled={matchingMessageIds.length === 0}
            onClick={() =>
              setChatSearchIdx(
                (prev) =>
                  (prev - 1 + matchingMessageIds.length) %
                  matchingMessageIds.length,
              )
            }
            className="rounded p-1 transition hover:bg-black/[0.06] dark:hover:bg-white/[0.08] disabled:opacity-35"
            aria-label={tr(lang, "前の一致へ", "Previous match")}
          >
            <ChevronUp className="h-3.5 w-3.5" />
          </button>
          <button
            type="button"
            disabled={matchingMessageIds.length === 0}
            onClick={() =>
              setChatSearchIdx((prev) => (prev + 1) % matchingMessageIds.length)
            }
            className="rounded p-1 transition hover:bg-black/[0.06] dark:hover:bg-white/[0.08] disabled:opacity-35"
            aria-label={tr(lang, "次の一致へ", "Next match")}
          >
            <ChevronDown className="h-3.5 w-3.5" />
          </button>
          <button
            type="button"
            onClick={() => setChatSearchOpen(false)}
            className="rounded p-1 transition hover:bg-black/[0.06] dark:hover:bg-white/[0.08]"
            aria-label={tr(lang, "検索を閉じる", "Close search")}
          >
            <X className="h-3.5 w-3.5" />
          </button>
        </div>
      )}
      <div
        ref={containerRef}
        onScroll={handleScroll}
        className={`flex-1 overflow-y-auto px-4 py-8 sm:px-6 ${fontSizeClass}`}
      >
        <div className="chat-reading-column mx-auto flex flex-col gap-8">
          {messages.map((msg, idx) => {
            const isLastAssistant =
              !isStreaming &&
              msg.role === "assistant" &&
              idx === messages.length - 1;
            const isSearchMatch =
              chatSearchOpen &&
              normalizedChatQuery.length > 0 &&
              matchingMessageIds.includes(msg.id);
            const isActiveSearchMatch =
              isSearchMatch && activeMatchedMsgId === msg.id;
            return (
              <div
                key={msg.id}
                data-chat-msg-id={msg.id}
                className={
                  isActiveSearchMatch
                    ? "rounded-2xl ring-2 ring-[var(--accent)] ring-offset-4 ring-offset-[var(--bg-app)] transition-shadow"
                    : isSearchMatch
                      ? "rounded-2xl ring-1 ring-[var(--border-strong)] ring-offset-2 ring-offset-[var(--bg-app)] transition-shadow"
                      : undefined
                }
              >
                <MessageBubble
                  message={msg}
                  isLight={isLight}
                  permissionLevel={config?.permissionLevel ?? "off"}
                  canRegenerate={isLastAssistant}
                  onRegenerate={isLastAssistant ? handleRegenerate : undefined}
                  onEditResend={
                    !isStreaming && msg.role === "user"
                      ? handleEditResend
                      : undefined
                  }
                  onDelete={!isStreaming ? handleDeleteMessage : undefined}
                  onFork={!isStreaming ? handleForkMessage : undefined}
                  onSwitchBranch={!isStreaming ? handleSwitchBranch : undefined}
                  onSendCommandOutput={
                    !isStreaming ? handleSendCommandOutput : undefined
                  }
                />
              </div>
            );
          })}
          {showConversationError && lastError && (
            <section
              role="alert"
              className="mx-auto -mt-4 flex w-full max-w-[768px] flex-col gap-3 rounded-2xl border px-4 py-3 sm:flex-row sm:items-center sm:justify-between"
              style={{
                backgroundColor: "var(--status-error-soft)",
                borderColor: "var(--status-error-border)",
                color: "var(--text-primary)",
              }}
            >
              <div className="flex min-w-0 items-start gap-2.5">
                <AlertCircle className="mt-0.5 h-4 w-4 shrink-0" style={{ color: "var(--status-error)" }} />
                <div className="min-w-0">
                  <p className="text-[13px] font-medium">
                    {isVisionDisabledError
                      ? tr(
                          lang,
                          "画像認識（Vision / mmproj）が有効になっていません",
                          "Vision (mmproj) is not enabled on the active server",
                        )
                      : tr(
                          lang,
                          "回答を生成できませんでした",
                          "Could not generate a response",
                        )}
                  </p>
                  <p className="mt-1 break-words text-xs leading-relaxed" style={{ color: "var(--text-secondary)" }}>
                    {isVisionDisabledError
                      ? serverStatus.mainExternal
                        ? tr(
                            lang,
                            "外部で起動された llama-server に --mmproj が指定されていません。外部プロセスを停止してアプリ内から起動するか、-WithVision 付きで再起動してください。",
                            "The externally launched llama-server was started without --mmproj. Stop the external process and start from Noah's Ark, or pass -WithVision / --mmproj.",
                          )
                        : tr(
                            lang,
                            "現在のサーバーはテキスト専用モードで起動しています。Vision (mmproj) を有効化して再起動すると画像・スクショを解析できます（質問と画像は保存されています）。",
                            "The active local server was started in text-only mode. Enable Vision (mmproj) and restart to analyze images (your message and image are saved).",
                          )
                      : tr(
                          lang,
                          "モデルサーバーへの接続を確認してください。質問は保存されています。",
                          "Check the model server connection. Your message is saved.",
                        )}
                  </p>
                  <details className="mt-1.5 text-[11px]" style={{ color: "var(--text-muted)" }}>
                    <summary className="w-fit cursor-pointer select-none">
                      {tr(lang, "エラーの詳細", "Error details")}
                    </summary>
                    <p className="mt-1 break-all font-mono">{lastError}</p>
                  </details>
                </div>
              </div>
              <div className="flex shrink-0 flex-wrap items-center gap-2 pl-6 sm:pl-0">
                {isVisionDisabledError &&
                  isLocalEndpoint &&
                  !serverStatus.mainExternal &&
                  hasDetectedMmproj && (
                    <button
                      type="button"
                      disabled={enablingVision || isServerStarting}
                      onClick={() => {
                        setEnablingVision(true);
                        void enableVisionAndRetry().finally(() =>
                          setEnablingVision(false),
                        );
                      }}
                      className="inline-flex h-8 items-center gap-1.5 rounded-full px-3 text-xs font-medium transition-opacity hover:opacity-85 disabled:cursor-wait disabled:opacity-60"
                      style={{
                        backgroundColor: "var(--accent)",
                        color: "var(--accent-fg)",
                      }}
                    >
                      <Cpu className="h-3.5 w-3.5" />
                      {enablingVision || isServerStarting
                        ? tr(lang, "Vision 起動中…", "Starting Vision…")
                        : tr(
                            lang,
                            "Vision を有効化して再試行",
                            "Enable Vision & Retry",
                          )}
                    </button>
                  )}
                {isVisionDisabledError &&
                  isLocalEndpoint &&
                  !hasDetectedMmproj &&
                  onOpenSettings && (
                    <button
                      type="button"
                      onClick={() => onOpenSettings("runtime")}
                      className="inline-flex h-8 items-center gap-1.5 rounded-full px-3 text-xs font-medium transition-opacity hover:opacity-85"
                      style={{
                        backgroundColor: "var(--accent)",
                        color: "var(--accent-fg)",
                      }}
                    >
                      <Download className="h-3.5 w-3.5" />
                      {tr(
                        lang,
                        "Vision mmproj を導入",
                        "Install Vision mmproj",
                      )}
                    </button>
                  )}
                {hasConfiguredLocalServer &&
                  isLocalEndpoint &&
                  !serverStatus.running &&
                  !isVisionDisabledError && (
                    <button
                      type="button"
                      disabled={isServerStarting}
                      onClick={() => void startLocalServer()}
                      className="inline-flex h-8 items-center gap-1.5 rounded-full border px-3 text-xs font-medium transition-colors hover:bg-white/[0.05] disabled:cursor-wait disabled:opacity-60"
                      style={{ borderColor: "var(--border-subtle)", color: "var(--text-secondary)" }}
                    >
                      <Cpu className="h-3.5 w-3.5" />
                      {isServerStarting
                        ? tr(lang, "起動中…", "Starting…")
                        : tr(lang, "サーバー起動", "Start server")}
                    </button>
                  )}
                {lastUserMessage && !isStreaming && !isVisionDisabledError && (
                  <button
                    type="button"
                    onClick={() => void editMessageAndResend(lastUserMessage.id, lastUserMessage.content)}
                    className="inline-flex h-8 items-center gap-1.5 rounded-full px-3 text-xs font-medium transition-opacity hover:opacity-85"
                    style={{ backgroundColor: "var(--accent)", color: "var(--accent-fg)" }}
                  >
                    <RotateCcw className="h-3.5 w-3.5" />
                    {tr(lang, "再試行", "Retry")}
                  </button>
                )}
                {onOpenSettings && (
                  <button
                    type="button"
                    onClick={() => onOpenSettings("connection")}
                    className="h-8 rounded-full border px-3 text-xs font-medium transition-colors hover:bg-white/[0.05]"
                    style={{ borderColor: "var(--border-subtle)", color: "var(--text-secondary)" }}
                  >
                    {tr(lang, "接続設定", "Connection settings")}
                  </button>
                )}
                <button
                  type="button"
                  onClick={clearError}
                  className="rounded-md p-1.5 transition-colors hover:bg-white/[0.06]"
                  aria-label={tr(lang, "エラーを閉じる", "Dismiss error")}
                >
                  <X className="h-3.5 w-3.5" />
                </button>
              </div>
            </section>
          )}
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

      {pendingCommandApproval && (() => {
        const approvalView = formatCommandForApproval(
          pendingCommandApproval.command,
        );
        return (
          <div className="mx-auto mb-2 w-full max-w-[780px] px-4">
            <div
              role="alertdialog"
              aria-live="assertive"
              className="rounded-lg border px-3.5 py-2.5 text-xs"
              style={{
                backgroundColor: "var(--bg-surface)",
                borderColor:
                  pendingCommandApproval.risk === "high_risk"
                    ? "rgba(239, 68, 68, 0.45)"
                    : "rgba(245, 158, 11, 0.4)",
              }}
            >
              <div className="mb-1.5 flex flex-wrap items-center justify-between gap-2">
                <div className="flex flex-wrap items-center gap-1.5 font-medium">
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
                  {approvalView.lineCount > 1 && (
                    <span
                      className="rounded border px-1.5 py-0.5 font-mono text-[10px]"
                      style={{
                        borderColor: "var(--border-subtle)",
                        color: "var(--text-secondary)",
                      }}
                    >
                      {tr(
                        lang,
                        `${approvalView.lineCount} 行`,
                        `${approvalView.lineCount} lines`,
                      )}
                    </span>
                  )}
                  {approvalView.hasHiddenChars && (
                    <span className="rounded bg-rose-500/20 px-1.5 py-0.5 text-[10px] text-rose-400">
                      {tr(
                        lang,
                        "⚠ 制御/不可視文字を可視化",
                        "⚠ Control/invisible chars revealed",
                      )}
                    </span>
                  )}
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
                className="mb-2 max-h-60 overflow-auto whitespace-pre-wrap break-all rounded-md border px-2.5 py-1.5 font-mono text-[11px]"
                style={{
                  backgroundColor: "var(--bg-base)",
                  borderColor: "var(--border-subtle)",
                  color: "var(--text-primary)",
                }}
              >
                {approvalView.display}
              </pre>
              {approvalView.lineCount > 8 && (
                <p
                  className="mb-2 text-[10.5px]"
                  style={{ color: "var(--text-secondary)" }}
                >
                  {tr(
                    lang,
                    "複数行コマンドです。末尾の行まで確認してから許可してください。",
                    "Multi-line command — inspect all lines down to the end before allowing.",
                  )}
                </p>
              )}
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
        );
      })()}

      <InputBar />
    </div>
  );
}
