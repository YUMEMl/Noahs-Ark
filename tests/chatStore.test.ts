import { beforeEach, describe, expect, test } from "bun:test";
import {
  mergeStreamingAfterTurnStart,
  useChatStore,
} from "../src/store/chatStore";
import type { Session } from "../src/types/llm";

describe("useChatStore stream event handling", () => {
  beforeEach(() => {
    useChatStore.setState({
      streamingMessages: {},
      lastError: null,
      currentSession: null,
    });
  });

  test("accumulates reasoning and content deltas independently per session", () => {
    const store = useChatStore.getState();

    store.handleStreamEvent({
      type: "reasoning",
      sessionId: "sess-a",
      messageId: "msg-1",
      delta: "思考1",
    });
    store.handleStreamEvent({
      type: "chunk",
      sessionId: "sess-a",
      messageId: "msg-1",
      delta: "こんに",
    });
    store.handleStreamEvent({
      type: "chunk",
      sessionId: "sess-b",
      messageId: "msg-2",
      delta: "別セッション",
    });
    store.handleStreamEvent({
      type: "chunk",
      sessionId: "sess-a",
      messageId: "msg-1",
      delta: "ちは",
    });

    const { streamingMessages } = useChatStore.getState();
    expect(streamingMessages["sess-a"]?.reasoning).toBe("思考1");
    expect(streamingMessages["sess-a"]?.content).toBe("こんにちは");
    expect(streamingMessages["sess-b"]?.content).toBe("別セッション");
  });

  test("clears streaming entry and records error message on error event", () => {
    const store = useChatStore.getState();

    store.handleStreamEvent({
      type: "chunk",
      sessionId: "sess-err",
      messageId: "msg-err",
      delta: "途中",
    });
    expect(useChatStore.getState().streamingMessages["sess-err"]).toBeDefined();

    store.handleStreamEvent({
      type: "error",
      sessionId: "sess-err",
      messageId: "msg-err",
      message: "Connection refused",
    });

    const state = useChatStore.getState();
    expect(state.streamingMessages["sess-err"]).toBeUndefined();
    expect(state.lastError).toBe("Connection refused");
  });

  test("clears streaming entry without setting error on aborted event", () => {
    const store = useChatStore.getState();

    store.handleStreamEvent({
      type: "chunk",
      sessionId: "sess-abort",
      messageId: "msg-abort",
      delta: "生成中",
    });
    store.handleStreamEvent({
      type: "aborted",
      sessionId: "sess-abort",
      messageId: "msg-abort",
    });

    const state = useChatStore.getState();
    expect(state.streamingMessages["sess-abort"]).toBeUndefined();
    expect(state.lastError).toBeNull();
  });

  test("appends local server logs up to bounded 250-line ring buffer", () => {
    useChatStore.setState({
      serverStatus: { running: true, pid: 1234, url: "http://127.0.0.1:8080", logs: [] },
    });
    const store = useChatStore.getState();
    for (let i = 0; i < 260; i++) {
      store.appendServerLog(`line-${i}`);
    }
    const logs = useChatStore.getState().serverStatus.logs;
    expect(logs).toHaveLength(250);
    expect(logs[0]).toBe("line-10");
    expect(logs[249]).toBe("line-259");
  });

  test("handles side-by-side compare stream events independently per slot", () => {
    const store = useChatStore.getState();
    store.handleCompareEvent({ type: "chunk", slot: "left", delta: "左の回答" });
    store.handleCompareEvent({ type: "chunk", slot: "right", delta: "右の回答" });
    store.handleCompareEvent({
      type: "done",
      slot: "left",
      model: "model-a",
      metrics: {
        ttftMs: 200,
        durationMs: 1200,
        promptTokens: 50,
        completionTokens: 40,
        tokensPerSecond: 40.0,
      },
    });

    const { compareResults } = useChatStore.getState();
    expect(compareResults.left.content).toBe("左の回答");
    expect(compareResults.left.metrics?.tokensPerSecond).toBe(40.0);
    expect(compareResults.right.content).toBe("右の回答");
  });

  test("mergeStreamingAfterTurnStart preserves already-received tokens and avoids reviving finished streams", () => {
    const baseSession: Session = {
      id: "s1",
      title: "Test",
      model: "qwen",
      params: {
        temperature: 0.7,
        topP: 0.9,
        topK: null,
        minP: null,
        repeatPenalty: null,
        maxTokens: 1024,
        seed: null,
        grammar: null,
      },
      messages: [],
      nodes: [],
      activeLeafId: null,
      isStreaming: true,
      pinned: false,
      temporary: false,
      createdAt: "2026-11-23T00:00:00Z",
    };

    // 先にチャンクが届いていた場合は上書きしない
    const existing = {
      s1: {
        id: "msg-fast",
        parentId: null,
        role: "assistant" as const,
        content: "先行受信トークン",
        reasoning: null,
        images: [],
        metrics: null,
        ragSources: [],
        toolCalls: [],
        createdAt: "2026-11-23T00:00:00Z",
        siblingIndex: 0,
        siblingCount: 1,
        siblingIds: ["msg-fast"],
      },
    };
    const preserved = mergeStreamingAfterTurnStart(
      existing,
      "s1",
      "msg-fast",
      baseSession,
    );
    expect(preserved.s1?.content).toBe("先行受信トークン");

    // すでにストリーミング終了済みの場合はスピナーを復活させない
    const finished = mergeStreamingAfterTurnStart(
      {},
      "s1",
      "msg-done",
      { ...baseSession, isStreaming: false },
    );
    expect(finished.s1).toBeUndefined();
  });

  test("accumulates tool_activity records on streaming message", () => {
    const store = useChatStore.getState();

    store.handleStreamEvent({
      type: "tool_activity",
      sessionId: "sess-agent",
      messageId: "msg-agent",
      record: {
        id: "call_1",
        name: "list_files",
        arguments: "{}",
        result: "Cargo.toml\nsrc/main.rs",
        ok: true,
      },
    });
    store.handleStreamEvent({
      type: "chunk",
      sessionId: "sess-agent",
      messageId: "msg-agent",
      delta: "ファイル一覧を確認しました。",
    });

    const msg = useChatStore.getState().streamingMessages["sess-agent"];
    expect(msg?.toolCalls).toHaveLength(1);
    expect(msg?.toolCalls?.[0]?.name).toBe("list_files");
    expect(msg?.content).toBe("ファイル一覧を確認しました。");
  });

  test("tracks live plan_update progress alongside chunks without clobbering across message generations", () => {
    const store = useChatStore.getState();

    store.handleStreamEvent({
      type: "plan_update",
      sessionId: "sess-plan",
      messageId: "msg-plan-1",
      progress: {
        focus: "コードベースを調査中...",
        autoGenerated: false,
        steps: [
          { title: "設定ファイルを調査", status: "done" },
          { title: "ライブ進捗 UI を実装", status: "in_progress" },
          { title: "全テスト実行", status: "pending" },
        ],
      },
    });
    store.handleStreamEvent({
      type: "chunk",
      sessionId: "sess-plan",
      messageId: "msg-plan-1",
      delta: "実装を進めています。",
    });

    const msg1 = useChatStore.getState().streamingMessages["sess-plan"];
    expect(msg1?.taskProgress?.focus).toBe("コードベースを調査中...");
    expect(msg1?.taskProgress?.steps).toHaveLength(3);
    expect(msg1?.taskProgress?.steps[1]?.status).toBe("in_progress");
    expect(msg1?.content).toBe("実装を進めています。");

    // 別世代 messageId が来たら古い taskProgress を混ぜずに切り替え
    store.handleStreamEvent({
      type: "plan_update",
      sessionId: "sess-plan",
      messageId: "msg-plan-2",
      progress: {
        focus: "新しいターンを開始",
        autoGenerated: true,
        steps: [{ title: "回答を生成", status: "in_progress" }],
      },
    });
    const msg2 = useChatStore.getState().streamingMessages["sess-plan"];
    expect(msg2?.id).toBe("msg-plan-2");
    expect(msg2?.content).toBe("");
    expect(msg2?.taskProgress?.steps).toHaveLength(1);
  });

  test("attaches route_decision to active streaming message and isolates generations across messageIds", () => {
    const store = useChatStore.getState();

    store.handleStreamEvent({
      type: "route_decision",
      sessionId: "sess-route",
      messageId: "msg-r1",
      route: "code",
      latencyMs: 22,
      appliedOverrides: ["DRY 0.8"],
      fallbackReason: null,
    });
    store.handleStreamEvent({
      type: "chunk",
      sessionId: "sess-route",
      messageId: "msg-r1",
      delta: "fn sum(xs: &[i32]) -> i32 { xs.iter().sum() }",
    });

    const msg1 = useChatStore.getState().streamingMessages["sess-route"];
    expect(msg1?.id).toBe("msg-r1");
    expect(msg1?.routeDecision?.route).toBe("code");
    expect(msg1?.routeDecision?.latencyMs).toBe(22);
    expect(msg1?.routeDecision?.appliedOverrides).toEqual(["DRY 0.8"]);
    expect(msg1?.content).toContain("fn sum");

    // 別世代 messageId の route_decision が来たら古い本文を混ぜずに新世代へ切替
    store.handleStreamEvent({
      type: "route_decision",
      sessionId: "sess-route",
      messageId: "msg-r2",
      route: "rag",
      latencyMs: 18,
      appliedOverrides: ["RAG"],
      fallbackReason: null,
    });
    // 古い世代 (msg-r1) の遅延 done が到着しても msg-r2 を消さない
    store.handleStreamEvent({
      type: "done",
      sessionId: "sess-route",
      messageId: "msg-r1",
      model: "mimo-9b-orpo",
      finishReason: "stop",
      metrics: null,
    });

    const msg2 = useChatStore.getState().streamingMessages["sess-route"];
    expect(msg2?.id).toBe("msg-r2");
    expect(msg2?.content).toBe("");
    expect(msg2?.routeDecision?.route).toBe("rag");
    expect(msg2?.routeDecision?.appliedOverrides).toEqual(["RAG"]);
  });
});
