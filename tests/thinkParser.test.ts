import { describe, expect, test } from "bun:test";
import { splitThinkBlocks, stripRawToolCallTags } from "../src/lib/thinkParser";

describe("splitThinkBlocks", () => {
  test("extracts completed <think> block into reasoning and leaves clean answer", () => {
    const res = splitThinkBlocks(
      "<think>まず手順を整理する。</think>\n\nこれが最終回答です。",
      null,
    );
    expect(res.reasoning).toBe("まず手順を整理する。");
    expect(res.content).toBe("これが最終回答です。");
    expect(res.isThinkingOpen).toBe(false);
  });

  test("handles unclosed <think> block during live streaming", () => {
    const res = splitThinkBlocks("<think>推論中...", null);
    expect(res.reasoning).toBe("推論中...");
    expect(res.content).toBe("");
    expect(res.isThinkingOpen).toBe(true);
  });

  test("merges existing SSE reasoning with inline think blocks", () => {
    const res = splitThinkBlocks(
      "<think>補足思考</think>結論",
      "SSE思考",
    );
    expect(res.reasoning).toBe("SSE思考\n\n補足思考");
    expect(res.content).toBe("結論");
  });

  test("returns plain text untouched when no think tags exist", () => {
    const res = splitThinkBlocks("通常の応答テキスト", null);
    expect(res.reasoning).toBeNull();
    expect(res.content).toBe("通常の応答テキスト");
    expect(res.isThinkingOpen).toBe(false);
  });

  test("handles orphan leading </think> when chat template pre-injects <think>", () => {
    const res = splitThinkBlocks(
      "Step 1: analyze prompt.\n</think>\n\nFinal clean answer.",
      null,
    );
    expect(res.reasoning).toBe("Step 1: analyze prompt.");
    expect(res.content).toBe("Final clean answer.");
    expect(res.isThinkingOpen).toBe(false);
  });

  test("handles <thought> and case-insensitive <THINK> blocks", () => {
    const res = splitThinkBlocks(
      "<thought>Gemma style thought</thought>\nAnswer A <THINK>Extra</THINK> B",
      null,
    );
    expect(res.reasoning).toBe("Gemma style thought\n\nExtra");
    expect(res.content).toBe("Answer A  B");
    expect(res.isThinkingOpen).toBe(false);
  });

  test("strips raw <tool_call> tags (closed, unclosed, and orphan) from visible content", () => {
    const raw =
      "<think>計画</think>要約です。\n<tool_call><function=run_command><parameter=command>dir</parameter></function></tool_call>";
    const res = splitThinkBlocks(raw, null);
    expect(res.reasoning).toBe("計画");
    expect(res.content).toBe("要約です。");
    expect(res.content).not.toContain("<tool_call");

    expect(
      stripRawToolCallTags("途中<tool_call><function=read_file>"),
    ).toBe("途中");
    expect(
      stripRawToolCallTags("余剰</tool_call>テキスト"),
    ).toBe("余剰テキスト");
  });
});
