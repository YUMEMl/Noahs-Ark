import type {
  ChatMessage,
  ImageAttachment,
  MessageMetrics,
  PlanStep,
  PlanStepStatus,
  RagSourceHit,
  ReasoningEffort,
  RouteClass,
  RouteDecision,
  Session,
  SessionSummary,
  TaskProgress,
  ToolCallRecord,
} from "../types/llm";

/** セッション履歴を共有・保存しやすい Markdown 形式に整形する */
export function formatSessionAsMarkdown(session: Session): string {
  const lines: string[] = [
    `# ${session.title}`,
    "",
    `- **Model**: ${session.model || "default"}`,
    `- **Created**: ${session.createdAt}`,
    "",
    "---",
    "",
  ];

  for (const msg of session.messages) {
    const heading =
      msg.role === "user"
        ? "## User"
        : msg.role === "assistant"
          ? "## Assistant"
          : "## System";

    lines.push(heading, "");
    if (msg.reasoning) {
      lines.push(
        "<details>",
        "<summary>Thinking Process</summary>",
        "",
        msg.reasoning,
        "",
        "</details>",
        "",
      );
    }
    lines.push(msg.content, "", "---", "");
  }

  return lines.join("\n").trimEnd() + "\n";
}

/** パフォーマンスメトリクスをコンパクトな1行ラベルへ整形する */
export function formatMetrics(metrics: MessageMetrics | null | undefined): string {
  if (!metrics) return "";
  const parts: string[] = [];
  if (metrics.tokensPerSecond !== null && metrics.tokensPerSecond > 0) {
    parts.push(`${metrics.tokensPerSecond.toFixed(1)} tok/s`);
  }
  if (metrics.ttftMs !== null) {
    parts.push(`TTFT ${(metrics.ttftMs / 1000).toFixed(2)}s`);
  }
  if (metrics.completionTokens !== null) {
    parts.push(`${metrics.completionTokens} tok`);
  }
  if (
    typeof metrics.cachedTokens === "number" &&
    metrics.cachedTokens > 0 &&
    typeof metrics.promptTokens === "number" &&
    metrics.promptTokens > 0
  ) {
    const pct = Math.min(
      100,
      Math.round((metrics.cachedTokens / metrics.promptTokens) * 100),
    );
    parts.push(`KV ${pct}%`);
  }
  parts.push(`${(metrics.durationMs / 1000).toFixed(1)}s`);
  return parts.join(" · ");
}

/** サイドバーのセッション一覧を検索クエリで絞り込む */
export function filterSessions(
  sessions: SessionSummary[],
  query: string,
): SessionSummary[] {
  const q = query.trim().toLowerCase();
  if (!q) return sessions;
  return sessions.filter(
    (s) =>
      s.title.toLowerCase().includes(q) ||
      s.preview.toLowerCase().includes(q) ||
      s.model.toLowerCase().includes(q),
  );
}

/** ブラウザ / WebView 上でテキストファイルをダウンロード保存する */
export function triggerTextDownload(
  filename: string,
  content: string,
  mimeType: string,
): void {
  const blob = new Blob([content], { type: mimeType });
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = filename;
  document.body.appendChild(a);
  a.click();
  a.remove();
  URL.revokeObjectURL(url);
}

/** 取り込める JSON ファイルの大きさの上限。これを超えるファイルは読み込まない。 */
export const MAX_IMPORT_FILE_BYTES = 64 * 1024 * 1024;
/** 取り込むメッセージ数の上限（Rust 側の MAX_IMPORT_NODES と同じ）。超えた分は取り込まない。 */
export const MAX_IMPORT_NODES = 5_000;

/** 取り込む時刻を検証する。日時として読めて、今より先でなければそのまま返す。それ以外は今の時刻。 */
export function saneImportTimestamp(value: unknown, now: number = Date.now()): string {
  if (typeof value === "string" && value.length <= 40) {
    const t = Date.parse(value);
    if (Number.isFinite(t) && t <= now + 60_000) return value;
  }
  return new Date(now).toISOString();
}

/** JSON 文字列から Session インポートデータを検証・パースする */
export function parseImportedSessionJson(raw: string): Session {
  if (raw.length > MAX_IMPORT_FILE_BYTES) {
    throw new Error("Session JSON is larger than 64 MB");
  }
  const parsed: unknown = JSON.parse(raw);
  if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
    throw new Error("Invalid session JSON object");
  }
  const obj = parsed as Record<string, unknown>;
  if (!Array.isArray(obj.messages)) {
    throw new Error("Session JSON must contain a 'messages' array");
  }

  const numInRange = (
    v: unknown,
    min: number,
    max: number,
    fallback: number,
  ): number =>
    typeof v === "number" && Number.isFinite(v) && v >= min && v <= max
      ? v
      : fallback;

  const optNumInRange = (
    v: unknown,
    min: number,
    max: number,
  ): number | null =>
    typeof v === "number" && Number.isFinite(v) && v >= min && v <= max
      ? v
      : null;

  const VALID_ROUTES = new Set<RouteClass>([
    "chat",
    "code",
    "rag",
    "agent",
    "fallback",
  ]);
  const VALID_STEP_STATUS = new Set<PlanStepStatus>([
    "pending",
    "in_progress",
    "done",
    "failed",
    "skipped",
  ]);

  const parseRouteDecision = (rawRd: unknown): RouteDecision | null => {
    if (!rawRd || typeof rawRd !== "object" || Array.isArray(rawRd)) return null;
    const r = rawRd as Record<string, unknown>;
    if (typeof r.route !== "string" || !VALID_ROUTES.has(r.route as RouteClass)) {
      return null;
    }
    const overrides = Array.isArray(r.appliedOverrides)
      ? r.appliedOverrides
          .filter((x): x is string => typeof x === "string")
          .slice(0, 8)
          .map((s) => s.slice(0, 64))
      : [];
    return {
      route: r.route as RouteClass,
      latencyMs: numInRange(r.latencyMs, 0, 600_000, 0),
      appliedOverrides: overrides,
      fallbackReason:
        typeof r.fallbackReason === "string"
          ? r.fallbackReason.slice(0, 256)
          : null,
    };
  };

  const parseTaskProgress = (rawTp: unknown): TaskProgress | null => {
    if (!rawTp || typeof rawTp !== "object" || Array.isArray(rawTp)) return null;
    const tp = rawTp as Record<string, unknown>;
    const steps: PlanStep[] = Array.isArray(tp.steps)
      ? tp.steps
          .filter(
            (s): s is Record<string, unknown> =>
              Boolean(s && typeof s === "object" && !Array.isArray(s)),
          )
          .slice(0, 12)
          .map((s) => ({
            title: typeof s.title === "string" ? s.title.slice(0, 160) : "",
            status:
              typeof s.status === "string" &&
              VALID_STEP_STATUS.has(s.status as PlanStepStatus)
                ? (s.status as PlanStepStatus)
                : "pending",
          }))
          .filter((s) => s.title.length > 0)
      : [];
    const focus = typeof tp.focus === "string" ? tp.focus.slice(0, 200) : "";
    if (!focus && steps.length === 0) return null;
    return {
      focus,
      steps,
      autoGenerated:
        typeof tp.autoGenerated === "boolean" ? tp.autoGenerated : undefined,
    };
  };

  const parseMetrics = (rawM: unknown): MessageMetrics | null => {
    if (!rawM || typeof rawM !== "object" || Array.isArray(rawM)) return null;
    const m = rawM as Record<string, unknown>;
    if (typeof m.durationMs !== "number" || !Number.isFinite(m.durationMs)) {
      return null;
    }
    return {
      ttftMs: optNumInRange(m.ttftMs, 0, 600_000),
      durationMs: Math.max(0, m.durationMs),
      promptTokens: optNumInRange(m.promptTokens, 0, 10_000_000),
      completionTokens: optNumInRange(m.completionTokens, 0, 10_000_000),
      tokensPerSecond: optNumInRange(m.tokensPerSecond, 0, 100_000),
    };
  };

  const parseRagSources = (rawRs: unknown): RagSourceHit[] => {
    if (!Array.isArray(rawRs)) return [];
    return rawRs
      .filter(
        (x): x is Record<string, unknown> =>
          Boolean(x && typeof x === "object" && !Array.isArray(x)),
      )
      .slice(0, 20)
      .map((x) => ({
        docName: typeof x.docName === "string" ? x.docName : "doc",
        docPath: typeof x.docPath === "string" ? x.docPath : "",
        chunkIndex: Math.floor(numInRange(x.chunkIndex, 0, 1_000_000, 0)),
        score: numInRange(x.score, 0, 1000, 0),
        snippet: typeof x.snippet === "string" ? x.snippet.slice(0, 600) : "",
      }));
  };

  const parseToolCalls = (rawTc: unknown): ToolCallRecord[] => {
    if (!Array.isArray(rawTc)) return [];
    return rawTc
      .filter(
        (x): x is Record<string, unknown> =>
          Boolean(x && typeof x === "object" && !Array.isArray(x)),
      )
      .slice(0, 64)
      .map((x, idx) => ({
        id: typeof x.id === "string" ? x.id : `call_${idx}`,
        name: typeof x.name === "string" ? x.name : "tool",
        arguments:
          typeof x.arguments === "string" ? x.arguments.slice(0, 4000) : "{}",
        result: typeof x.result === "string" ? x.result.slice(0, 24_000) : "",
        ok: Boolean(x.ok),
      }));
  };

  // Rust の ImageAttachment::validate と同じ条件（形式・接頭辞・サイズ・枚数）で画像を残す
  const IMPORT_IMAGE_MIME = new Set([
    "image/png",
    "image/jpeg",
    "image/webp",
    "image/gif",
  ]);
  const parseImages = (v: unknown): ImageAttachment[] => {
    if (!Array.isArray(v)) return [];
    return v
      .filter((x): x is Record<string, unknown> =>
        Boolean(x && typeof x === "object" && !Array.isArray(x)),
      )
      .filter(
        (x) =>
          typeof x.mimeType === "string" &&
          IMPORT_IMAGE_MIME.has(x.mimeType) &&
          typeof x.dataUrl === "string" &&
          x.dataUrl.startsWith(`data:${x.mimeType};base64,`) &&
          x.dataUrl.length <= 28 * 1024 * 1024,
      )
      .slice(0, 60)
      .map((x) => ({
        name: typeof x.name === "string" ? x.name.slice(0, 255) : "image",
        mimeType: x.mimeType as string,
        dataUrl: x.dataUrl as string,
      }));
  };

  const mapNodes = (arr: unknown[]): ChatMessage[] =>
    arr
      .slice(0, MAX_IMPORT_NODES)
      .filter((m): m is Record<string, unknown> =>
        Boolean(m && typeof m === "object" && !Array.isArray(m)),
      )
      .map((m) => ({
        id: typeof m.id === "string" ? m.id : "",
        parentId: typeof m.parentId === "string" ? m.parentId : null,
        role: (m.role === "user" || m.role === "assistant" || m.role === "system"
          ? m.role
          : "user") as "user" | "assistant" | "system",
        content: typeof m.content === "string" ? m.content : "",
        reasoning: typeof m.reasoning === "string" ? m.reasoning : null,
        images: parseImages(m.images),
        metrics: parseMetrics(m.metrics),
        ragSources: parseRagSources(m.ragSources),
        toolCalls: parseToolCalls(m.toolCalls),
        taskProgress: parseTaskProgress(m.taskProgress),
        routeDecision: parseRouteDecision(m.routeDecision),
        createdAt: saneImportTimestamp(m.createdAt),
        siblingIndex: 0,
        siblingCount: 1,
        siblingIds: [],
      }));

  const rawParams =
    obj.params && typeof obj.params === "object" && !Array.isArray(obj.params)
      ? (obj.params as Record<string, unknown>)
      : null;

  return {
    id: typeof obj.id === "string" ? obj.id : "",
    title: typeof obj.title === "string" ? obj.title : "Imported Chat",
    model: typeof obj.model === "string" ? obj.model : "",
    params: rawParams
      ? {
          temperature: numInRange(rawParams.temperature, 0, 2, 0.7),
          topP: numInRange(rawParams.topP, 0, 1, 0.9),
          topK:
            optNumInRange(rawParams.topK, 1, 10000) !== null
              ? Math.floor(optNumInRange(rawParams.topK, 1, 10000)!)
              : null,
          minP: optNumInRange(rawParams.minP, 0, 1),
          typicalP: optNumInRange(rawParams.typicalP, 0.05, 1),
          repeatPenalty: optNumInRange(rawParams.repeatPenalty, 0.5, 3),
          repeatLastN:
            optNumInRange(rawParams.repeatLastN, -1, 65536) !== null
              ? Math.trunc(optNumInRange(rawParams.repeatLastN, -1, 65536)!)
              : null,
          presencePenalty: optNumInRange(rawParams.presencePenalty, -2, 2),
          frequencyPenalty: optNumInRange(rawParams.frequencyPenalty, -2, 2),
          mirostat:
            optNumInRange(rawParams.mirostat, 0, 2) !== null
              ? Math.trunc(optNumInRange(rawParams.mirostat, 0, 2)!)
              : null,
          mirostatTau: optNumInRange(rawParams.mirostatTau, 0, 20),
          mirostatEta: optNumInRange(rawParams.mirostatEta, 0, 2),
          dryMultiplier: optNumInRange(rawParams.dryMultiplier, 0, 5),
          dryBase: optNumInRange(rawParams.dryBase, 1, 4),
          dryAllowedLength:
            optNumInRange(rawParams.dryAllowedLength, 0, 64) !== null
              ? Math.floor(optNumInRange(rawParams.dryAllowedLength, 0, 64)!)
              : null,
          xtcProbability: optNumInRange(rawParams.xtcProbability, 0, 1),
          xtcThreshold: optNumInRange(rawParams.xtcThreshold, 0, 0.5),
          maxTokens:
            optNumInRange(rawParams.maxTokens, 1, 1_000_000) !== null
              ? Math.floor(optNumInRange(rawParams.maxTokens, 1, 1_000_000)!)
              : 2048,
          contextLimit:
            optNumInRange(rawParams.contextLimit, 512, 2_097_152) !== null
              ? Math.floor(optNumInRange(rawParams.contextLimit, 512, 2_097_152)!)
              : null,
          seed:
            typeof rawParams.seed === "number" && Number.isFinite(rawParams.seed)
              ? Math.trunc(rawParams.seed)
              : null,
          stop: Array.isArray(rawParams.stop)
            ? rawParams.stop
                .filter((s): s is string => typeof s === "string" && s.length > 0)
                .slice(0, 16)
            : [],
          reasoningEffort:
            rawParams.reasoningEffort === "low" ||
            rawParams.reasoningEffort === "medium" ||
            rawParams.reasoningEffort === "high"
              ? (rawParams.reasoningEffort as ReasoningEffort)
              : null,
          grammar:
            typeof rawParams.grammar === "string" ? rawParams.grammar : null,
        }
      : {
          temperature: 0.7,
          topP: 0.9,
          topK: null,
          minP: null,
          repeatPenalty: null,
          maxTokens: 2048,
          seed: null,
          grammar: null,
        },
    messages: mapNodes(obj.messages),
    nodes: Array.isArray(obj.nodes) ? mapNodes(obj.nodes) : undefined,
    activeLeafId:
      typeof obj.activeLeafId === "string" ? obj.activeLeafId : null,
    isStreaming: false,
    pinned: Boolean(obj.pinned),
    temporary: false,
    createdAt: saneImportTimestamp(obj.createdAt),
  };
}
