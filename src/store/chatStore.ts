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

export type ConnectionStatus = "idle" | "connected" | "error";
export type RightDrawerTab = "params" | "rag" | "memory" | "server" | "changes";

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
  toast: { message: string; tone: "success" | "info" } | null;
  initialized: boolean;

  respondCommandApproval: (approved: boolean) => Promise<void>;
  showToast: (message: string, tone?: "success" | "info") => void;
  dismissToast: () => void;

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
  archiveSession: (sessionId: string, archived: boolean) => Promise<void>;

  createSession: () => Promise<void>;
  createTemporarySession: () => Promise<void>;
  importSession: (session: Session) => Promise<void>;
  switchSession: (sessionId: string) => Promise<void>;
  switchBranch: (targetMessageId: string) => Promise<void>;
  renameSession: (sessionId: string, title: string) => Promise<void>;
  togglePinSession: (sessionId: string) => Promise<void>;
  deleteSession: (sessionId: string) => Promise<void>;
  clearCurrentSession: () => Promise<void>;
  deleteMessage: (messageId: string) => Promise<void>;
  forkSessionFromMessage: (messageId: string) => Promise<void>;

  setApiUrl: (apiUrl: string) => Promise<void>;
  setApiKey: (apiKey: string) => Promise<void>;
  setModel: (modelName: string) => Promise<void>;
  updateParams: (params: ModelParams) => Promise<void>;
  setSystemPrompt: (systemPrompt: string) => Promise<void>;
  updatePromptPresets: (presets: SystemPromptPreset[]) => Promise<void>;
  updateParamPresets: (presets: import("../types/llm").ParamPreset[]) => Promise<void>;
  updateProfiles: (profiles: EndpointProfile[]) => Promise<void>;
  applyProfile: (profile: EndpointProfile) => Promise<void>;
  scanGgufModels: (dir?: string) => Promise<GgufModelEntry[]>;
  updateUiPreferences: (ui: UiPreferences) => Promise<void>;
  updatePermissionLevel: (level: PermissionLevel) => Promise<void>;
  updateAutoReviewConfig: (
    customPrompt: string,
    extraReadonlyPrefixes: string[],
  ) => Promise<void>;
  setVramProtection: (level: VramProtectionLevel) => Promise<void>;
  setWorkspaceDir: (dir: string) => Promise<void>;
  setAgentMode: (enabled: boolean) => Promise<void>;
  setWebSearchEnabled: (enabled: boolean) => Promise<void>;
  setOfflineMode: (enabled: boolean) => Promise<void>;
  setRouterConfig: (router: AutoRouterConfig) => Promise<void>;
  testRouterConnection: (
    router?: AutoRouterConfig,
    samplePrompt?: string,
  ) => Promise<RouterTestResult>;
  refreshWorkspaceFiles: () => Promise<void>;
  refreshMemories: () => Promise<void>;
  addMemory: (content: string) => Promise<void>;
  deleteMemory: (id: string) => Promise<void>;
  clearMemories: () => Promise<void>;
  toggleSidebar: () => Promise<void>;
  toggleRightDrawer: () => Promise<void>;

  // RAG
  refreshRagSources: () => Promise<void>;
  updateRagConfig: (rag: RagConfig) => Promise<void>;
  ragIndexPath: (path: string) => Promise<RagIndexReport>;
  ragDeleteSource: (docPath: string) => Promise<void>;
  ragClearIndex: () => Promise<void>;
  ragSearch: (query: string, topK?: number) => Promise<RagSourceHit[]>;

  // Local server
  refreshServerStatus: () => Promise<void>;
  updateServerConfig: (server: ServerLaunchConfig) => Promise<void>;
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

  respondCommandApproval: async (approved: boolean) => {
    const req = get().pendingCommandApproval;
    if (!req) return;
    set({ pendingCommandApproval: null });
    try {
      await tauriApi.respondCommandApproval(req.requestId, approved);
    } catch {
      // タイムアウト・中断済みの場合は無視
    }
  },

  showToast: (message: string, tone: "success" | "info" = "success") => {
    set({ toast: { message, tone } });
    if (typeof window !== "undefined") {
      window.setTimeout(() => {
        if (get().toast?.message === message) {
          set({ toast: null });
        }
      }, 2600);
    }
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
      set({ lastError: err instanceof Error ? err.message : String(err) });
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
      set({ lastError: err instanceof Error ? err.message : String(err) });
    }
  },

  refreshArchivedSessions: async () => {
    try {
      const archivedSessions = await tauriApi.listArchivedSessions();
      set({ archivedSessions });
    } catch (err) {
      set({ lastError: err instanceof Error ? err.message : String(err) });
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
    } catch (err) {
      set({ lastError: err instanceof Error ? err.message : String(err) });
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
      set({ lastError: err instanceof Error ? err.message : String(err) });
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
      set({ lastError: err instanceof Error ? err.message : String(err) });
    }
  },

  importSession: async (sessionInput: Session) => {
    try {
      const imported = await tauriApi.importSession(sessionInput);
      set({ currentSession: imported, lastError: null });
      await get().refreshSessions();
    } catch (err) {
      set({ lastError: err instanceof Error ? err.message : String(err) });
    }
  },

  switchSession: async (sessionId: string) => {
    try {
      const session = await tauriApi.switchSession(sessionId);
      set({ currentSession: session, lastError: null });
    } catch (err) {
      set({ lastError: err instanceof Error ? err.message : String(err) });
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
      set({ lastError: err instanceof Error ? err.message : String(err) });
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
    } catch (err) {
      set({ lastError: err instanceof Error ? err.message : String(err) });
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
      set({ lastError: err instanceof Error ? err.message : String(err) });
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
    } catch (err) {
      set({ lastError: err instanceof Error ? err.message : String(err) });
    }
  },

  clearCurrentSession: async () => {
    const { currentSession } = get();
    if (!currentSession) return;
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
    } catch (err) {
      set({ lastError: err instanceof Error ? err.message : String(err) });
    }
  },

  deleteMessage: async (messageId: string) => {
    const { currentSession } = get();
    if (!currentSession) return;
    try {
      const updated = await tauriApi.deleteMessage(
        currentSession.id,
        messageId,
      );
      set({ currentSession: updated, lastError: null });
      await get().refreshSessions();
    } catch (err) {
      set({ lastError: err instanceof Error ? err.message : String(err) });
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
      set({ lastError: err instanceof Error ? err.message : String(err) });
    }
  },

  setApiUrl: async (apiUrl: string) => {
    try {
      const config = await tauriApi.setApiUrl(apiUrl);
      set({ config, serverCtxSize: null, lastError: null });
      await get().refreshModels();
    } catch (err) {
      set({ lastError: err instanceof Error ? err.message : String(err) });
    }
  },

  setApiKey: async (apiKey: string) => {
    try {
      const config = await tauriApi.setApiKey(apiKey);
      set({ config, lastError: null });
      if (apiKey.trim()) {
        await get().refreshModels();
      }
    } catch (err) {
      set({ lastError: err instanceof Error ? err.message : String(err) });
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
    } catch (err) {
      set({ lastError: err instanceof Error ? err.message : String(err) });
    }
  },

  updateParams: async (params: ModelParams) => {
    try {
      await tauriApi.updateParams(params);
      const { currentSession, config } = get();
      set({
        config: config ? { ...config, defaultParams: params } : config,
        currentSession: currentSession
          ? { ...currentSession, params }
          : currentSession,
        lastError: null,
      });
    } catch (err) {
      set({ lastError: err instanceof Error ? err.message : String(err) });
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
    } catch (err) {
      set({ lastError: err instanceof Error ? err.message : String(err) });
    }
  },

  updatePromptPresets: async (presets: SystemPromptPreset[]) => {
    try {
      const config = await tauriApi.updatePromptPresets(presets);
      set({ config, lastError: null });
    } catch (err) {
      set({ lastError: err instanceof Error ? err.message : String(err) });
    }
  },

  updateParamPresets: async (presets) => {
    try {
      const config = await tauriApi.updateParamPresets(presets);
      set({ config, lastError: null });
    } catch (err) {
      set({ lastError: err instanceof Error ? err.message : String(err) });
    }
  },

  updateProfiles: async (profiles: EndpointProfile[]) => {
    try {
      const config = await tauriApi.updateProfiles(profiles);
      set({ config, lastError: null });
    } catch (err) {
      set({ lastError: err instanceof Error ? err.message : String(err) });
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
    } catch (err) {
      set({ lastError: err instanceof Error ? err.message : String(err) });
    }
  },

  scanGgufModels: async (dir?: string) => {
    try {
      const ggufModels = await tauriApi.scanGgufModels(dir);
      set({ ggufModels });
      return ggufModels;
    } catch (err) {
      set({ lastError: err instanceof Error ? err.message : String(err) });
      return [];
    }
  },

  updateUiPreferences: async (ui: UiPreferences) => {
    try {
      const config = await tauriApi.updateUiPreferences(ui);
      set({ config, lastError: null });
    } catch (err) {
      set({ lastError: err instanceof Error ? err.message : String(err) });
    }
  },

  updatePermissionLevel: async (level: PermissionLevel) => {
    try {
      const config = await tauriApi.updatePermissionLevel(level);
      set({ config, lastError: null });
    } catch (err) {
      set({ lastError: err instanceof Error ? err.message : String(err) });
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
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      set({ lastError: msg });
      throw err;
    }
  },

  setVramProtection: async (level: VramProtectionLevel) => {
    try {
      const config = await tauriApi.setVramProtection(level);
      set({ config, lastError: null });
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      set({ lastError: msg });
      throw err;
    }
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
    } catch (err) {
      set({ lastError: err instanceof Error ? err.message : String(err) });
    }
  },

  setAgentMode: async (enabled: boolean) => {
    try {
      const config = await tauriApi.setAgentMode(enabled);
      set({ config, lastError: null });
    } catch (err) {
      set({ lastError: err instanceof Error ? err.message : String(err) });
    }
  },

  setWebSearchEnabled: async (enabled: boolean) => {
    try {
      const config = await tauriApi.setWebSearchEnabled(enabled);
      set({ config, lastError: null });
    } catch (err) {
      set({ lastError: err instanceof Error ? err.message : String(err) });
    }
  },

  setOfflineMode: async (enabled: boolean) => {
    try {
      const config = await tauriApi.setOfflineMode(enabled);
      set({ config, lastError: null });
    } catch (err) {
      set({ lastError: err instanceof Error ? err.message : String(err) });
    }
  },

  setRouterConfig: async (router: AutoRouterConfig) => {
    try {
      const config = await tauriApi.setRouterConfig(router);
      set({ config, lastError: null });
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      set({ lastError: msg });
      throw err;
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
      set({ lastError: err instanceof Error ? err.message : String(err) });
    }
  },

  addMemory: async (content: string) => {
    try {
      await tauriApi.addMemory(content);
      await get().refreshMemories();
    } catch (err) {
      set({ lastError: err instanceof Error ? err.message : String(err) });
    }
  },

  deleteMemory: async (id: string) => {
    try {
      await tauriApi.deleteMemory(id);
      await get().refreshMemories();
    } catch (err) {
      set({ lastError: err instanceof Error ? err.message : String(err) });
    }
  },

  clearMemories: async () => {
    try {
      await tauriApi.clearMemories();
      await get().refreshMemories();
    } catch (err) {
      set({ lastError: err instanceof Error ? err.message : String(err) });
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
      set({ lastError: err instanceof Error ? err.message : String(err) });
    }
  },

  updateRagConfig: async (rag: RagConfig) => {
    try {
      const config = await tauriApi.updateRagConfig(rag);
      set({ config, lastError: null });
    } catch (err) {
      set({ lastError: err instanceof Error ? err.message : String(err) });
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
      set({ lastError: err instanceof Error ? err.message : String(err) });
    }
  },

  updateServerConfig: async (server: ServerLaunchConfig) => {
    try {
      const config = await tauriApi.updateServerConfig(server);
      set({ config, lastError: null });
    } catch (err) {
      set({ lastError: err instanceof Error ? err.message : String(err) });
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
    const preset =
      get().threeTierPreset ?? (await tauriApi.detectThreeTierPreset());
    if (!preset) {
      const lang = resolveLanguage(get().config?.ui.language);
      set({
        lastError: tr(
          lang,
          "3-Tier モデルファイルが見つかりません（llama-server.exe / メイン GGUF を確認してください）",
          "3-Tier model files not found (check llama-server.exe and main GGUF path).",
        ),
      });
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
      const currentRouter = get().config?.router;
      await get().setRouterConfig({
        enabled: true,
        apiUrl: `http://${preset.host || "127.0.0.1"}:${preset.routerPort ?? 1236}`,
        model: preset.routerAlias || "noahs-ark-router-126m",
        timeoutMs: currentRouter?.timeoutMs ?? 1500,
        codeDryMultiplier: currentRouter?.codeDryMultiplier ?? 0.8,
        autoEnableRag: currentRouter?.autoEnableRag ?? true,
        autoEnableAgent: currentRouter?.autoEnableAgent ?? true,
      });
    }
    await get().startLocalServer(mergedPreset);
    const lang = resolveLanguage(get().config?.ui.language);
    get().showToast(
      tr(
        lang,
        "3-Tier 自動起動を有効化し、サーバーを起動中...",
        "Enabled 3-Tier auto-start and starting local server...",
      ),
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
          `モデル「${alias}」を設定しました。設定 > ローカル推論から llama-server.exe を導入してください`,
          `Selected "${alias}". Install llama-server.exe in Settings > Local Runtime to start.`,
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
        `ローカル GGUF を「${alias}」へ切り替え・再起動中...`,
        `Hot-swapping local GGUF to "${alias}"...`,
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
      const msg = err instanceof Error ? err.message : String(err);
      set({ lastError: msg });
      get().showToast(msg, "info");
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
          "外部起動中の llama-server はアプリから再起動できません。外部プロセスを停止するか -WithVision 付きで起動してください",
          "Cannot restart an externally launched llama-server. Stop the external process first or restart it with --mmproj.",
        ),
        "info",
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
          "llama-server.exe またはメイン GGUF パスが未設定です",
          "llama-server.exe or Main GGUF Model Path is not configured.",
        ),
        "info",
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
          "現在のモデルに対応する Vision 用 mmproj (.gguf) が見つかりません。設定 > ローカル推論 (Model Hub) から対応ファイルを指定してください",
          "No compatible Vision mmproj (.gguf) found for the active model. Configure a matching mmproj in Settings > Local Runtime.",
        ),
        "info",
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
          "Vision (mmproj) を有効化してサーバーを再起動中...",
          "Enabling Vision (mmproj) and restarting local server...",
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
      const msg = err instanceof Error ? err.message : String(err);
      set({ lastError: msg });
      get().showToast(msg, "info");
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
              "3-Tier サーバー (9B + 126M) が準備完了しました",
              "3-Tier servers (9B + 126M) are ready",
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
      set({ lastError: err instanceof Error ? err.message : String(err) });
    }
  },

  abortCurrentSession: async () => {
    const { currentSession } = get();
    if (!currentSession) return;
    try {
      await tauriApi.abortSession(currentSession.id);
    } catch (err) {
      set({ lastError: err instanceof Error ? err.message : String(err) });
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
      const msg = err instanceof Error ? err.message : String(err);
      set({ compacting: false, lastError: msg });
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
      set({ lastError: err instanceof Error ? err.message : String(err) });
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
