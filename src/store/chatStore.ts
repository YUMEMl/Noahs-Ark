import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { create } from "zustand";
import { resolveLanguage, tr } from "../lib/i18n";
import {
  areCompanionGgufPathsCompatible,
  notifyTurnCompletedIfBackground,
  shouldAutoCompactBeforeSend,
  withSyncedModelPath,
} from "../lib/settingsUtils";
import { tauriApi } from "../lib/tauri";
import { estimateSessionContextTokens } from "../lib/tokenEstimate";
import type {
  AppConfig,
  ArtifactPayload,
  AutoRouterConfig,
  ChatMessage,
  CommandApprovalRequest,
  CompareSlotConfig,
  CompareStreamEvent,
  ConnectionCheckResult,
  DiscoveredServer,
  EndpointProfile,
  GgufModelEntry,
  GpuTelemetry,
  ImageAttachment,
  MemoryItem,
  MessageMetrics,
  ModelParams,
  PermissionLevel,
  RagConfig,
  RagIndexReport,
  RagSourceHit,
  RagSourceSummary,
  RouterTestResult,
  ServerLaunchConfig,
  ServerStatus,
  Session,
  SessionSummary,
  StreamEvent,
  SystemPromptPreset,
  UiPreferences,
  VramProtectionLevel,
} from "../types/llm";
import { DEFAULT_AUTO_ROUTER_CONFIG } from "../types/llm";

export type ConnectionStatus = "idle" | "connected" | "error";
export type RightDrawerTab = "params" | "rag" | "memory" | "server" | "changes";

export type ToastTone = "success" | "info" | "error";
export interface ToastAction {
  label: string;
  run: () => void;
}
export interface ToastState {
  id: number;
  message: string;
  tone: ToastTone;
  action?: ToastAction;
}

let toastSeq = 0;
export type ChatStoreToast = (
  message: string,
  tone?: ToastTone,
  options?: { action?: ToastAction; durationMs?: number },
) => void;

export interface CompareSlotResult {
  content: string;
  reasoning: string;
  isStreaming: boolean;
  error: string | null;
  metrics: MessageMetrics | null;
}

const emptyCompareSlot = (): CompareSlotResult => ({
  content: "",
  reasoning: "",
  isStreaming: false,
  error: null,
  metrics: null,
});

interface ChatStore {
  config: AppConfig | null;
  models: string[];
  modelsLoading: boolean;
  modelsError: string | null;
  connectionStatus: ConnectionStatus;
  lastLatencyMs: number | null;
  serverCtxSize: number | null;
  serverSupportsVision: boolean | null;
  serverIsSleeping: boolean | null;

  sessions: SessionSummary[];
  archivedSessions: SessionSummary[];
  currentSession: Session | null;
  searchQuery: string;
  searchFilteredByBackend: boolean;

  ragSources: RagSourceSummary[];
  memories: MemoryItem[];
  workspaceFiles: string[];
  activeArtifact: ArtifactPayload | null;
  serverStatus: ServerStatus;
  threeTierPreset: ServerLaunchConfig | null;
  gpuTelemetry: GpuTelemetry | null;
  ggufModels: GgufModelEntry[];
  discoveredServers: DiscoveredServer[];

  compareMode: boolean;
  compareResults: Record<"left" | "right", CompareSlotResult>;
  rightDrawerTab: RightDrawerTab;

  streamingMessages: Record<string, ChatMessage>;
  pendingCommandApproval: CommandApprovalRequest | null;
  compacting: boolean;
  lastError: string | null;
  toast: ToastState | null;
  initialized: boolean;

  denyCommandApproval: () => Promise<void>;
  showToast: ChatStoreToast;
  /** 操作の失敗をエラートーストで知らせる。生成エラー（lastError）とは別の経路。 */
  showError: (summaryJa: string, summaryEn: string, err?: unknown) => void;
  dismissToast: () => void;
  /** リンクを既定のブラウザで開く。開けなかったら（Offline Lock 中など）理由をトーストで出す */
  openExternalLink: (url: string) => Promise<boolean>;

  init: () => Promise<() => void>;
  setCompareMode: (enabled: boolean) => void;
  setActiveArtifact: (artifact: ArtifactPayload | null) => void;
  setRightDrawerTab: (tab: RightDrawerTab) => void;
  openRightDrawerTab: (tab: RightDrawerTab) => Promise<void>;
  autoDiscoverAndConnect: () => Promise<boolean>;
  refreshGpuTelemetry: () => Promise<void>;
  runCompare: (
    prompt: string,
    images: ImageAttachment[],
    slots: CompareSlotConfig[],
  ) => Promise<void>;
  abortCompare: () => Promise<void>;
  handleCompareEvent: (event: CompareStreamEvent) => void;
  setSearchQuery: (query: string) => Promise<void>;
  refreshModels: () => Promise<void>;
  checkConnection: (
    apiUrl?: string,
    apiKey?: string,
  ) => Promise<ConnectionCheckResult>;
  refreshSessions: () => Promise<void>;
  refreshArchivedSessions: () => Promise<void>;
  archiveSession: (sessionId: string, archived: boolean) => Promise<boolean>;

  createSession: () => Promise<void>;
  createTemporarySession: () => Promise<void>;
  importSession: (session: Session) => Promise<boolean>;
  switchSession: (sessionId: string) => Promise<void>;
  switchBranch: (targetMessageId: string) => Promise<void>;
  renameSession: (sessionId: string, title: string) => Promise<boolean>;
  togglePinSession: (sessionId: string) => Promise<void>;
  deleteSession: (sessionId: string) => Promise<boolean>;
  clearCurrentSession: () => Promise<boolean>;
  deleteMessage: (messageId: string) => Promise<boolean>;
  forkSessionFromMessage: (messageId: string) => Promise<void>;

  setApiUrl: (apiUrl: string) => Promise<boolean>;
  setApiKey: (apiKey: string) => Promise<boolean>;
  setModel: (modelName: string) => Promise<boolean>;
  /** `sessionId` targets one chat (Undo); omitted, the open chat is changed. */
  updateParams: (params: ModelParams, sessionId?: string) => Promise<boolean>;
  setSystemPrompt: (systemPrompt: string) => Promise<boolean>;
  updatePromptPresets: (presets: SystemPromptPreset[]) => Promise<boolean>;
  updateParamPresets: (presets: import("../types/llm").ParamPreset[]) => Promise<boolean>;
  updateProfiles: (profiles: EndpointProfile[]) => Promise<boolean>;
  applyProfile: (profile: EndpointProfile) => Promise<boolean>;
  scanGgufModels: (dir?: string) => Promise<GgufModelEntry[]>;
  updateUiPreferences: (ui: UiPreferences) => Promise<boolean>;
  updatePermissionLevel: (level: PermissionLevel) => Promise<boolean>;
  updateAutoReviewConfig: (
    customPrompt: string,
    extraReadonlyPrefixes: string[],
  ) => Promise<boolean>;
  setVramProtection: (level: VramProtectionLevel) => Promise<boolean>;
  setWorkspaceDir: (dir: string) => Promise<boolean>;
  /** フォルダ選択ダイアログを開き、選ばれたら作業フォルダにする（キャンセル時は false） */
  chooseWorkspaceDir: () => Promise<boolean>;
  setAgentMode: (enabled: boolean) => Promise<boolean>;
  setWebSearchEnabled: (enabled: boolean) => Promise<boolean>;
  setOfflineMode: (enabled: boolean) => Promise<boolean>;
  setOfflineAllowLan: (allowed: boolean) => Promise<boolean>;
  setRouterConfig: (router: AutoRouterConfig) => Promise<boolean>;
  testRouterConnection: (
    router?: AutoRouterConfig,
    samplePrompt?: string,
  ) => Promise<RouterTestResult>;
  refreshWorkspaceFiles: () => Promise<void>;
  refreshMemories: () => Promise<void>;
  addMemory: (content: string) => Promise<boolean>;
  deleteMemory: (id: string) => Promise<boolean>;
  clearMemories: () => Promise<boolean>;
  toggleSidebar: () => Promise<void>;
  toggleRightDrawer: () => Promise<void>;

  // RAG
  refreshRagSources: () => Promise<void>;
  updateRagConfig: (rag: RagConfig) => Promise<boolean>;
  ragIndexPath: (path: string) => Promise<RagIndexReport>;
  ragDeleteSource: (docPath: string) => Promise<void>;
  ragClearIndex: () => Promise<void>;
  ragSearch: (query: string, topK?: number) => Promise<RagSourceHit[]>;

  // Local server
  refreshServerStatus: () => Promise<void>;
  updateServerConfig: (server: ServerLaunchConfig) => Promise<boolean>;
  startLocalServer: (cfg?: ServerLaunchConfig) => Promise<ServerStatus>;
  stopLocalServer: () => Promise<ServerStatus>;
  applyThreeTierPresetAndStart: () => Promise<boolean>;
  switchLocalGgufModel: (modelPath: string) => Promise<boolean>;
  enableVisionAndRetry: () => Promise<boolean>;
  handleServerStatus: (status: ServerStatus) => void;
  appendServerLog: (line: string) => void;
  clearServerLogs: () => void;

  // Chat turns
  sendMessage: (content: string, images?: ImageAttachment[]) => Promise<void>;
  editMessageAndResend: (messageId: string, content: string) => Promise<void>;
  regenerateLastResponse: (targetSessionId?: string) => Promise<void>;
  abortCurrentSession: () => Promise<void>;
  compactSession: (keepRecent?: number) => Promise<boolean>;
  revertFileCheckpoint: (checkpointId: string) => Promise<boolean>;
  clearError: () => void;

  handleStreamEvent: (event: StreamEvent) => void;
}

const emptyStreamingMsg = (id: string): ChatMessage => ({
  id,
  parentId: null,
  role: "assistant",
  content: "",
  reasoning: null,
  images: [],
  metrics: null,
  ragSources: [],
  createdAt: new Date().toISOString(),
  siblingIndex: 0,
  siblingCount: 1,
  siblingIds: [id],
});

/**
 * getSession 応答より先に SSE チャンク/完了イベントが届いた場合に、
 * 受信済みトークンを上書きしたり完了済みスピナーを復活させないための安全なマージ
 */
export function mergeStreamingAfterTurnStart(
  currentMap: Record<string, ChatMessage>,
  sessionId: string,
  assistantMessageId: string,
  updatedSession: Session,
): Record<string, ChatMessage> {
  if (!updatedSession.isStreaming) {
    return currentMap;
  }
  const existing = currentMap[sessionId];
  if (existing && existing.id === assistantMessageId) {
    return currentMap;
  }
  return {
    ...currentMap,
    [sessionId]: emptyStreamingMsg(assistantMessageId),
  };
}

export const useChatStore = create<ChatStore>((set, get) => ({
  config: null,
  models: [],
  modelsLoading: false,
  modelsError: null,
  connectionStatus: "idle",
  lastLatencyMs: null,
  serverCtxSize: null,
  serverSupportsVision: null,
  serverIsSleeping: null,

  sessions: [],
  archivedSessions: [],
  currentSession: null,
  searchQuery: "",
  searchFilteredByBackend: false,

  ragSources: [],
  memories: [],
  workspaceFiles: [],
  activeArtifact: null,
  serverStatus: {
    running: false,
    pid: null,
    url: null,
    logs: [],
    phase: "stopped",
    mainExternal: false,
    routerRunning: false,
    routerExternal: false,
    routerPid: null,
    routerUrl: null,
    lastError: null,
  },
  threeTierPreset: null,
  gpuTelemetry: null,
  ggufModels: [],
  discoveredServers: [],

  compareMode: false,
  compareResults: {
    left: emptyCompareSlot(),
    right: emptyCompareSlot(),
  },
  rightDrawerTab: "params",

  streamingMessages: {},
  pendingCommandApproval: null,
  compacting: false,
  lastError: null,
  toast: null,
  initialized: false,

  denyCommandApproval: async () => {
    const req = get().pendingCommandApproval;
    if (!req) return;
    set({ pendingCommandApproval: null });
    try {
      await tauriApi.denyCommandApproval(req.requestId);
    } catch {
      // タイムアウト・中断済みの場合は無視
    }
  },

  showToast: (message, tone = "success", options) => {
    const id = ++toastSeq;
    set({ toast: { id, message, tone, action: options?.action } });
    if (typeof window !== "undefined") {
      const duration =
        options?.durationMs ??
        (tone === "error" ? 8000 : options?.action ? 6000 : 2600);
      window.setTimeout(() => {
        if (get().toast?.id === id) {
          set({ toast: null });
        }
      }, duration);
    }
  },
  openExternalLink: async (url) => {
    try {
      await tauriApi.openExternalUrl(url);
      return true;
    } catch (err) {
      get().showError("リンクを開けませんでした", "Couldn't open the link", err);
      return false;
    }
  },

  showError: (summaryJa, summaryEn, err) => {
    const lang = resolveLanguage(get().config?.ui.language);
    const summary = tr(lang, summaryJa, summaryEn);
    const detail =
      err === undefined ? "" : err instanceof Error ? err.message : String(err);
    get().showToast(detail ? `${summary}: ${detail}` : summary, "error");
  },
  dismissToast: () => set({ toast: null }),

  setCompareMode: (compareMode: boolean) => set({ compareMode }),
  setActiveArtifact: (activeArtifact) => set({ activeArtifact }),
  setRightDrawerTab: (rightDrawerTab) => set({ rightDrawerTab }),
  openRightDrawerTab: async (tab) => {
    set({ rightDrawerTab: tab });
    const cfg = get().config;
    if (cfg && !cfg.ui.rightDrawerOpen) {
      await get().updateUiPreferences({ ...cfg.ui, rightDrawerOpen: true });
    }
  },
  autoDiscoverAndConnect: async () => {
    try {
      const found = await tauriApi.discoverLocalServers();
      set({ discoveredServers: found });
      if (found.length > 0) {
        const first = found[0];
        await get().setApiUrl(first.apiUrl);
        if (first.models[0]) {
          await get().setModel(first.models[0]);
        }
        return true;
      }
      return false;
    } catch {
      return false;
    }
  },

  refreshGpuTelemetry: async () => {
    try {
      const gpuTelemetry = await tauriApi.getGpuTelemetry();
      set({ gpuTelemetry });
    } catch {
      // GPU 未搭載環境は無視
    }
  },

  runCompare: async (prompt, images, slots) => {
    set({
      lastError: null,
      compareResults: {
        left: { ...emptyCompareSlot(), isStreaming: true },
        right: { ...emptyCompareSlot(), isStreaming: true },
      },
    });
    try {
      await tauriApi.runCompare(prompt, images, slots);
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      set({
        lastError: msg,
        compareResults: {
          left: { ...emptyCompareSlot(), error: msg },
          right: { ...emptyCompareSlot(), error: msg },
        },
      });
    }
  },

  abortCompare: async () => {
    try {
      await tauriApi.abortCompare();
    } catch (err) {
      get().showError("比較を停止できませんでした", "Couldn't stop the comparison", err);
    }
  },

  handleCompareEvent: (event: CompareStreamEvent) => {
    set((state) => {
      const current = state.compareResults[event.slot];
      if (!current) return state;
      let next: CompareSlotResult = current;
      if (event.type === "chunk") {
        next = { ...current, content: current.content + event.delta };
      } else if (event.type === "reasoning") {
        next = { ...current, reasoning: current.reasoning + event.delta };
      } else if (event.type === "done") {
        next = { ...current, isStreaming: false, metrics: event.metrics };
      } else if (event.type === "aborted") {
        next = { ...current, isStreaming: false };
      } else if (event.type === "error") {
        next = { ...current, isStreaming: false, error: event.message };
      }
      return {
        compareResults: {
          ...state.compareResults,
          [event.slot]: next,
        },
      };
    });
  },

  setSearchQuery: async (searchQuery: string) => {
    set({ searchQuery, searchFilteredByBackend: false });
    const trimmed = searchQuery.trim();
    try {
      const sessions = trimmed
        ? await tauriApi.searchSessions(trimmed)
        : await tauriApi.listSessions();
      // 連続入力で古い検索結果が新しい入力を上書きしないようガード
      if (get().searchQuery !== searchQuery) return;
      set({ sessions, searchFilteredByBackend: Boolean(trimmed) });
    } catch {
      // クライアント側フォールバックに任せる
    }
  },

  init: async () => {
    const [
      unlistenStream,
      unlistenCompare,
      unlistenLog,
      unlistenServerStatus,
      unlistenCommandApproval,
    ] = await Promise.all([
      tauriApi.onStreamEvent((event) => {
        get().handleStreamEvent(event);
      }),
      tauriApi.onCompareStreamEvent((event) => {
        get().handleCompareEvent(event);
      }),
      tauriApi.onServerLog((line) => {
        get().appendServerLog(line);
      }),
      tauriApi.onServerStatus((status) => {
        get().handleServerStatus(status);
      }),
      tauriApi.onCommandApproval((req) => {
        set({ pendingCommandApproval: req });
      }),
      tauriApi.onCommandApprovalResolved((requestId) => {
        if (get().pendingCommandApproval?.requestId === requestId) {
          set({ pendingCommandApproval: null });
        }
      }),
    ]);

    try {
      const [
        config,
        sessions,
        ragSources,
        serverStatus,
        memories,
        threeTierPreset,
      ] = await Promise.all([
        tauriApi.getConfig(),
        tauriApi.listSessions(),
        tauriApi.ragListSources().catch(() => [] as RagSourceSummary[]),
        tauriApi
          .getServerStatus()
          .catch(
            () =>
              ({
                running: false,
                pid: null,
                url: null,
                logs: [],
                phase: "stopped",
              }) as ServerStatus,
          ),
        tauriApi.listMemories().catch(() => [] as MemoryItem[]),
        tauriApi.detectThreeTierPreset().catch(() => null),
      ]);

      let currentSession: Session | null = null;
      if (sessions.length > 0) {
        currentSession = await tauriApi.getSession(sessions[0].id);
      } else {
        currentSession = await tauriApi.createSession();
      }

      const refreshedSessions = await tauriApi.listSessions();
      set({
        config,
        sessions: refreshedSessions,
        currentSession,
        ragSources,
        memories,
        serverStatus,
        threeTierPreset,
        initialized: true,
      });

      void get().refreshModels();
      void get().refreshGpuTelemetry();
      if (config.workspaceDir) {
        void get().refreshWorkspaceFiles();
      }
    } catch (err) {
      set({
        lastError: err instanceof Error ? err.message : String(err),
        initialized: true,
      });
    }

    return () => {
      unlistenStream();
      unlistenCompare();
      unlistenLog();
      unlistenServerStatus();
      unlistenCommandApproval();
    };
  },

  refreshModels: async () => {
    set({ modelsLoading: true, modelsError: null });
    try {
      const result = await tauriApi.checkConnection();
      if (result.ok) {
        set({
          models: result.models,
          modelsLoading: false,
          connectionStatus: "connected",
          lastLatencyMs: result.latencyMs,
          serverCtxSize: result.serverCtxSize ?? null,
          serverSupportsVision: result.supportsVision ?? null,
          serverIsSleeping: result.isSleeping ?? null,
          modelsError: null,
        });

        const { config, currentSession } = get();
        const isLocal = /^(https?:\/\/)?(localhost|127\.0\.0\.1|\[::1\])(?::|\/|$)/i.test(
          config?.apiUrl ?? "",
        );
        const activeModel = currentSession?.model ?? "";
        const staleOnLocalOrSingle =
          (isLocal || result.models.length === 1) &&
          (!activeModel || !result.models.includes(activeModel));
        if (
          result.models.length > 0 &&
          (!activeModel || !config?.defaultModel || staleOnLocalOrSingle)
        ) {
          await get().setModel(result.models[0]);
        }
      } else {
        set({
          modelsLoading: false,
          connectionStatus: "error",
          lastLatencyMs: result.latencyMs,
          serverCtxSize: null,
          serverSupportsVision: null,
          serverIsSleeping: null,
          modelsError: result.error ?? "Failed to connect",
        });
        // 未接続時は標準ポート (8080/1234/11434) の稼働サーバーをバックグラウンド検出して 1 クリック接続候補を提示
        void tauriApi
          .discoverLocalServers()
          .then((found) => set({ discoveredServers: found }))
          .catch(() => {});
      }
    } catch (err) {
      set({
        modelsLoading: false,
        connectionStatus: "error",
        modelsError: err instanceof Error ? err.message : String(err),
      });
    }
  },

  checkConnection: async (apiUrl?: string, apiKey?: string) => {
    const result = await tauriApi.checkConnection(apiUrl, apiKey);
    if (result.ok) {
      const cfgUrl = get().config?.apiUrl?.trim().replace(/\/+$/, "");
      const targetUrl = apiUrl?.trim().replace(/\/+$/, "");
      const isActiveOrigin = !targetUrl || targetUrl === cfgUrl;
      set((state) => ({
        models: result.models,
        connectionStatus: "connected",
        lastLatencyMs: result.latencyMs,
        serverCtxSize: isActiveOrigin
          ? (result.serverCtxSize ?? null)
          : state.serverCtxSize,
        serverSupportsVision: isActiveOrigin
          ? (result.supportsVision ?? null)
          : state.serverSupportsVision,
        serverIsSleeping: isActiveOrigin
          ? (result.isSleeping ?? null)
          : state.serverIsSleeping,
        modelsError: null,
      }));
    }
    return result;
  },

  refreshSessions: async () => {
    try {
      const rawQuery = get().searchQuery;
      const q = rawQuery.trim();
      const sessions = q
        ? await tauriApi.searchSessions(q)
        : await tauriApi.listSessions();
      if (get().searchQuery !== rawQuery) return;
      set({ sessions, searchFilteredByBackend: Boolean(q) });
    } catch (err) {
      get().showError("チャット一覧を読み込めませんでした", "Couldn't load chats", err);
    }
  },

  refreshArchivedSessions: async () => {
    try {
      const archivedSessions = await tauriApi.listArchivedSessions();
      set({ archivedSessions });
    } catch (err) {
      get().showError("アーカイブ済みチャットを読み込めませんでした", "Couldn't load archived chats", err);
    }
  },

  archiveSession: async (sessionId: string, archived: boolean) => {
    try {
      const nextActiveId = await tauriApi.archiveSession(sessionId, archived);
      const active = await tauriApi.getSession(nextActiveId);
      set({ currentSession: active, lastError: null });
      await Promise.all([
        get().refreshSessions(),
        get().refreshArchivedSessions(),
      ]);
      return true;
    } catch (err) {
      get().showError("アーカイブを変更できませんでした", "Couldn't update the archive", err);
      return false;
    }
  },

  createSession: async () => {
    try {
      const session = await tauriApi.createSession();
      set({
        currentSession: session,
        searchQuery: "",
        searchFilteredByBackend: false,
        lastError: null,
      });
      await get().refreshSessions();
    } catch (err) {
      get().showError("新しいチャットを作成できませんでした", "Couldn't create a new chat", err);
    }
  },

  createTemporarySession: async () => {
    try {
      const session = await tauriApi.createTemporarySession();
      set({
        currentSession: session,
        compareMode: false,
        searchQuery: "",
        searchFilteredByBackend: false,
        lastError: null,
      });
      await get().refreshSessions();
    } catch (err) {
      get().showError("一時チャットを作成できませんでした", "Couldn't create a temporary chat", err);
    }
  },

  importSession: async (sessionInput: Session) => {
    try {
      const imported = await tauriApi.importSession(sessionInput);
      set({ currentSession: imported, lastError: null });
      await get().refreshSessions();
      return true;
    } catch (err) {
      get().showError("チャットを読み込めませんでした", "Couldn't import the chat", err);
      return false;
    }
  },

  switchSession: async (sessionId: string) => {
    try {
      const session = await tauriApi.switchSession(sessionId);
      set({ currentSession: session, lastError: null });
    } catch (err) {
      get().showError("チャットを開けませんでした", "Couldn't open the chat", err);
    }
  },

  switchBranch: async (targetMessageId: string) => {
    const { currentSession } = get();
    if (!currentSession) return;
    try {
      const updated = await tauriApi.switchBranch(
        currentSession.id,
        targetMessageId,
      );
      set({ currentSession: updated, lastError: null });
      await get().refreshSessions();
    } catch (err) {
      get().showError("回答を切り替えられませんでした", "Couldn't switch responses", err);
    }
  },

  renameSession: async (sessionId: string, title: string) => {
    try {
      const updated = await tauriApi.renameSession(sessionId, title);
      set((state) => ({
        currentSession:
          state.currentSession?.id === sessionId
            ? updated
            : state.currentSession,
        lastError: null,
      }));
      await get().refreshSessions();
      return true;
    } catch (err) {
      get().showError("名前を変更できませんでした", "Couldn't rename the chat", err);
      return false;
    }
  },

  togglePinSession: async (sessionId: string) => {
    try {
      const updated = await tauriApi.togglePinSession(sessionId);
      set((state) => ({
        currentSession:
          state.currentSession?.id === sessionId
            ? updated
            : state.currentSession,
        lastError: null,
      }));
      await get().refreshSessions();
    } catch (err) {
      get().showError("ピン留めを変更できませんでした", "Couldn't update the pin", err);
    }
  },

  deleteSession: async (sessionId: string) => {
    try {
      const nextActiveId = await tauriApi.deleteSession(sessionId);
      const session = await tauriApi.getSession(nextActiveId);
      set((state) => {
        const nextStreaming = { ...state.streamingMessages };
        delete nextStreaming[sessionId];
        return {
          currentSession: session,
          streamingMessages: nextStreaming,
          lastError: null,
        };
      });
      await Promise.all([
        get().refreshSessions(),
        get().refreshArchivedSessions(),
      ]);
      return true;
    } catch (err) {
      get().showError("チャットを削除できませんでした", "Couldn't delete the chat", err);
      return false;
    }
  },

  clearCurrentSession: async () => {
    const { currentSession } = get();
    if (!currentSession) return false;
    const sessionId = currentSession.id;
    try {
      const cleared = await tauriApi.clearSessionMessages(sessionId);
      set((state) => {
        const nextStreaming = { ...state.streamingMessages };
        delete nextStreaming[sessionId];
        return {
          currentSession: cleared,
          streamingMessages: nextStreaming,
          lastError: null,
        };
      });
      await get().refreshSessions();
      return true;
    } catch (err) {
      get().showError("メッセージを削除できませんでした", "Couldn't clear messages", err);
      return false;
    }
  },

  deleteMessage: async (messageId: string) => {
    const { currentSession } = get();
    if (!currentSession) return false;
    try {
      const updated = await tauriApi.deleteMessage(
        currentSession.id,
        messageId,
      );
      set({ currentSession: updated, lastError: null });
      await get().refreshSessions();
      return true;
    } catch (err) {
      get().showError("メッセージを削除できませんでした", "Couldn't delete the message", err);
      return false;
    }
  },

  forkSessionFromMessage: async (messageId: string) => {
    const { currentSession } = get();
    if (!currentSession) return;
    try {
      const forked = await tauriApi.forkSessionFromMessage(
        currentSession.id,
        messageId,
      );
      set({ currentSession: forked, compareMode: false, lastError: null });
      await get().refreshSessions();
    } catch (err) {
      get().showError("新しいチャットに分けられませんでした", "Couldn't fork the chat", err);
    }
  },

  setApiUrl: async (apiUrl: string) => {
    try {
      const config = await tauriApi.setApiUrl(apiUrl);
      set({ config, serverCtxSize: null, lastError: null });
      await get().refreshModels();
      return true;
    } catch (err) {
      get().showError("接続先を保存できませんでした", "Couldn't save the endpoint", err);
      return false;
    }
  },

  setApiKey: async (apiKey: string) => {
    try {
      const config = await tauriApi.setApiKey(apiKey);
      set({ config, lastError: null });
      if (apiKey.trim()) {
        await get().refreshModels();
      }
      return true;
    } catch (err) {
      get().showError("API キーを保存できませんでした", "Couldn't save the API key", err);
      return false;
    }
  },

  setModel: async (modelName: string) => {
    try {
      await tauriApi.setModel(modelName);
      const { currentSession, config } = get();
      set({
        config: config ? { ...config, defaultModel: modelName } : config,
        currentSession: currentSession
          ? { ...currentSession, model: modelName }
          : currentSession,
      });
      await get().refreshSessions();
      return true;
    } catch (err) {
      get().showError("モデルを切り替えられませんでした", "Couldn't switch models", err);
      return false;
    }
  },

  updateParams: async (params: ModelParams, sessionId?: string) => {
    try {
      await tauriApi.updateParams(params, sessionId);
      const { currentSession, config } = get();
      const changesOpenChat =
        currentSession && (sessionId === undefined || currentSession.id === sessionId);
      set({
        config: config ? { ...config, defaultParams: params } : config,
        currentSession: changesOpenChat
          ? { ...currentSession, params }
          : currentSession,
        lastError: null,
      });
      return true;
    } catch (err) {
      get().showError("パラメータを保存できませんでした", "Couldn't save parameters", err);
      return false;
    }
  },

  setSystemPrompt: async (systemPrompt: string) => {
    try {
      await tauriApi.setSystemPrompt(systemPrompt);
      const { config } = get();
      set({
        config: config ? { ...config, systemPrompt } : config,
        lastError: null,
      });
      return true;
    } catch (err) {
      get().showError("システムプロンプトを保存できませんでした", "Couldn't save the system prompt", err);
      return false;
    }
  },

  updatePromptPresets: async (presets: SystemPromptPreset[]) => {
    try {
      const config = await tauriApi.updatePromptPresets(presets);
      set({ config, lastError: null });
      return true;
    } catch (err) {
      get().showError("プリセットを保存できませんでした", "Couldn't save presets", err);
      return false;
    }
  },

  updateParamPresets: async (presets) => {
    try {
      const config = await tauriApi.updateParamPresets(presets);
      set({ config, lastError: null });
      return true;
    } catch (err) {
      get().showError("プリセットを保存できませんでした", "Couldn't save presets", err);
      return false;
    }
  },

  updateProfiles: async (profiles: EndpointProfile[]) => {
    try {
      const config = await tauriApi.updateProfiles(profiles);
      set({ config, lastError: null });
      return true;
    } catch (err) {
      get().showError("接続プロファイルを保存できませんでした", "Couldn't save connection profiles", err);
      return false;
    }
  },

  applyProfile: async (profile: EndpointProfile) => {
    try {
      await tauriApi.setApiUrl(profile.apiUrl);
      const config = await tauriApi.setApiKey(profile.apiKey);
      set({ config, serverCtxSize: null, lastError: null });
      if (profile.defaultModel.trim()) {
        await get().setModel(profile.defaultModel.trim());
      }
      await get().refreshModels();
      return true;
    } catch (err) {
      get().showError("接続プロファイルを適用できませんでした", "Couldn't apply the connection profile", err);
      return false;
    }
  },

  scanGgufModels: async (dir?: string) => {
    try {
      const ggufModels = await tauriApi.scanGgufModels(dir);
      set({ ggufModels });
      return ggufModels;
    } catch (err) {
      get().showError("モデルを検索できませんでした", "Couldn't scan for models", err);
      return [];
    }
  },

  updateUiPreferences: async (ui: UiPreferences) => {
    try {
      const config = await tauriApi.updateUiPreferences(ui);
      set({ config, lastError: null });
      return true;
    } catch (err) {
      get().showError("設定を保存できませんでした", "Couldn't save settings", err);
      return false;
    }
  },

  updatePermissionLevel: async (level: PermissionLevel) => {
    try {
      const config = await tauriApi.updatePermissionLevel(level);
      set({ config, lastError: null });
      return true;
    } catch (err) {
      // Cancelling the approval window for "Allow all" is a choice, not a failure.
      if (String(err).includes("[USER_DENIED]")) {
        const lang = resolveLanguage(get().config?.ui.language);
        get().showToast(tr(lang, "権限はそのままです", "Permission unchanged"), "info");
        return false;
      }
      get().showError("権限を変更できませんでした", "Couldn't change the permission", err);
      return false;
    }
  },

  updateAutoReviewConfig: async (
    customPrompt: string,
    extraReadonlyPrefixes: string[],
  ) => {
    try {
      const config = await tauriApi.updateAutoReviewConfig(
        customPrompt,
        extraReadonlyPrefixes,
      );
      set({ config, lastError: null });
      return true;
    } catch (err) {
      get().showError("自動レビューの設定を保存できませんでした", "Couldn't save auto-review settings", err);
      return false;
    }
  },

  setVramProtection: async (level: VramProtectionLevel) => {
    try {
      const config = await tauriApi.setVramProtection(level);
      set({ config, lastError: null });
      return true;
    } catch (err) {
      get().showError("VRAM 保護を変更できませんでした", "Couldn't change VRAM protection", err);
      return false;
    }
  },

  chooseWorkspaceDir: async () => {
    let selected: string | string[] | null = null;
    try {
      selected = await openDialog({ directory: true, multiple: false });
    } catch {
      // Tauri 以外（テストなど）ではダイアログを開けない
      return false;
    }
    if (typeof selected !== "string" || !selected) return false;
    return get().setWorkspaceDir(selected);
  },

  setWorkspaceDir: async (dir: string) => {
    try {
      const config = await tauriApi.setWorkspaceDir(dir);
      set({ config, lastError: null });
      if (dir.trim()) {
        await get().refreshWorkspaceFiles();
      } else {
        set({ workspaceFiles: [] });
      }
      return true;
    } catch (err) {
      get().showError("作業フォルダを設定できませんでした", "Couldn't set the workspace folder", err);
      return false;
    }
  },

  setAgentMode: async (enabled: boolean) => {
    try {
      const config = await tauriApi.setAgentMode(enabled);
      set({ config, lastError: null });
      return true;
    } catch (err) {
      get().showError("エージェントを切り替えられませんでした", "Couldn't toggle the agent", err);
      return false;
    }
  },

  setWebSearchEnabled: async (enabled: boolean) => {
    try {
      const config = await tauriApi.setWebSearchEnabled(enabled);
      set({ config, lastError: null });
      return true;
    } catch (err) {
      get().showError("Web 検索を切り替えられませんでした", "Couldn't toggle web search", err);
      return false;
    }
  },

  setOfflineMode: async (enabled: boolean) => {
    try {
      const config = await tauriApi.setOfflineMode(enabled);
      set({ config, lastError: null });
      return true;
    } catch (err) {
      get().showError("オフラインロックを切り替えられませんでした", "Couldn't toggle Offline Lock", err);
      return false;
    }
  },

  setOfflineAllowLan: async (allowed: boolean) => {
    try {
      const config = await tauriApi.setOfflineAllowLan(allowed);
      set({ config, lastError: null });
      return true;
    } catch (err) {
      get().showError("LAN の設定を保存できませんでした", "Couldn't save the LAN setting", err);
      return false;
    }
  },

  setRouterConfig: async (router: AutoRouterConfig) => {
    try {
      const config = await tauriApi.setRouterConfig(router);
      set({ config, lastError: null });
      return true;
    } catch (err) {
      get().showError("自動振り分けの設定を保存できませんでした", "Couldn't save auto-routing settings", err);
      return false;
    }
  },

  testRouterConnection: async (
    router?: AutoRouterConfig,
    samplePrompt?: string,
  ) => {
    return tauriApi.testRouterConnection(router, samplePrompt);
  },

  refreshWorkspaceFiles: async () => {
    try {
      const workspaceFiles = await tauriApi.listWorkspaceFiles();
      set({ workspaceFiles });
    } catch {
      set({ workspaceFiles: [] });
    }
  },

  refreshMemories: async () => {
    try {
      const memories = await tauriApi.listMemories();
      set({ memories });
    } catch (err) {
      get().showError("メモリを読み込めませんでした", "Couldn't load memories", err);
    }
  },

  addMemory: async (content: string) => {
    try {
      await tauriApi.addMemory(content);
      await get().refreshMemories();
      return true;
    } catch (err) {
      get().showError("メモリを追加できませんでした", "Couldn't add the memory", err);
      return false;
    }
  },

  deleteMemory: async (id: string) => {
    try {
      await tauriApi.deleteMemory(id);
      await get().refreshMemories();
      return true;
    } catch (err) {
      get().showError("メモリを削除できませんでした", "Couldn't delete the memory", err);
      return false;
    }
  },

  clearMemories: async () => {
    try {
      await tauriApi.clearMemories();
      await get().refreshMemories();
      return true;
    } catch (err) {
      get().showError("メモリを削除できませんでした", "Couldn't clear memories", err);
      return false;
    }
  },

  toggleSidebar: async () => {
    const cfg = get().config;
    if (!cfg) return;
    await get().updateUiPreferences({
      ...cfg.ui,
      sidebarCollapsed: !cfg.ui.sidebarCollapsed,
    });
  },

  toggleRightDrawer: async () => {
    const cfg = get().config;
    if (!cfg) return;
    await get().updateUiPreferences({
      ...cfg.ui,
      rightDrawerOpen: !cfg.ui.rightDrawerOpen,
    });
  },

  refreshRagSources: async () => {
    try {
      const ragSources = await tauriApi.ragListSources();
      set({ ragSources });
    } catch (err) {
      get().showError("RAG のソースを読み込めませんでした", "Couldn't load RAG sources", err);
    }
  },

  updateRagConfig: async (rag: RagConfig) => {
    try {
      const config = await tauriApi.updateRagConfig(rag);
      set({ config, lastError: null });
      return true;
    } catch (err) {
      get().showError("RAG の設定を保存できませんでした", "Couldn't save RAG settings", err);
      return false;
    }
  },

  ragIndexPath: async (path: string) => {
    const report = await tauriApi.ragIndexPath(path);
    await get().refreshRagSources();
    return report;
  },

  ragDeleteSource: async (docPath: string) => {
    await tauriApi.ragDeleteSource(docPath);
    await get().refreshRagSources();
  },

  ragClearIndex: async () => {
    await tauriApi.ragClearIndex();
    await get().refreshRagSources();
  },

  ragSearch: async (query: string, topK?: number) => {
    return tauriApi.ragSearch(query, topK);
  },

  refreshServerStatus: async () => {
    try {
      const serverStatus = await tauriApi.getServerStatus();
      set({ serverStatus });
    } catch (err) {
      // 状態はサーバーイベントでも更新されるので、取得の一時的な失敗は画面に出さない
      console.warn("getServerStatus failed", err);
    }
  },

  updateServerConfig: async (server: ServerLaunchConfig) => {
    try {
      const config = await tauriApi.updateServerConfig(server);
      set({ config, lastError: null });
      return true;
    } catch (err) {
      get().showError("サーバー設定を保存できませんでした", "Couldn't save server settings", err);
      return false;
    }
  },

  startLocalServer: async (cfg?: ServerLaunchConfig) => {
    const status = await tauriApi.startLocalServer(cfg);
    set({ serverStatus: status, lastError: null });
    if (status.phase === "ready") {
      void get().refreshModels();
      void get().refreshGpuTelemetry();
    }
    return status;
  },

  stopLocalServer: async () => {
    const status = await tauriApi.stopLocalServer();
    set({ serverStatus: status, lastError: null });
    if (typeof window !== "undefined") {
      window.setTimeout(() => {
        void get().refreshGpuTelemetry();
      }, 600);
    }
    return status;
  },

  applyThreeTierPresetAndStart: async () => {
    let preset: ServerLaunchConfig | null;
    try {
      preset = get().threeTierPreset ?? (await tauriApi.detectThreeTierPreset());
    } catch (err) {
      get().showError("3-Tier 構成を確認できませんでした", "Couldn't check the 3-tier setup", err);
      return false;
    }
    if (!preset) {
      get().showError(
        "3-Tier 構成のファイルが見つかりません。設定 > ローカルサーバー で llama-server とモデルのパスを確認してください",
        "Couldn't find the files for the 3-tier setup. Check the llama-server and model paths in Settings > Local server.",
      );
      return false;
    }
    const existingSrv = get().config?.server;
    const mergedPreset = existingSrv
      ? {
          ...preset,
          sleepIdleSeconds: existingSrv.sleepIdleSeconds ?? preset.sleepIdleSeconds,
          specMode: existingSrv.specMode ?? preset.specMode,
          specDraftModelPath:
            existingSrv.specDraftModelPath ?? preset.specDraftModelPath,
          specDraftNMax: existingSrv.specDraftNMax ?? preset.specDraftNMax,
          cacheReuse: existingSrv.cacheReuse ?? preset.cacheReuse,
        }
      : preset;
    set({ threeTierPreset: mergedPreset, lastError: null });
    await get().updateServerConfig(mergedPreset);
    const mainUrl = `http://${mergedPreset.host || "127.0.0.1"}:${mergedPreset.port}`;
    await get().setApiUrl(mainUrl);
    // Keep the visible session/model badge in sync with the detected GGUF alias.
    if (mergedPreset.modelAlias?.trim()) {
      await get().setModel(mergedPreset.modelAlias.trim());
    }
    if (preset.launchRouter) {
      // 細かな値は今の設定を引き継ぎ、未設定なら既定値を使う（既定値は types/llm.ts の 1 か所だけ）
      const currentRouter = get().config?.router ?? DEFAULT_AUTO_ROUTER_CONFIG;
      await get().setRouterConfig({
        ...currentRouter,
        enabled: true,
        apiUrl: `http://${preset.host || "127.0.0.1"}:${preset.routerPort ?? 1236}`,
        model: preset.routerAlias || DEFAULT_AUTO_ROUTER_CONFIG.model,
      });
    }
    try {
      await get().startLocalServer(mergedPreset);
    } catch (err) {
      get().showError("3-Tier 構成で起動できませんでした", "Couldn't start the 3-tier setup", err);
      return false;
    }
    const lang = resolveLanguage(get().config?.ui.language);
    get().showToast(
      tr(lang, "サーバーを起動しています…", "Starting the server…"),
      "info",
    );
    return true;
  },

  switchLocalGgufModel: async (modelPath: string) => {
    const cfg = get().config;
    if (!cfg) return false;
    const lang = resolveLanguage(cfg.ui.language);
    const anyStreaming =
      Boolean(get().currentSession?.isStreaming) ||
      Object.keys(get().streamingMessages).length > 0;
    if (anyStreaming) {
      get().showToast(
        tr(
          lang,
          "応答生成中はローカル GGUF を切り替えられません。完了または停止後に切り替えてください",
          "Cannot switch local GGUF while a response is streaming. Wait or stop generation first.",
        ),
        "info",
      );
      return false;
    }

    let baseServer = cfg.server;
    if (!baseServer.binaryPath.trim()) {
      const preset =
        get().threeTierPreset ?? (await tauriApi.detectThreeTierPreset());
      if (preset?.binaryPath) {
        baseServer = { ...baseServer, binaryPath: preset.binaryPath };
      }
    }

    const sameVisionFamily = areCompanionGgufPathsCompatible(
      modelPath,
      baseServer.mmprojPath,
    );
    const sameDraftFamily = areCompanionGgufPathsCompatible(
      modelPath,
      baseServer.specDraftModelPath,
    );

    let nextServer = withSyncedModelPath(baseServer, modelPath);
    if (nextServer.withVision && !sameVisionFamily) {
      nextServer = { ...nextServer, withVision: false };
    }
    if (
      (nextServer.specMode === "dflash" ||
        nextServer.specMode === "dflash_ngram" ||
        nextServer.specMode === "draft") &&
      !sameDraftFamily
    ) {
      nextServer = {
        ...nextServer,
        specMode: nextServer.specMode === "dflash_ngram" ? "ngram" : "off",
      };
    }

    await get().updateServerConfig(nextServer);
    const alias = nextServer.modelAlias?.trim() || "local-gguf";

    if (!nextServer.binaryPath.trim()) {
      await get().setModel(alias);
      get().showToast(
        tr(
          lang,
          `モデル「${alias}」を選びました。起動するには 設定 > モデル で llama-server を導入してください`,
          `Selected "${alias}". To start it, install llama-server in Settings > Models.`,
        ),
        "info",
      );
      return false;
    }

    const targetUrl = `http://${nextServer.host || "127.0.0.1"}:${nextServer.port}`;
    if ((get().config?.apiUrl ?? "").replace(/\/+$/, "") !== targetUrl) {
      await get().setApiUrl(targetUrl);
    }
    await get().setModel(alias);
    get().showToast(
      tr(
        lang,
        `「${alias}」に切り替えています…`,
        `Switching to "${alias}"…`,
      ),
      "info",
    );
    try {
      if (get().serverStatus.running && !get().serverStatus.mainExternal) {
        await get().stopLocalServer();
      }
      const st = await get().startLocalServer(nextServer);
      await get().refreshModels();
      return st.running || st.phase === "ready" || st.phase === "starting";
    } catch (err) {
      get().showError("モデルを切り替えられませんでした", "Couldn't switch models", err);
      return false;
    }
  },

  enableVisionAndRetry: async () => {
    const cfg = get().config;
    if (!cfg) return false;
    const lang = resolveLanguage(cfg.ui.language);
    const originSessionId = get().currentSession?.id;

    if (get().serverStatus.mainExternal) {
      get().showToast(
        tr(
          lang,
          "アプリの外で起動した llama-server は再起動できません。外部のプロセスを止めるか、--mmproj を付けて起動し直してください",
          "Can't restart a llama-server that was started outside the app. Stop it, or restart it with --mmproj.",
        ),
        "error",
      );
      return false;
    }

    const preset =
      get().threeTierPreset ?? (await tauriApi.detectThreeTierPreset());
    const binaryPath =
      cfg.server.binaryPath.trim() || preset?.binaryPath?.trim() || "";
    const modelPath =
      cfg.server.modelPath.trim() || preset?.modelPath?.trim() || "";
    if (!binaryPath || !modelPath) {
      get().showToast(
        tr(
          lang,
          "llama-server またはモデルのパスが設定されていません。設定 > ローカルサーバー で指定してください",
          "llama-server or the model path isn't set. Set them in Settings > Local server.",
        ),
        "error",
      );
      return false;
    }

    const candidateConfigured = cfg.server.mmprojPath?.trim() || "";
    const candidatePreset = preset?.mmprojPath?.trim() || "";
    let mmprojPath = areCompanionGgufPathsCompatible(
      modelPath,
      candidateConfigured,
    )
      ? candidateConfigured
      : areCompanionGgufPathsCompatible(modelPath, candidatePreset)
        ? candidatePreset
        : "";
    if (!mmprojPath) {
      const scanned =
        get().ggufModels.length > 0
          ? get().ggufModels
          : await get().scanGgufModels();
      mmprojPath =
        scanned.find(
          (g) =>
            g.name.toLowerCase().includes("mmproj") &&
            areCompanionGgufPathsCompatible(modelPath, g.path),
        )?.path ?? "";
    }

    if (!mmprojPath) {
      get().showToast(
        tr(
          lang,
          "このモデル用の画像入力ファイル（mmproj）が見つかりません。設定 > ローカルサーバー で指定してください",
          "No image-input file (mmproj) found for this model. Set one in Settings > Local server.",
        ),
        "error",
      );
      return false;
    }

    const nextServer: ServerLaunchConfig = {
      ...withSyncedModelPath(cfg.server, modelPath),
      binaryPath,
      withVision: true,
      mmprojPath,
    };

    try {
      set({ lastError: null });
      await get().updateServerConfig(nextServer);
      if (get().serverStatus.running || get().serverStatus.phase === "starting") {
        await get().stopLocalServer();
      }
      const targetUrl = `http://${nextServer.host || "127.0.0.1"}:${nextServer.port}`;
      if ((get().config?.apiUrl ?? "").replace(/\/+$/, "") !== targetUrl) {
        await get().setApiUrl(targetUrl);
      }
      get().showToast(
        tr(
          lang,
          "画像入力を有効にしてサーバーを再起動しています…",
          "Turning on image input and restarting the server…",
        ),
        "info",
      );
      const started = await get().startLocalServer(nextServer);
      if (started.phase !== "ready") {
        const deadline = Date.now() + 90_000;
        while (Date.now() < deadline) {
          await new Promise((r) => setTimeout(r, 500));
          const phase = get().serverStatus.phase;
          if (phase === "ready") break;
          if (phase === "error" || phase === "stopped") {
            throw new Error(
              get().serverStatus.lastError ||
                tr(
                  lang,
                  "Vision サーバーの起動に失敗しました",
                  "Failed to start local server with Vision enabled.",
                ),
            );
          }
        }
        if (get().serverStatus.phase !== "ready") {
          throw new Error(
            tr(
              lang,
              "Vision サーバーの起動待機（90秒）がタイムアウトしました。準備完了後に再生成ボタンを押してください",
              "Timed out waiting (90s) for Vision server to become ready. Retry manually once the server finishes loading.",
            ),
          );
        }
      }
      await get().refreshModels();
      if (originSessionId) {
        await get().regenerateLastResponse(originSessionId);
      }
      return true;
    } catch (err) {
      // 生成のやり直しに関わる失敗なので、会話内のエラーカードで伝える
      set({ lastError: err instanceof Error ? err.message : String(err) });
      return false;
    }
  },

  handleServerStatus: (nextStatus: ServerStatus) => {
    const prevPhase = get().serverStatus.phase;
    set({ serverStatus: nextStatus });
    if (nextStatus.phase === "ready" && prevPhase !== "ready") {
      void get().refreshModels();
      void get().refreshGpuTelemetry();
      const lang = resolveLanguage(get().config?.ui.language);
      get().showToast(
        nextStatus.routerRunning
          ? tr(
              lang,
              "サーバーの準備ができました",
              "The server is ready",
            )
          : tr(
              lang,
              "ローカルサーバーが準備完了しました",
              "Local server is ready",
            ),
        "success",
      );
    } else if (nextStatus.phase === "stopped" && prevPhase !== "stopped") {
      if (typeof window !== "undefined") {
        window.setTimeout(() => {
          void get().refreshGpuTelemetry();
        }, 600);
      }
    } else if (nextStatus.phase === "error" && nextStatus.lastError) {
      set({ lastError: nextStatus.lastError });
    }
  },

  appendServerLog: (line: string) => {
    set((state) => {
      const logs = [...state.serverStatus.logs, line];
      if (logs.length > 250) {
        logs.splice(0, logs.length - 250);
      }
      return {
        serverStatus: {
          ...state.serverStatus,
          logs,
        },
      };
    });
  },

  clearServerLogs: () => {
    set((state) => ({
      serverStatus: {
        ...state.serverStatus,
        logs: [],
      },
    }));
  },

  sendMessage: async (content: string, images: ImageAttachment[] = []) => {
    const trimmed = content.trim();
    const {
      currentSession,
      config,
      serverCtxSize,
      compacting,
      connectionStatus,
    } = get();
    if ((!trimmed && images.length === 0) || !currentSession || compacting) {
      return;
    }

    const sessionId = currentSession.id;
    set({ lastError: null });

    // Auto-Compaction: コンテキスト上限 78% 超過かつ 6 メッセージ以上（未接続エラー時はスキップ）
    const params = currentSession.params ?? config?.defaultParams;
    const ctxCap =
      params?.contextLimit ?? serverCtxSize ?? config?.server.ctxSize ?? 8192;
    const estTokens = config
      ? estimateSessionContextTokens(
          config.systemPrompt,
          currentSession.messages,
          trimmed,
        )
      : 0;
    if (
      shouldAutoCompactBeforeSend({
        autoCompactEnabled: config?.ui.autoCompact,
        compacting,
        connectionStatus,
        messageCount: currentSession.messages.length,
        estimatedTokens: estTokens,
        ctxLimit: ctxCap,
      })
    ) {
      const compacted = await get().compactSession(4);
      // 圧縮待機中にユーザーが別セッションへ切り替えた場合は旧セッションへ誤送信しない
      if (get().currentSession?.id !== sessionId) {
        return;
      }
      if (!compacted) {
        // 自動圧縮のみ失敗しても、通常送信を優先して続行（失敗バナーは通常送信成功時に残さない）
        set({ lastError: null });
      }
    }

    try {
      const assistantMessageId = await tauriApi.sendMessage(
        sessionId,
        trimmed,
        images,
      );
      const updatedSession = await tauriApi.getSession(sessionId);

      set((state) => ({
        currentSession:
          state.currentSession?.id === sessionId
            ? updatedSession
            : state.currentSession,
        streamingMessages: mergeStreamingAfterTurnStart(
          state.streamingMessages,
          sessionId,
          assistantMessageId,
          updatedSession,
        ),
      }));
      await get().refreshSessions();
    } catch (err) {
      set({ lastError: err instanceof Error ? err.message : String(err) });
    }
  },

  editMessageAndResend: async (messageId: string, content: string) => {
    const trimmed = content.trim();
    const { currentSession } = get();
    if (!trimmed || !currentSession) return;

    const sessionId = currentSession.id;
    set({ lastError: null });

    try {
      const assistantMessageId = await tauriApi.editMessageAndResend(
        sessionId,
        messageId,
        trimmed,
      );
      const updatedSession = await tauriApi.getSession(sessionId);

      set((state) => ({
        currentSession:
          state.currentSession?.id === sessionId
            ? updatedSession
            : state.currentSession,
        streamingMessages: mergeStreamingAfterTurnStart(
          state.streamingMessages,
          sessionId,
          assistantMessageId,
          updatedSession,
        ),
      }));
      await get().refreshSessions();
    } catch (err) {
      set({ lastError: err instanceof Error ? err.message : String(err) });
    }
  },

  regenerateLastResponse: async (targetSessionId?: string) => {
    const sessionId = targetSessionId ?? get().currentSession?.id;
    if (!sessionId) return;
    set({ lastError: null });

    try {
      const assistantMessageId =
        await tauriApi.regenerateLastResponse(sessionId);
      const updatedSession = await tauriApi.getSession(sessionId);

      set((state) => ({
        currentSession:
          state.currentSession?.id === sessionId
            ? updatedSession
            : state.currentSession,
        streamingMessages: mergeStreamingAfterTurnStart(
          state.streamingMessages,
          sessionId,
          assistantMessageId,
          updatedSession,
        ),
      }));
      await get().refreshSessions();
    } catch (err) {
      get().showError("生成を停止できませんでした", "Couldn't stop generation", err);
    }
  },

  abortCurrentSession: async () => {
    const { currentSession } = get();
    if (!currentSession) return;
    try {
      await tauriApi.abortSession(currentSession.id);
    } catch (err) {
      get().showError("生成を停止できませんでした", "Couldn't stop generation", err);
    }
  },

  compactSession: async (keepRecent = 4) => {
    const { currentSession, compacting, streamingMessages } = get();
    if (
      !currentSession ||
      compacting ||
      currentSession.isStreaming ||
      Boolean(streamingMessages[currentSession.id])
    ) {
      return false;
    }
    const lang = resolveLanguage(get().config?.ui.language);
    set({ compacting: true, lastError: null });
    try {
      const updated = await tauriApi.compactSession(
        currentSession.id,
        keepRecent,
      );
      set((state) => ({
        compacting: false,
        currentSession:
          state.currentSession?.id === currentSession.id
            ? updated
            : state.currentSession,
      }));
      await get().refreshSessions();
      get().showToast(
        tr(
          lang,
          "会話コンテキストを圧縮しました",
          "Conversation context compacted",
        ),
        "success",
      );
      return true;
    } catch (err) {
      set({ compacting: false });
      get().showError("会話を要約できませんでした", "Couldn't compact the conversation", err);
      return false;
    }
  },

  revertFileCheckpoint: async (checkpointId: string) => {
    const { currentSession } = get();
    const lang = resolveLanguage(get().config?.ui.language);
    try {
      const summary = await tauriApi.revertFileCheckpoint(checkpointId);
      if (currentSession) {
        const refreshed = await tauriApi.getSession(currentSession.id);
        set((state) => ({
          currentSession:
            state.currentSession?.id === currentSession.id
              ? refreshed
              : state.currentSession,
        }));
      }
      get().showToast(
        tr(lang, `復元完了: ${summary}`, `Reverted: ${summary}`),
        "success",
      );
      return true;
    } catch (err) {
      get().showError("変更を元に戻せませんでした", "Couldn't revert the change", err);
      return false;
    }
  },

  clearError: () => set({ lastError: null }),

  handleStreamEvent: (event: StreamEvent) => {
    const { sessionId } = event;

    if (
      event.type === "chunk" ||
      event.type === "reasoning" ||
      event.type === "tool_activity" ||
      event.type === "plan_update" ||
      event.type === "route_decision"
    ) {
      set((state) => {
        const prev = state.streamingMessages[sessionId];
        // 別世代の messageId が来た場合は混ぜずに新バブルへ切り替え
        const existing =
          prev && prev.id === event.messageId
            ? prev
            : emptyStreamingMsg(event.messageId);

        const updated: ChatMessage =
          event.type === "chunk"
            ? { ...existing, content: existing.content + event.delta }
            : event.type === "reasoning"
              ? {
                  ...existing,
                  reasoning: (existing.reasoning ?? "") + event.delta,
                }
              : event.type === "tool_activity"
                ? {
                    ...existing,
                    toolCalls: [...(existing.toolCalls ?? []), event.record],
                  }
                : event.type === "plan_update"
                  ? {
                      ...existing,
                      taskProgress: event.progress,
                    }
                  : {
                      ...existing,
                      routeDecision: {
                        route: event.route,
                        latencyMs: event.latencyMs,
                        appliedOverrides: event.appliedOverrides,
                        fallbackReason: event.fallbackReason,
                      },
                    };

        return {
          streamingMessages: {
            ...state.streamingMessages,
            [sessionId]: updated,
          },
        };
      });
      return;
    }

    let matchedCurrentStream = true;
    set((state) => {
      const existing = state.streamingMessages[sessionId];
      // 中断直後の再送信等で既に別 messageId が進行中なら、古い世代の終了イベントを無視する
      if (existing && existing.id !== event.messageId) {
        matchedCurrentStream = false;
        return state;
      }
      const nextStreaming = { ...state.streamingMessages };
      delete nextStreaming[sessionId];
      return {
        streamingMessages: nextStreaming,
        lastError: event.type === "error" ? event.message : state.lastError,
      };
    });

    if (!matchedCurrentStream) return;

    if (event.type === "done") {
      const state = get();
      const title =
        state.sessions.find((s) => s.id === sessionId)?.title ??
        state.currentSession?.title ??
        "";
      notifyTurnCompletedIfBackground(
        state.config?.ui.notifyOnComplete,
        title,
        resolveLanguage(state.config?.ui.language),
      );
    }

    void (async () => {
      try {
        await get().refreshSessions();
        if (get().currentSession?.id === sessionId) {
          const synced = await tauriApi.getSession(sessionId);
          // 非同期取得中にユーザーが別チャットへ切り替えていたら上書きしない
          set((state) =>
            state.currentSession?.id === sessionId
              ? { currentSession: synced }
              : state,
          );
        }
      } catch {
        // セッション削除直後の再同期失敗は無視
      }
    })();
  },
}));
