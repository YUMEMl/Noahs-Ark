import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AppConfig,
  AppUpdateInfo,
  AppUpdateInstallResult,
  AppUpdateProgressEvent,
  AutoRouterConfig,
  CommandApprovalRequest,
  CommandRisk,
  CompareSlotConfig,
  CompareStreamEvent,
  ConnectionCheckResult,
  DbStats,
  DiscoveredServer,
  DownloadProgressEvent,
  EndpointProfile,
  GgufModelEntry,
  GpuTelemetry,
  HfGgufRepoResult,
  HubCatalogItem,
  ImageAttachment,
  McpServerConfig,
  McpToolInfo,
  MemoryItem,
  ModelParams,
  ParamPreset,
  PermissionLevel,
  RagConfig,
  RagIndexReport,
  RagSourceHit,
  RagSourceSummary,
  RouterTestResult,
  RuntimeBackend,
  RuntimeInstallResult,
  RuntimeReleaseInfo,
  ServerLaunchConfig,
  ServerStatus,
  Session,
  SessionSummary,
  ShellExecResult,
  StreamEvent,
  SystemPromptPreset,
  UiPreferences,
  VramFitReport,
  VramProtectionLevel,
} from "../types/llm";

export const STREAM_EVENT_NAME = "llm:stream";
export const COMPARE_STREAM_EVENT_NAME = "llm:compare-stream";
export const SERVER_LOG_EVENT_NAME = "llm:server-log";
export const SERVER_STATUS_EVENT_NAME = "llm:server-status";
export const DOWNLOAD_PROGRESS_EVENT_NAME = "llm:download-progress";
export const APP_UPDATE_PROGRESS_EVENT_NAME = "llm:app-update-progress";
export const COMMAND_APPROVAL_EVENT_NAME = "llm:command-approval";
export const COMMAND_APPROVAL_RESOLVED_EVENT_NAME = "llm:command-approval-resolved";
export const QUICK_ASK_EVENT_NAME = "llm:quick-ask";

export const tauriApi = {
  getConfig: () => invoke<AppConfig>("get_config"),
  setApiUrl: (apiUrl: string) => invoke<AppConfig>("set_api_url", { apiUrl }),
  setApiKey: (apiKey: string) => invoke<AppConfig>("set_api_key", { apiKey }),
  getModels: () => invoke<string[]>("get_models"),
  checkConnection: (apiUrl?: string, apiKey?: string) =>
    invoke<ConnectionCheckResult>("check_connection", { apiUrl, apiKey }),

  listSessions: () => invoke<SessionSummary[]>("list_sessions"),
  listArchivedSessions: () => invoke<SessionSummary[]>("list_archived_sessions"),
  archiveSession: (sessionId: string, archived: boolean) =>
    invoke<string>("archive_session", { sessionId, archived }),
  searchSessions: (query: string) =>
    invoke<SessionSummary[]>("search_sessions", { query }),
  getSession: (sessionId: string) =>
    invoke<Session>("get_session", { sessionId }),
  createSession: () => invoke<Session>("create_session"),
  createTemporarySession: () => invoke<Session>("create_temporary_session"),
  importSession: (session: Session) =>
    invoke<Session>("import_session", { session }),
  renameSession: (sessionId: string, title: string) =>
    invoke<Session>("rename_session", { sessionId, title }),
  togglePinSession: (sessionId: string) =>
    invoke<Session>("toggle_pin_session", { sessionId }),
  deleteSession: (sessionId: string) =>
    invoke<string>("delete_session", { sessionId }),
  clearSessionMessages: (sessionId: string) =>
    invoke<Session>("clear_session_messages", { sessionId }),
  deleteMessage: (sessionId: string, messageId: string) =>
    invoke<Session>("delete_message", { sessionId, messageId }),
  switchSession: (sessionId: string) =>
    invoke<Session>("switch_session", { sessionId }),
  switchBranch: (sessionId: string, targetMessageId: string) =>
    invoke<Session>("switch_branch", { sessionId, targetMessageId }),

  setModel: (modelName: string) => invoke<void>("set_model", { modelName }),
  updateParams: (params: ModelParams, sessionId?: string) =>
    invoke<void>("update_params", { params, sessionId }),
  setSystemPrompt: (systemPrompt: string) =>
    invoke<void>("set_system_prompt", { systemPrompt }),
  updatePromptPresets: (presets: SystemPromptPreset[]) =>
    invoke<AppConfig>("update_prompt_presets", { presets }),
  updateParamPresets: (presets: ParamPreset[]) =>
    invoke<AppConfig>("update_param_presets", { presets }),
  updateProfiles: (profiles: EndpointProfile[]) =>
    invoke<AppConfig>("update_profiles", { profiles }),
  scanGgufModels: (dir?: string) =>
    invoke<GgufModelEntry[]>("scan_gguf_models", { dir }),
  updateUiPreferences: (ui: UiPreferences) =>
    invoke<AppConfig>("update_ui_preferences", { ui }),

  // Local RAG
  updateRagConfig: (rag: RagConfig) =>
    invoke<AppConfig>("update_rag_config", { rag }),
  ragIndexPath: (path: string) => invoke<RagIndexReport>("rag_index_path", { path }),
  ragListSources: () => invoke<RagSourceSummary[]>("rag_list_sources"),
  ragDeleteSource: (docPath: string) =>
    invoke<void>("rag_delete_source", { docPath }),
  ragClearIndex: () => invoke<void>("rag_clear_index"),
  ragSearch: (query: string, topK?: number) =>
    invoke<RagSourceHit[]>("rag_search", { query, topK }),

  // Local llama-server launcher
  updateServerConfig: (server: ServerLaunchConfig) =>
    invoke<AppConfig>("update_server_config", { server }),
  detectThreeTierPreset: () =>
    invoke<ServerLaunchConfig | null>("detect_three_tier_preset"),
  startLocalServer: (config?: ServerLaunchConfig) =>
    invoke<ServerStatus>("start_local_server", { config }),
  stopLocalServer: () => invoke<ServerStatus>("stop_local_server"),
  getServerStatus: () => invoke<ServerStatus>("get_server_status"),
  /** 保存したサーバー設定が、動いているサーバーにまだ反映されていないか */
  getServerRestartPending: () => invoke<boolean>("get_server_restart_pending"),

  // Chat turns & Compare & GPU
  sendMessage: (
    sessionId: string,
    content: string,
    images: ImageAttachment[] = [],
  ) => invoke<string>("send_message", { sessionId, content, images }),
  runCompare: (
    prompt: string,
    images: ImageAttachment[],
    slots: CompareSlotConfig[],
  ) => invoke<void>("run_compare", { prompt, images, slots }),
  abortCompare: () => invoke<void>("abort_compare"),
  getGpuTelemetry: () => invoke<GpuTelemetry | null>("get_gpu_telemetry"),
  discoverLocalServers: () =>
    invoke<DiscoveredServer[]>("discover_local_servers"),
  getDbStats: () => invoke<DbStats>("get_db_stats"),
  vacuumDb: () => invoke<DbStats>("vacuum_db"),
  updatePermissionLevel: (permissionLevel: PermissionLevel) =>
    invoke<AppConfig>("update_permission_level", { permissionLevel }),
  updateAutoReviewConfig: (
    customPrompt: string,
    extraReadonlyPrefixes: string[],
  ) =>
    invoke<AppConfig>("update_auto_review_config", {
      customPrompt,
      extraReadonlyPrefixes,
    }),
  setVramProtection: (level: VramProtectionLevel) =>
    invoke<AppConfig>("set_vram_protection", { level }),
  setWorkspaceDir: (workspaceDir: string) =>
    invoke<AppConfig>("set_workspace_dir", { workspaceDir }),
  setAgentMode: (enabled: boolean) =>
    invoke<AppConfig>("set_agent_mode", { enabled }),
  setWebSearchEnabled: (enabled: boolean) =>
    invoke<AppConfig>("set_web_search_enabled", { enabled }),
  setOfflineMode: (enabled: boolean) =>
    invoke<AppConfig>("set_offline_mode", { enabled }),
  setOfflineAllowLan: (allowed: boolean) =>
    invoke<AppConfig>("set_offline_allow_lan", { allowed }),
  extractAttachmentDocumentText: (filename: string, base64Data: string) =>
    invoke<string>("extract_attachment_document_text", { filename, base64Data }),
  setRouterConfig: (router: AutoRouterConfig) =>
    invoke<AppConfig>("set_router_config", { router }),
  testRouterConnection: (router?: AutoRouterConfig, samplePrompt?: string) =>
    invoke<RouterTestResult>("test_router_connection", {
      router,
      samplePrompt,
    }),
  listWorkspaceFiles: () => invoke<string[]>("list_workspace_files"),
  readWorkspaceFile: (path: string) =>
    invoke<string>("read_workspace_file", { path }),
  listMemories: () => invoke<MemoryItem[]>("list_memories"),
  addMemory: (content: string) => invoke<MemoryItem>("add_memory", { content }),
  deleteMemory: (id: string) => invoke<void>("delete_memory", { id }),
  clearMemories: () => invoke<void>("clear_memories"),
  forkSessionFromMessage: (sessionId: string, messageId: string) =>
    invoke<Session>("fork_session_from_message", { sessionId, messageId }),
  classifyShellCommand: (command: string) =>
    invoke<CommandRisk>("classify_shell_command", { command }),
  // No approval flag: when approval is needed, Rust asks in its own approval window.
  executeShellCommand: (command: string, cwd?: string) =>
    invoke<ShellExecResult>("execute_shell_command", { command, cwd }),
  editMessageAndResend: (
    sessionId: string,
    messageId: string,
    content: string,
  ) =>
    invoke<string>("edit_message_and_resend", {
      sessionId,
      messageId,
      content,
    }),
  regenerateLastResponse: (sessionId: string) =>
    invoke<string>("regenerate_last_response", { sessionId }),
  abortSession: (sessionId: string) =>
    invoke<void>("abort_session", { sessionId }),
  revertFileCheckpoint: (checkpointId: string) =>
    invoke<string>("revert_file_checkpoint", { checkpointId }),
  compactSession: (sessionId: string, keepRecent?: number) =>
    invoke<Session>("compact_session", { sessionId, keepRecent }),
  inspectGguf: (
    target: string,
    requestedCtx?: number,
    kvCacheType?: string,
    availableVramGb?: number,
  ) =>
    invoke<VramFitReport>("inspect_gguf", {
      target,
      requestedCtx,
      kvCacheType,
      availableVramGb,
    }),
  getHubCatalog: () => invoke<HubCatalogItem[]>("get_hub_catalog"),
  openExternalUrl: (url: string) => invoke<void>("open_external_url", { url }),
  /** PNG bytes go as the raw request body; Rust shows the Save dialog itself. */
  saveImageFile: (png: Uint8Array, suggestedName: string) =>
    invoke<boolean>("save_image_file", png, {
      headers: { "x-file-name": encodeURIComponent(suggestedName) },
    }),
  searchHfGgufModels: (query: string, limit?: number) =>
    invoke<HfGgufRepoResult[]>("search_hf_gguf_models", { query, limit }),
  captureScreenImage: (hideWindow = true) =>
    invoke<ImageAttachment>("capture_screen_image", { hideWindow }),
  downloadHubModel: (params: {
    id: string;
    url: string;
    filename: string;
    destDir?: string;
    expectedSha256?: string;
  }) => invoke<string>("download_hub_model", params),
  cancelHubDownload: (id: string) =>
    invoke<boolean>("cancel_hub_download", { id }),
  checkLlamaRuntimeRelease: (backend: RuntimeBackend) =>
    invoke<RuntimeReleaseInfo>("check_llama_runtime_release", { backend }),
  installLlamaRuntime: (backend: RuntimeBackend) =>
    invoke<RuntimeInstallResult>("install_llama_runtime", { backend }),
  checkAppUpdate: () => invoke<AppUpdateInfo>("check_app_update"),
  installAppUpdate: () => invoke<AppUpdateInstallResult>("install_app_update"),
  updateMcpServers: (servers: McpServerConfig[]) =>
    invoke<AppConfig>("update_mcp_servers", { servers }),
  mcpListTools: (serverId: string) =>
    invoke<McpToolInfo[]>("mcp_list_tools", { serverId }),
  mcpCallTool: (
    serverId: string,
    toolName: string,
    args: Record<string, unknown>,
  ) =>
    invoke<string>("mcp_call_tool", {
      serverId,
      toolName,
      arguments: args,
    }),
  // Where the composer is (CSS px in the main window), so approval windows open just
  // above it. Only used for placement; it cannot answer an approval.
  setComposerAnchor: (left: number, top: number, width: number) =>
    invoke<void>("set_composer_anchor", { left, top, width }),
  // The page can only decline; approving happens in the approval window Rust opens.
  denyCommandApproval: (requestId: string) =>
    invoke<boolean>("respond_command_approval", { requestId, approved: false }),

  onCommandApprovalResolved: (
    handler: (requestId: string) => void,
  ): Promise<UnlistenFn> =>
    listen<string>(COMMAND_APPROVAL_RESOLVED_EVENT_NAME, (ev) => {
      handler(ev.payload);
    }),

  onCommandApproval: (
    handler: (req: CommandApprovalRequest) => void,
  ): Promise<UnlistenFn> =>
    listen<CommandApprovalRequest>(COMMAND_APPROVAL_EVENT_NAME, (ev) => {
      handler(ev.payload);
    }),

  onStreamEvent: (handler: (event: StreamEvent) => void): Promise<UnlistenFn> =>
    listen<StreamEvent>(STREAM_EVENT_NAME, (ev) => {
      handler(ev.payload);
    }),

  onCompareStreamEvent: (
    handler: (event: CompareStreamEvent) => void,
  ): Promise<UnlistenFn> =>
    listen<CompareStreamEvent>(COMPARE_STREAM_EVENT_NAME, (ev) => {
      handler(ev.payload);
    }),

  onServerLog: (handler: (line: string) => void): Promise<UnlistenFn> =>
    listen<string>(SERVER_LOG_EVENT_NAME, (ev) => {
      handler(ev.payload);
    }),

  onServerStatus: (handler: (status: ServerStatus) => void): Promise<UnlistenFn> =>
    listen<ServerStatus>(SERVER_STATUS_EVENT_NAME, (ev) => {
      handler(ev.payload);
    }),

  onDownloadProgress: (
    handler: (event: DownloadProgressEvent) => void,
  ): Promise<UnlistenFn> =>
    listen<DownloadProgressEvent>(DOWNLOAD_PROGRESS_EVENT_NAME, (ev) => {
      handler(ev.payload);
    }),

  onAppUpdateProgress: (
    handler: (event: AppUpdateProgressEvent) => void,
  ): Promise<UnlistenFn> =>
    listen<AppUpdateProgressEvent>(APP_UPDATE_PROGRESS_EVENT_NAME, (ev) => {
      handler(ev.payload);
    }),

  onQuickAsk: (handler: () => void): Promise<UnlistenFn> =>
    listen(QUICK_ASK_EVENT_NAME, () => {
      handler();
    }),
};
