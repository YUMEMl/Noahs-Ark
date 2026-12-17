export type ReasoningEffort = "low" | "medium" | "high";

export interface ModelParams {
  temperature: number;
  topP: number;
  /** Local llama.cpp chat template control; null keeps the model template default. */
  enableThinking?: boolean | null;
  topK: number | null;
  minP: number | null;
  typicalP?: number | null;
  repeatPenalty: number | null;
  repeatLastN?: number | null;
  presencePenalty?: number | null;
  frequencyPenalty?: number | null;
  mirostat?: number | null;
  mirostatTau?: number | null;
  mirostatEta?: number | null;
  dryMultiplier?: number | null;
  dryBase?: number | null;
  dryAllowedLength?: number | null;
  xtcProbability?: number | null;
  xtcThreshold?: number | null;
  maxTokens: number | null;
  contextLimit?: number | null;
  seed: number | null;
  stop?: string[];
  reasoningEffort?: ReasoningEffort | null;
  grammar: string | null;
  responseFormatJsonSchema?: string | null;
}

export interface ParamPreset {
  id: string;
  name: string;
  description: string;
  params: ModelParams;
}

export interface SystemPromptPreset {
  id: string;
  name: string;
  content: string;
}

export type ThemeMode = "dark" | "midnight" | "light";
export type AccentMode = "monochrome" | "indigo" | "blue" | "emerald" | "amber";
export type FontSizeMode = "sm" | "md" | "lg";
export type LanguageMode = "ja" | "en";
export type PermissionLevel = "off" | "ask" | "auto_review" | "allow_all";
export type CommandRisk = "safe_read_only" | "needs_approval" | "high_risk";
export type VramProtectionLevel = "off" | "relaxed" | "balanced" | "strict";

export interface ShortcutMap {
  palette: string;
  newChat: string;
  toggleSidebar: string;
  toggleInspector: string;
  openSettings: string;
}

export const DEFAULT_SHORTCUTS: ShortcutMap = {
  palette: "k",
  newChat: "n",
  toggleSidebar: "b",
  toggleInspector: ".",
  openSettings: ",",
};

export interface ShellExecResult {
  command: string;
  exitCode: number;
  stdout: string;
  stderr: string;
  timedOut: boolean;
  risk: CommandRisk;
}

export interface UiPreferences {
  theme: ThemeMode;
  accent?: AccentMode;
  fontSize: FontSizeMode;
  language?: LanguageMode;
  languageConfigured?: boolean;
  sidebarCollapsed: boolean;
  rightDrawerOpen: boolean;
  showStatusBar?: boolean;
  sendOnEnter?: boolean;
  autoCollapseThink?: boolean;
  showCodeLineNumbers?: boolean;
  notifyOnComplete?: boolean;
  maskServerLogs?: boolean;
  autoCompact?: boolean;
  minimizeToTray?: boolean;
  shortcuts?: ShortcutMap;
}

export interface RagConfig {
  enabled: boolean;
  topK: number;
  minScore: number;
  disabledSources?: string[];
}

export interface RagSourceHit {
  docName: string;
  docPath: string;
  chunkIndex: number;
  score: number;
  snippet: string;
}

export interface RagSourceSummary {
  docPath: string;
  docName: string;
  chunkCount: number;
  updatedAt: string;
}

export interface RagIndexReport {
  filesIndexed: number;
  chunksCreated: number;
  skippedFiles: number;
}

export type SpeculativeMode =
  | "off"
  | "ngram"
  | "dflash"
  | "dflash_ngram"
  | "draft";

export interface ServerLaunchConfig {
  binaryPath: string;
  modelPath: string;
  host: string;
  port: number;
  ctxSize: number;
  gpuLayers: number;
  kvCacheType: string;
  flashAttn: boolean;
  autoStart?: boolean;
  autoStopOnExit?: boolean;
  modelAlias?: string;
  withVision?: boolean;
  mmprojPath?: string;
  launchRouter?: boolean;
  routerModelPath?: string;
  routerPort?: number;
  routerAlias?: string;
  routerCpuOnly?: boolean;
  routerMode?: boolean;
  modelsDir?: string;
  modelsMax?: number;
  modelsPresetPath?: string;
  sleepIdleSeconds?: number;
  specMode?: SpeculativeMode;
  specDraftModelPath?: string;
  specDraftNMax?: number;
  cacheReuse?: number;
}

export type ServerPhase = "stopped" | "starting" | "ready" | "error";

export interface ServerStatus {
  running: boolean;
  pid: number | null;
  url: string | null;
  logs: string[];
  phase?: ServerPhase;
  mainExternal?: boolean;
  routerRunning?: boolean;
  routerExternal?: boolean;
  routerPid?: number | null;
  routerUrl?: string | null;
  lastError?: string | null;
}

export interface EndpointProfile {
  id: string;
  name: string;
  apiUrl: string;
  apiKey: string;
  defaultModel: string;
}

export interface GgufModelEntry {
  name: string;
  path: string;
  sizeMb: number;
}

export interface MemoryItem {
  id: string;
  content: string;
  createdAt: string;
}

export interface ToolCallRecord {
  id: string;
  name: string;
  arguments: string;
  result: string;
  ok: boolean;
  diff?: string | null;
  checkpointId?: string | null;
  filePath?: string | null;
  reverted?: boolean;
}

export interface ArtifactPayload {
  title: string;
  language: string;
  code: string;
}

export type RouteClass = "chat" | "code" | "rag" | "agent" | "fallback";

export interface AutoRouterConfig {
  enabled: boolean;
  apiUrl: string;
  model: string;
  timeoutMs: number;
  codeDryMultiplier: number;
  autoEnableRag: boolean;
  autoEnableAgent: boolean;
}

export const DEFAULT_AUTO_ROUTER_CONFIG: AutoRouterConfig = {
  enabled: false,
  apiUrl: "http://127.0.0.1:1236",
  model: "noahs-ark-router-126m",
  timeoutMs: 1500,
  codeDryMultiplier: 0.8,
  autoEnableRag: true,
  autoEnableAgent: true,
};

export interface RouteDecision {
  route: RouteClass;
  latencyMs: number;
  appliedOverrides: string[];
  fallbackReason?: string | null;
}

export interface RouterTestResult {
  ok: boolean;
  route: RouteClass;
  latencyMs: number;
  rawOutput: string | null;
  error: string | null;
}

export interface McpServerConfig {
  id: string;
  name: string;
  command: string;
  args: string[];
  env: Record<string, string>;
  enabled: boolean;
}

export interface McpToolInfo {
  serverId: string;
  serverName: string;
  name: string;
  description: string;
  inputSchema: Record<string, unknown>;
}

export interface GgufMetadata {
  version: number;
  tensorCount: number;
  architecture: string;
  name: string;
  fileTypeLabel: string;
  blockCount: number;
  kvLayerCount?: number;
  contextLength: number;
  embeddingLength: number;
  headCount: number;
  headCountKv: number;
  keyLength: number;
  valueLength: number;
  hasChatTemplate: boolean;
  fileSizeBytes: number;
}

export interface VramFitReport {
  metadata: GgufMetadata;
  requestedCtx: number;
  kvCacheType: string;
  weightsGb: number;
  kvCacheGb: number;
  runtimeOverheadGb: number;
  totalVramGb: number;
  availableVramGb: number;
  fitStatus: "fits_comfortably" | "tight_fit" | "overflow";
  recommendedCtx: number;
  recommendedKvType: string;
  suggestedArgs: string;
}

export interface HubCatalogItem {
  id: string;
  name: string;
  role: "main" | "router" | "vision" | "draft" | string;
  quantization: string;
  sizeGb: number;
  minVramGb: number;
  filename: string;
  url: string;
  sha256: string | null;
  descriptionJa: string;
  descriptionEn: string;
}

export interface HfGgufFileEntry {
  id: string;
  filename: string;
  quantization: string;
  role: "main" | "router" | "vision" | "draft" | string;
  url: string;
}

export interface HfGgufRepoResult {
  repoId: string;
  downloads: number;
  likes: number;
  updatedAt: string;
  files: HfGgufFileEntry[];
}

export interface DownloadProgressEvent {
  id: string;
  filename: string;
  downloadedBytes: number;
  totalBytes: number;
  percent: number;
  phase:
    | "fetching"
    | "downloading"
    | "verifying"
    | "extracting"
    | "done"
    | "cancelled"
    | "error";
  savedPath: string | null;
  sha256: string | null;
  error: string | null;
}

export type RuntimeBackend = "cuda" | "vulkan" | "cpu";

export interface RuntimeAssetInfo {
  name: string;
  url: string;
  sizeBytes: number;
  sha256: string | null;
}

export interface RuntimeReleaseInfo {
  tag: string;
  publishedAt: string;
  htmlUrl: string;
  backend: RuntimeBackend | string;
  primaryAsset: RuntimeAssetInfo;
  cudartAsset: RuntimeAssetInfo | null;
}

export interface RuntimeInstallResult {
  tag: string;
  backend: RuntimeBackend | string;
  installDir: string;
  binaryPath: string;
  extractedFiles: string[];
  sha256: string;
}

export interface AppConfig {
  apiUrl: string;
  apiKey: string;
  defaultModel: string;
  systemPrompt: string;
  defaultParams: ModelParams;
  paramPresets?: ParamPreset[];
  promptPresets: SystemPromptPreset[];
  profiles: EndpointProfile[];
  ui: UiPreferences;
  rag: RagConfig;
  server: ServerLaunchConfig;
  permissionLevel: PermissionLevel;
  workspaceDir: string;
  agentMode: boolean;
  webSearchEnabled: boolean;
  router?: AutoRouterConfig;
  autoReviewCustomPrompt?: string;
  autoReviewExtraReadonlyPrefixes?: string[];
  vramProtection?: VramProtectionLevel;
  mcpServers?: McpServerConfig[];
  offlineMode?: boolean;
  /** Under the Offline Lock, allow servers on other devices of the local network. */
  offlineAllowLan?: boolean | null;
}

export interface MessageMetrics {
  ttftMs: number | null;
  durationMs: number;
  promptTokens: number | null;
  completionTokens: number | null;
  tokensPerSecond: number | null;
  thinkingMs?: number | null;
  cachedTokens?: number | null;
}

export type MessageRole = "system" | "user" | "assistant";

export interface ImageAttachment {
  name: string;
  mimeType: string;
  dataUrl: string;
}

export interface GpuTelemetry {
  name: string;
  vramUsedMb: number;
  vramTotalMb: number;
  utilizationPct: number;
  temperatureC: number;
}

export interface CommandApprovalRequest {
  requestId: string;
  sessionId: string;
  command: string;
  risk: CommandRisk;
  cwd: string | null;
}

export interface CompareSlotConfig {
  slot: "left" | "right";
  model: string;
  params: ModelParams;
  systemPrompt: string;
}

export type CompareStreamEvent =
  | { type: "chunk"; slot: "left" | "right"; delta: string }
  | { type: "reasoning"; slot: "left" | "right"; delta: string }
  | {
      type: "done";
      slot: "left" | "right";
      model: string;
      metrics: MessageMetrics | null;
    }
  | { type: "aborted"; slot: "left" | "right" }
  | { type: "error"; slot: "left" | "right"; message: string };

export type PlanStepStatus =
  | "pending"
  | "in_progress"
  | "done"
  | "failed"
  | "skipped";

export interface PlanStep {
  title: string;
  status: PlanStepStatus;
}

export interface TaskProgress {
  focus: string;
  steps: PlanStep[];
  autoGenerated?: boolean;
}

export interface ChatMessage {
  id: string;
  parentId: string | null;
  role: MessageRole;
  content: string;
  reasoning: string | null;
  images: ImageAttachment[];
  metrics: MessageMetrics | null;
  ragSources: RagSourceHit[];
  toolCalls?: ToolCallRecord[];
  taskProgress?: TaskProgress | null;
  routeDecision?: RouteDecision | null;
  createdAt: string;
  siblingIndex: number;
  siblingCount: number;
  siblingIds: string[];
}

export interface Session {
  id: string;
  title: string;
  model: string;
  params: ModelParams;
  messages: ChatMessage[];
  nodes?: ChatMessage[];
  activeLeafId?: string | null;
  isStreaming: boolean;
  pinned: boolean;
  archived?: boolean;
  temporary?: boolean;
  createdAt: string;
}

export interface SessionSummary {
  id: string;
  title: string;
  model: string;
  messageCount: number;
  isStreaming: boolean;
  pinned: boolean;
  archived?: boolean;
  temporary?: boolean;
  preview: string;
  createdAt: string;
  /** 最後にメッセージが付いた時刻（古いバックエンドでは無いことがある） */
  updatedAt?: string;
}

export interface ConnectionCheckResult {
  ok: boolean;
  latencyMs: number;
  modelCount: number;
  models: string[];
  error: string | null;
  serverCtxSize?: number | null;
  supportsVision?: boolean | null;
  isSleeping?: boolean | null;
}

export interface DiscoveredServer {
  label: string;
  apiUrl: string;
  latencyMs: number;
  models: string[];
  serverCtxSize?: number | null;
  supportsVision?: boolean | null;
  isSleeping?: boolean | null;
}

export interface DbStats {
  sessionCount: number;
  messageCount: number;
  ragChunkCount: number;
  dbSizeBytes: number;
}

export type StreamEvent =
  | {
      type: "chunk";
      sessionId: string;
      messageId: string;
      delta: string;
    }
  | {
      type: "reasoning";
      sessionId: string;
      messageId: string;
      delta: string;
    }
  | {
      type: "tool_activity";
      sessionId: string;
      messageId: string;
      record: ToolCallRecord;
    }
  | {
      type: "plan_update";
      sessionId: string;
      messageId: string;
      progress: TaskProgress;
    }
  | {
      type: "route_decision";
      sessionId: string;
      messageId: string;
      route: RouteClass;
      latencyMs: number;
      appliedOverrides: string[];
      fallbackReason: string | null;
    }
  | {
      type: "done";
      sessionId: string;
      messageId: string;
      model: string;
      finishReason: string | null;
      metrics: MessageMetrics | null;
    }
  | {
      type: "aborted";
      sessionId: string;
      messageId: string;
    }
  | {
      type: "error";
      sessionId: string;
      messageId: string;
      message: string;
    };

export interface AttachedFile {
  id: string;
  name: string;
  size: number;
  content: string;
  kind?: "text" | "video" | "binary";
  durationSec?: number;
  frames?: ImageAttachment[];
}

export interface AppUpdateInfo {
  currentVersion: string;
  latestVersion: string;
  latestTag: string;
  updateAvailable: boolean;
  installMode: "nsis" | "portable" | string;
  publishedAt: string;
  releaseUrl: string;
  releaseNotes: string;
  assetName: string | null;
  assetUrl: string | null;
  assetSizeBytes: number;
  assetSha256: string | null;
  signatureVerified?: boolean;
}

export interface AppUpdateProgressEvent {
  phase:
    | "checking"
    | "downloading"
    | "verifying"
    | "backing_up"
    | "installing"
    | "restarting"
    | "done"
    | "error"
    | string;
  downloadedBytes: number;
  totalBytes: number;
  percent: number;
  message: string;
  error: string | null;
}

export interface AppUpdateInstallResult {
  installedVersion: string;
  installMode: string;
  backupPath: string | null;
  sha256: string;
  restarting: boolean;
}

export const API_URL_PRESETS = [
  { label: "3-Tier 9B (1235)", url: "http://127.0.0.1:1235" },
  { label: "llama-server (8080)", url: "http://127.0.0.1:8080" },
  { label: "LM Studio (1234)", url: "http://127.0.0.1:1234" },
  { label: "Ollama (11434)", url: "http://127.0.0.1:11434" },
] as const;

export const GBNF_PRESETS = [
  {
    label: "なし（自由生成）",
    labelEn: "None (Free-form)",
    grammar: "",
  },
  {
    label: "JSON オブジェクト",
    labelEn: "JSON Object",
    grammar: [
      "root   ::= object",
      'value  ::= object | array | string | number | ("true" | "false" | "null") ws',
      'object ::= "{" ws ( string ":" ws value ("," ws string ":" ws value)* )? "}" ws',
      'array  ::= "[" ws ( value ("," ws value)* )? "]" ws',
      'string ::= "\\"" ( [^"\\\\\\x7F\\x00-\\x1F] | "\\\\" (["\\\\bfnrt] | "u" [0-9a-fA-F]{4}) )* "\\"" ws',
      'number ::= ("-"? ([0-9] | [1-9] [0-9]*)) ("." [0-9]+)? ([eE] [-+]? [0-9]+)? ws',
      "ws     ::= ([ \\t\\n] ws)?",
    ].join("\n"),
  },
  {
    label: "Yes / No 強制",
    labelEn: "Yes / No Only",
    grammar: 'root ::= ("yes" | "no")',
  },
] as const;
