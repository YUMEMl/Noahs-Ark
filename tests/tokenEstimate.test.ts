import { describe, expect, test } from "bun:test";
import {
  estimateSessionContextTokens,
  estimateTokens,
} from "../src/lib/tokenEstimate";
import type { ChatMessage } from "../src/types/llm";

describe("tokenEstimate", () => {
  test("estimates ASCII and Japanese tokens reasonably", () => {
    expect(estimateTokens("")).toBe(0);
    expect(estimateTokens("hello world test")).toBe(4);
    expect(estimateTokens("日本語のトークン数を概算する")).toBeGreaterThanOrEqual(
      10,
    );
  });

  test("sums system prompt, message history, and current draft", () => {
    const msgs: ChatMessage[] = [
      {
        id: "m1",
        parentId: null,
        role: "user",
        content: "Rust Tauri 2",
        reasoning: null,
        images: [],
        metrics: null,
        ragSources: [],
        createdAt: "",
        siblingIndex: 0,
        siblingCount: 1,
        siblingIds: ["m1"],
      },
    ];
    const total = estimateSessionContextTokens("You are helpful.", msgs, "next");
    expect(total).toBeGreaterThan(8);
  });
});
