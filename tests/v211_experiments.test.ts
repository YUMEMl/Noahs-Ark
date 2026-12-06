import { describe, expect, test } from "bun:test";
import {
  MAX_ATTACHMENTS_PER_MESSAGE,
  MAX_SINGLE_FILE_BYTES,
  validateAttachmentCandidate,
  validateImageCandidate,
} from "../src/lib/attachments";
import {
  buildClaudeCodeBridgeSnippets,
  escapePosixSingleQuoted,
  escapePowerShellSingleQuoted,
  normalizeBridgeBaseUrl,
  notifyTurnCompletedIfBackground,
  shouldAutoCompactBeforeSend,
} from "../src/lib/settingsUtils";
import { useChatStore } from "../src/store/chatStore";
import { GBNF_PRESETS } from "../src/types/llm";

const JP_RE = /[\u3040-\u309F\u30A0-\u30FF\u4E00-\u9FFF]/;

describe("v2.11.0 Multi-Pattern Experiments: Claude Code Bridge escaping & host normalization", () => {
  test("normalizes wildcard bind hosts (0.0.0.0, ::, [::]) and IPv6 addresses into connectable client URLs", () => {
    expect(normalizeBridgeBaseUrl("http://0.0.0.0:1235/", "0.0.0.0", 1235)).toBe(
      "http://127.0.0.1:1235",
    );
    expect(normalizeBridgeBaseUrl(null, "0.0.0.0", 8080)).toBe(
      "http://127.0.0.1:8080",
    );
    expect(normalizeBridgeBaseUrl("http://[::]:1235///", "::", 1235)).toBe(
      "http://[::1]:1235",
    );
    expect(normalizeBridgeBaseUrl(undefined, "::", 1235)).toBe(
      "http://[::1]:1235",
    );
    expect(normalizeBridgeBaseUrl(undefined, "[::]", 1235)).toBe(
      "http://[::1]:1235",
    );
    expect(normalizeBridgeBaseUrl(undefined, "::1", 8080)).toBe(
      "http://[::1]:8080",
    );
    expect(normalizeBridgeBaseUrl(undefined, "127.0.0.1", 0)).toBe(
      "http://127.0.0.1:1235",
    );
    expect(normalizeBridgeBaseUrl(undefined, "127.0.0.1", 99999)).toBe(
      "http://127.0.0.1:1235",
    );
    expect(normalizeBridgeBaseUrl("http://192.168.1.50:1235/", null, null)).toBe(
      "http://192.168.1.50:1235",
    );
  });

  test("neutralizes shell metacharacters, subshells, env expansion, smart quotes, and newlines in PowerShell & Bash", () => {
    const adversarialModels = [
      `model"; rm -rf / #`,
      `$(whoami)`,
      "`id`",
      `$env:AWS_SECRET_ACCESS_KEY`,
      `O'Reilly's-9B`,
      `smart\u2019; calc.exe; \u2018`,
      `multi\nInvoke-Expression evil`,
      `crlf\r\ncurl evil.test`,
      `null\0byte-model`,
      `ノアの箱舟 9B (Q4_K_M)`,
    ];

    for (const rawModel of adversarialModels) {
      const res = buildClaudeCodeBridgeSnippets({
        serverUrl: "http://0.0.0.0:1235/",
        model: rawModel,
      });

      expect(res.baseUrl).toBe("http://127.0.0.1:1235");

      // Both snippets must stay strictly 4 lines (no newline injection)
      const psLines = res.powershell.split("\n");
      const shLines = res.bash.split("\n");
      expect(psLines.length).toBe(4);
      expect(shLines.length).toBe(4);
      expect(psLines[0]).toBe("$env:ANTHROPIC_BASE_URL='http://127.0.0.1:1235'");
      expect(shLines[0]).toBe("export ANTHROPIC_BASE_URL='http://127.0.0.1:1235'");
      expect(psLines[3]).toBe("claude");
      expect(shLines[3]).toBe("claude");

      // Model assignments must be strictly single-quoted literals with zero NUL bytes
      const psVal = psLines[2].slice("$env:ANTHROPIC_MODEL=".length);
      const shVal = shLines[2].slice("export ANTHROPIC_MODEL=".length);
      expect(psVal.startsWith("'")).toBe(true);
      expect(psVal.endsWith("'")).toBe(true);
      expect(shVal.startsWith("'")).toBe(true);
      expect(shVal.endsWith("'")).toBe(true);
      expect(psVal.includes("\0")).toBe(false);
      expect(shVal.includes("\0")).toBe(false);
      // PowerShell 5.1 curly single-quote breakout must be neutralized
      expect(/[\u2018\u2019\u201a\u201b]/.test(psVal)).toBe(false);
    }

    // Direct escaping spot checks
    expect(escapePowerShellSingleQuoted("a'b\u2019c")).toBe("'a''b''c'");
    expect(escapePosixSingleQuoted("a'b")).toBe("'a'\\''b'");
    expect(
      buildClaudeCodeBridgeSnippets({ serverUrl: null, host: "", port: 1235, model: "  \n " })
        .model,
    ).toBe("noahs-ark-9b");
  });
});

describe("v2.11.0 Multi-Pattern Experiments: Complete .ts EN/JA i18n & Brand Unification", () => {
  test("every validateImageCandidate and validateAttachmentCandidate error branch returns pure English when lang='en' and Japanese when lang='ja'", () => {
    const imageCases: [string, string, number, number, number][] = [
      ["bad.png", "image/png", -1, 0, 0],
      ["bad.png", "image/png", Number.NaN, 0, 0],
      ["bad.png", "image/png", 100, -1, 0],
      ["bad.png", "image/png", 100, 0, -5],
      ["bad.png", "image/png", 100, MAX_ATTACHMENTS_PER_MESSAGE, 0],
      ["vec.svg", "image/svg+xml", 100, 0, 0],
      ["huge.png", "image/png", MAX_SINGLE_FILE_BYTES + 1, 0, 0],
      ["sum.png", "image/png", 1024, 1, MAX_SINGLE_FILE_BYTES],
    ];

    for (const [name, mime, size, count, total] of imageCases) {
      const enMsg = validateImageCandidate(name, mime, size, count, total, "en");
      const jaMsg = validateImageCandidate(name, mime, size, count, total, "ja");
      expect(enMsg).not.toBeNull();
      expect(jaMsg).not.toBeNull();
      expect(JP_RE.test(enMsg!)).toBe(false);
      expect(JP_RE.test(jaMsg!)).toBe(true);
    }

    const fileCases: [string, number, number, number][] = [
      ["bad.txt", -1, 0, 0],
      ["bad.txt", Number.POSITIVE_INFINITY, 0, 0],
      ["bad.txt", 100, 0, -1],
      ["bad.txt", 100, -10, 0],
      ["bad.txt", 100, 0, MAX_ATTACHMENTS_PER_MESSAGE],
      ["huge.bin", MAX_SINGLE_FILE_BYTES + 1024, 0, 0],
      ["sum.bin", 2048, MAX_SINGLE_FILE_BYTES, 1],
    ];

    for (const [name, size, total, count] of fileCases) {
      const enMsg = validateAttachmentCandidate(name, size, total, count, "en");
      const jaMsg = validateAttachmentCandidate(name, size, total, count, "ja");
      expect(enMsg).not.toBeNull();
      expect(jaMsg).not.toBeNull();
      expect(JP_RE.test(enMsg!)).toBe(false);
      expect(JP_RE.test(jaMsg!)).toBe(true);
    }

    // Valid inputs still pass in both languages
    expect(validateImageCandidate("ok.png", "image/png", 512, 0, 0, "en")).toBeNull();
    expect(validateAttachmentCandidate("ok.rs", 512, 0, 0, "en")).toBeNull();
  });

  test("GBNF_PRESETS provides non-empty English labelEn without Japanese leaks", () => {
    expect(GBNF_PRESETS.length).toBeGreaterThanOrEqual(3);
    for (const preset of GBNF_PRESETS) {
      expect(preset.label.trim().length).toBeGreaterThan(0);
      expect(preset.labelEn.trim().length).toBeGreaterThan(0);
      expect(JP_RE.test(preset.labelEn)).toBe(false);
    }
  });

  test("notifyTurnCompletedIfBackground uses Noah's Ark brand and respects ja/en languages and foreground guard", () => {
    const fired: { title: string; body: string }[] = [];
    class FakeNotification {
      static permission: NotificationPermission = "granted";
      constructor(title: string, opts?: NotificationOptions) {
        fired.push({ title, body: opts?.body ?? "" });
      }
    }

    const origDoc = globalThis.document;
    const origWin = globalThis.window;
    try {
      (globalThis as unknown as { document: unknown }).document = {
        hidden: true,
        title: "Noah's Ark",
        hasFocus: () => false,
      };
      (globalThis as unknown as { window: unknown }).window = {
        Notification: FakeNotification,
        addEventListener: () => {},
        removeEventListener: () => {},
      };

      expect(notifyTurnCompletedIfBackground(true, "設計相談", "ja")).toBe(true);
      expect(notifyTurnCompletedIfBackground(true, "Architecture Review", "en")).toBe(true);
      expect(notifyTurnCompletedIfBackground(true, "   ", "en")).toBe(true);

      expect(fired.length).toBe(3);
      expect(fired[0].title).toBe("Noah's Ark — 応答完了");
      expect(fired[0].body).toContain("設計相談");
      expect(fired[0].title).not.toContain("LLM Desktop");

      expect(fired[1].title).toBe("Noah's Ark — Response complete");
      expect(fired[1].body).toBe('"Architecture Review" finished responding');
      expect(JP_RE.test(fired[1].title)).toBe(false);
      expect(JP_RE.test(fired[1].body)).toBe(false);

      expect(fired[2].body).toBe("Response complete");

      // Foreground window must NOT trigger notification
      (globalThis as unknown as { document: unknown }).document = {
        hidden: false,
        title: "Noah's Ark",
        hasFocus: () => true,
      };
      expect(notifyTurnCompletedIfBackground(true, "Active Chat", "en")).toBe(false);
      expect(fired.length).toBe(3);
    } finally {
      (globalThis as unknown as { document: unknown }).document = origDoc;
      (globalThis as unknown as { window: unknown }).window = origWin;
    }
  });
});

describe("v2.11.0 Multi-Pattern Experiments: Auto-Compaction Guards & Concurrency Locks", () => {
  test("shouldAutoCompactBeforeSend enforces exact 78% threshold, offline guard, message count, and compacting lock", () => {
    const base = {
      autoCompactEnabled: true,
      compacting: false,
      connectionStatus: "connected" as const,
      messageCount: 6,
      estimatedTokens: Math.floor(8192 * 0.78), // 6389
      ctxLimit: 8192,
    };

    expect(shouldAutoCompactBeforeSend(base)).toBe(true);
    expect(shouldAutoCompactBeforeSend({ ...base, estimatedTokens: 6388 })).toBe(false);
    expect(shouldAutoCompactBeforeSend({ ...base, autoCompactEnabled: false })).toBe(false);
    expect(shouldAutoCompactBeforeSend({ ...base, autoCompactEnabled: undefined })).toBe(false);
    expect(shouldAutoCompactBeforeSend({ ...base, compacting: true })).toBe(false);
    expect(shouldAutoCompactBeforeSend({ ...base, connectionStatus: "error" })).toBe(false);
    expect(shouldAutoCompactBeforeSend({ ...base, connectionStatus: "idle" })).toBe(true);
    expect(shouldAutoCompactBeforeSend({ ...base, messageCount: 5 })).toBe(false);
    expect(shouldAutoCompactBeforeSend({ ...base, ctxLimit: 0 })).toBe(false);
    expect(shouldAutoCompactBeforeSend({ ...base, ctxLimit: Number.NaN })).toBe(false);
  });

  test("chatStore.compactSession refuses compaction while streamingMessages entry is active or compacting is locked", async () => {
    const prev = useChatStore.getState();
    const fakeSession = {
      id: "s-race",
      title: "Race Test",
      createdAt: 1,
      updatedAt: 1,
      model: "noahs-ark-9b",
      params: { temperature: 0.7, topP: 0.9 },
      messages: [],
      isStreaming: false,
    };

    useChatStore.setState({
      currentSession: fakeSession,
      compacting: false,
      streamingMessages: {
        "s-race": {
          id: "m-live",
          role: "assistant",
          content: "streaming...",
          timestamp: 2,
        },
      },
    });
    expect(await useChatStore.getState().compactSession(4)).toBe(false);

    useChatStore.setState({
      currentSession: fakeSession,
      compacting: true,
      streamingMessages: {},
    });
    expect(await useChatStore.getState().compactSession(4)).toBe(false);

    useChatStore.setState({
      currentSession: prev.currentSession,
      compacting: false,
      streamingMessages: {},
    });
  });
});
