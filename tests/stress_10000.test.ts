import { beforeEach, describe, expect, test } from "bun:test";
import {
  MAX_ATTACHMENTS_PER_MESSAGE,
  MAX_SINGLE_FILE_BYTES,
  composePromptWithAttachments,
  formatBytes,
  validateAttachmentCandidate,
  validateImageCandidate,
} from "../src/lib/attachments";
import {
  filterSessions,
  formatMetrics,
  formatSessionAsMarkdown,
  parseImportedSessionJson,
} from "../src/lib/exportMarkdown";
import { splitThinkBlocks } from "../src/lib/thinkParser";
import { estimateSessionContextTokens, estimateTokens } from "../src/lib/tokenEstimate";
import {
  mergeStreamingAfterTurnStart,
  useChatStore,
} from "../src/store/chatStore";
import type { AttachedFile, Session, SessionSummary } from "../src/types/llm";

/** 再現可能な軽量 Xorshift32 擬似乱数生成器 */
class Rng {
  private state: number;
  constructor(seed: number) {
    this.state = seed >>> 0 || 1;
  }
  next(): number {
    let x = this.state;
    x ^= x << 13;
    x ^= x >>> 17;
    x ^= x << 5;
    this.state = x >>> 0;
    return this.state;
  }
  range(max: number): number {
    return max <= 0 ? 0 : this.next() % max;
  }
  pick<T>(arr: readonly T[]): T {
    return arr[this.range(arr.length)];
  }
}

describe("Stress & Adversarial 5,500-case Frontend Suite", () => {
  beforeEach(() => {
    useChatStore.setState({
      streamingMessages: {},
      lastError: null,
      currentSession: null,
      compareResults: {
        left: { content: "", reasoning: "", isStreaming: false, error: null, metrics: null },
        right: { content: "", reasoning: "", isStreaming: false, error: null, metrics: null },
      },
    });
  });

  test("1,500 cases: splitThinkBlocks streaming convergence and malformed tag resilience", () => {
    const rng = new Rng(0x7111_BEEF);
    const fragments = [
      "<think>内部推論テスト</think>",
      "<THINK>大文字タグ</THINK>",
      "<think>未閉じの推論中テキスト",
      "</think>孤立閉じタグ",
      "通常の日本語回答🚀\n```ts\nconst x = '<think>';\n```",
      "<think></think>",
      "   \n\n  ",
      "A".repeat(200),
    ];

    let executed = 0;
    for (let i = 0; i < 1500; i++) {
      const count = 1 + rng.range(5);
      let raw = "";
      for (let j = 0; j < count; j++) {
        raw += rng.pick(fragments);
      }
      const existingReasoning = i % 3 === 0 ? "事前推論" : null;
      const res = splitThinkBlocks(raw, existingReasoning);

      expect(typeof res.content).toBe("string");
      expect(typeof res.isThinkingOpen).toBe("boolean");
      if (existingReasoning) {
        expect(res.reasoning).not.toBeNull();
      }
      // 閉じた <think>...</think> だけの単純ケースでは最終回答に <think> が残らない
      if (i < 300) {
        const clean = splitThinkBlocks(`<think>思考${i}</think>\n回答${i}`, null);
        expect(clean.reasoning).toBe(`思考${i}`);
        expect(clean.content).toBe(`回答${i}`);
        expect(clean.isThinkingOpen).toBe(false);
      }
      executed++;
    }
    expect(executed).toBe(1500);
  });

  test("1,500 cases: attachments validation boundaries, NaN/negative rejection, and markdown fence escaping", () => {
    const rng = new Rng(0xA77A_C400);
    let executed = 0;

    // 500 ケース: 不正サイズ（負数・NaN・Infinity・5GB 超・15点超）は必ず拒否
    const invalidSizes = [
      -1,
      -1024,
      Number.NaN,
      Number.POSITIVE_INFINITY,
      Number.NEGATIVE_INFINITY,
      MAX_SINGLE_FILE_BYTES + 1,
      MAX_SINGLE_FILE_BYTES * 2,
    ];
    for (let i = 0; i < 500; i++) {
      const badSize = rng.pick(invalidSizes);
      const err1 = validateAttachmentCandidate("bad.bin", badSize, 0, 0);
      expect(err1).not.toBeNull();
      const err2 = validateImageCandidate("bad.png", "image/png", badSize, 0, 0);
      expect(err2).not.toBeNull();
      executed++;
    }

    // 500 ケース: 15点境界＆合計5GB境界＆不正MIME
    for (let i = 0; i < 500; i++) {
      const count = rng.range(20);
      const total = rng.range(6) * 1024 * 1024 * 1024;
      const size = rng.range(2) * 1024 * 1024 * 1024;
      const err = validateAttachmentCandidate(`f${i}.txt`, size, total, count);
      const shouldFail =
        count >= MAX_ATTACHMENTS_PER_MESSAGE ||
        size > MAX_SINGLE_FILE_BYTES ||
        total + size > MAX_SINGLE_FILE_BYTES;
      if (shouldFail) {
        expect(err).not.toBeNull();
      } else {
        expect(err).toBeNull();
      }
      expect(typeof formatBytes(size)).toBe("string");
      executed++;
    }

    // 500 ケース: 任意長（3〜10連）バッククォートを含む添付でもフェンス脱出しないこと
    for (let i = 0; i < 500; i++) {
      const tickLen = 3 + rng.range(8); // 3..10 backticks
      const ticks = "`".repeat(tickLen);
      const file: AttachedFile = {
        id: `id-${i}`,
        name: "doc.md",
        size: 100,
        kind: "text",
        content: `before\n${ticks}ts\nconsole.log(${i});\n${ticks}\nafter`,
      };
      const composed = composePromptWithAttachments("確認して", [file]);
      const lines = composed.split("\n");
      const openFenceLine = lines.find((l) => l.startsWith("```")) ?? "";
      const fenceMatch = /^(`+)/.exec(openFenceLine);
      const outerLen = fenceMatch ? fenceMatch[1].length : 0;
      expect(outerLen).toBeGreaterThan(tickLen);
      executed++;
    }

    expect(executed).toBe(1500);
  });

  test("1,500 cases: chatStore concurrent stream events, stale messageId protection, and compare races", () => {
    const rng = new Rng(0xC4A7_5700);
    const sessionIds = Array.from({ length: 10 }, (_, i) => `sess-${i}`);
    let executed = 0;

    // 1,000 ケース: 10セッション並列のランダム SSE イベント＋古い messageId 到着の競合
    for (let i = 0; i < 1000; i++) {
      const store = useChatStore.getState();
      const sid = rng.pick(sessionIds);
      const mid = `msg-${rng.range(4)}`;
      const evType = rng.range(5);

      if (evType === 0) {
        store.handleStreamEvent({
          type: "chunk",
          sessionId: sid,
          messageId: mid,
          delta: `Δ${i}`,
        });
      } else if (evType === 1) {
        store.handleStreamEvent({
          type: "reasoning",
          sessionId: sid,
          messageId: mid,
          delta: `R${i}`,
        });
      } else if (evType === 2) {
        store.handleStreamEvent({
          type: "tool_activity",
          sessionId: sid,
          messageId: mid,
          record: {
            id: `call-${i}`,
            name: "read_file",
            arguments: '{"path":"README.md"}',
            result: "ok",
            ok: i % 2 === 0,
          },
        });
      } else if (evType === 3) {
        store.handleStreamEvent({
          type: "aborted",
          sessionId: sid,
          messageId: mid,
        });
      } else {
        store.handleStreamEvent({
          type: "error",
          sessionId: sid,
          messageId: mid,
          message: `err-${i}`,
        });
      }
      executed++;
    }

    // 250 ケース: 新ストリーム開始後に古い messageId の error/aborted が届いても新ストリームを消さないこと
    for (let i = 0; i < 250; i++) {
      useChatStore.setState({ streamingMessages: {}, lastError: null });
      const store = useChatStore.getState();
      const sid = `race-${i}`;
      store.handleStreamEvent({
        type: "chunk",
        sessionId: sid,
        messageId: "msg-new",
        delta: "新ストリーム本文",
      });
      // 古い世代の aborted / error が遅延到着
      store.handleStreamEvent({
        type: i % 2 === 0 ? "aborted" : "error",
        sessionId: sid,
        messageId: "msg-old",
        ...(i % 2 === 0 ? {} : { message: "stale error" }),
      } as never);

      const live = useChatStore.getState().streamingMessages[sid];
      expect(live).toBeDefined();
      expect(live?.id).toBe("msg-new");
      expect(live?.content).toBe("新ストリーム本文");
      executed++;
    }

    // 250 ケース: Compare スロットイベント（未知スロット防御含む）＋ mergeStreamingAfterTurnStart
    for (let i = 0; i < 250; i++) {
      const store = useChatStore.getState();
      if (i % 5 === 0) {
        // 未知スロットでもクラッシュしないこと
        store.handleCompareEvent({
          type: "chunk",
          slot: "unknown" as "left",
          delta: "x",
        });
      } else {
        const slot = i % 2 === 0 ? "left" : "right";
        store.handleCompareEvent({
          type: "chunk",
          slot,
          delta: "tok",
        });
      }
      const sess: Session = {
        id: `ms-${i}`,
        title: "T",
        model: "m",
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
        isStreaming: i % 2 === 0,
        pinned: false,
        temporary: false,
        createdAt: "2026-11-23T00:00:00Z",
      };
      const merged = mergeStreamingAfterTurnStart({}, sess.id, `a-${i}`, sess);
      expect(Boolean(merged[sess.id])).toBe(sess.isStreaming);
      executed++;
    }

    expect(executed).toBe(1500);
  });

  test("1,000 cases: exportMarkdown, adversarial JSON import, and token estimation fuzzing", () => {
    const rng = new Rng(0xE0F0_1000);
    let executed = 0;

    // 400 ケース: 不正 JSON / 非オブジェクト / messages 欠落は必ず例外送出
    const malformedJsons = [
      "",
      "null",
      "[]",
      "123",
      '"str"',
      "{}",
      '{"messages":"not-array"}',
      "{broken",
    ];
    for (let i = 0; i < 400; i++) {
      const raw = rng.pick(malformedJsons);
      expect(() => parseImportedSessionJson(raw)).toThrow();
      executed++;
    }

    // 300 ケース: 境界外パラメータ・prototype キー・不正型を含む JSON インポートが安全に正規化されること
    for (let i = 0; i < 300; i++) {
      const raw = JSON.stringify({
        id: i % 2 === 0 ? "s1" : 12345,
        title: i % 3 === 0 ? "テスト" : null,
        temporary: true,
        params: {
          temperature: i % 2 === 0 ? 9999 : -5,
          topP: 50,
          topK: 0,
          minP: -1,
          repeatPenalty: 99,
          maxTokens: -100,
        },
        messages: [
          { id: "m1", role: "hacker", content: `本文${i}`, reasoning: 42 },
          null,
          "bad-entry",
        ],
      });
      const parsed = parseImportedSessionJson(raw);
      expect(parsed.temporary).toBe(false);
      expect(parsed.params.temperature).toBeGreaterThanOrEqual(0);
      expect(parsed.params.temperature).toBeLessThanOrEqual(2);
      expect(parsed.params.topP).toBeGreaterThanOrEqual(0);
      expect(parsed.params.topP).toBeLessThanOrEqual(1);
      expect(parsed.params.topK).toBeNull();
      expect(parsed.params.minP).toBeNull();
      expect(parsed.params.repeatPenalty).toBeNull();
      expect(parsed.params.maxTokens === null || parsed.params.maxTokens >= 1).toBe(true);
      expect(parsed.messages).toHaveLength(1);
      expect(parsed.messages[0].role).toBe("user");
      const md = formatSessionAsMarkdown(parsed);
      expect(md).toContain(`本文${i}`);
      executed++;
    }

    // 300 ケース: tokenEstimate / filterSessions / formatMetrics の境界値
    const summaries: SessionSummary[] = [
      {
        id: "1",
        title: "Rust 開発",
        model: "qwen3.6",
        messageCount: 2,
        isStreaming: false,
        pinned: false,
        temporary: false,
        preview: "cargo clippy",
        createdAt: "2026-11-23T00:00:00Z",
      },
    ];
    for (let i = 0; i < 300; i++) {
      const txt = "日本語English123🚀".repeat(rng.range(30));
      const est = estimateTokens(txt);
      expect(est).toBeGreaterThanOrEqual(0);
      expect(Number.isFinite(est)).toBe(true);
      const total = estimateSessionContextTokens("sys", [], txt);
      expect(total).toBeGreaterThanOrEqual(est);
      const filtered = filterSessions(summaries, i % 2 === 0 ? "RUST" : "zzz");
      expect(filtered.length).toBe(i % 2 === 0 ? 1 : 0);
      const mStr = formatMetrics({
        ttftMs: rng.range(5000),
        durationMs: rng.range(10000),
        promptTokens: rng.range(2000),
        completionTokens: rng.range(2000),
        tokensPerSecond: rng.range(100),
      });
      expect(typeof mStr).toBe("string");
      executed++;
    }

    expect(executed).toBe(1000);
  });
});
