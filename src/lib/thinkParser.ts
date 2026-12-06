export interface ParsedMessageContent {
  reasoning: string | null;
  content: string;
  isThinkingOpen: boolean;
}

const THINK_PAIRS = [
  { open: "<think>", close: "</think>" },
  { open: "<thought>", close: "</thought>" },
] as const;

/**
 * 本文へ万一紛れ込んだ生の `<tool_call>...</tool_call>`（未閉じ・孤立閉じタグ含む）を
 * フロント描画層でも確実に除去する防御サニタイザ。
 */
export function stripRawToolCallTags(raw: string): string {
  if (!raw) return "";
  if (!raw.toLowerCase().includes("tool_call>")) {
    return raw;
  }
  return raw
    .replace(/<tool_call\b[^>]*>[\s\S]*?<\/tool_call>/gi, "")
    .replace(/<tool_call\b[^>]*>[\s\S]*$/gi, "")
    .replace(/<\/tool_call>/gi, "")
    .trim();
}

/**
 * Qwen3 / Qwen3.5 / DeepSeek-R1 / Gemma / MiMo 等のローカル LLM が出力する
 * `<think>...</think>`・`<thought>...</thought>`・およびプロンプト側で `<think>` が
 * 先行注入された場合の孤立閉じタグ（`推論本文...</think>回答`）を
 * ストリーミング途中（未閉じ）も含めて O(n) で安全に分離する。
 * 既に SSE `reasoning_content` で分離済みの reasoning がある場合は結合して保持する。
 */
export function splitThinkBlocks(
  rawInput: string,
  existingReasoning: string | null | undefined,
): ParsedMessageContent {
  const rawContent = stripRawToolCallTags(rawInput);
  if (!rawContent) {
    return {
      reasoning: existingReasoning || null,
      content: rawContent,
      isThinkingOpen: false,
    };
  }

  const lower = rawContent.toLowerCase();
  const hasAnyTag =
    lower.includes("<think>") ||
    lower.includes("</think>") ||
    lower.includes("<thought>") ||
    lower.includes("</thought>");

  if (!hasAnyTag) {
    return {
      reasoning: existingReasoning || null,
      content: rawContent,
      isThinkingOpen: false,
    };
  }

  const thinkParts: string[] = [];
  if (existingReasoning && existingReasoning.trim()) {
    thinkParts.push(existingReasoning.trim());
  }

  let visible = "";
  let cursor = 0;
  let isThinkingOpen = false;

  // 先頭に開きタグ無しの孤立 `</think>` / `</thought>` がある場合、その手前を思考ブロックとして分離
  for (const pair of THINK_PAIRS) {
    const firstClose = lower.indexOf(pair.close, cursor);
    if (firstClose !== -1) {
      const firstOpen = lower.indexOf(pair.open, cursor);
      if (firstOpen === -1 || firstClose < firstOpen) {
        const orphanReasoning = rawContent.slice(cursor, firstClose).trim();
        if (orphanReasoning) thinkParts.push(orphanReasoning);
        cursor = firstClose + pair.close.length;
      }
    }
  }

  while (cursor < rawContent.length) {
    let nextStart = -1;
    let matchedPair: (typeof THINK_PAIRS)[number] | null = null;

    for (const pair of THINK_PAIRS) {
      const idx = lower.indexOf(pair.open, cursor);
      if (idx !== -1 && (nextStart === -1 || idx < nextStart)) {
        nextStart = idx;
        matchedPair = pair;
      }
    }

    if (nextStart === -1 || !matchedPair) {
      visible += rawContent.slice(cursor);
      break;
    }

    visible += rawContent.slice(cursor, nextStart);
    const bodyStart = nextStart + matchedPair.open.length;
    const endIdx = lower.indexOf(matchedPair.close, bodyStart);

    if (endIdx === -1) {
      // ストリーミング途中で未閉じの思考ブロック
      const partial = rawContent.slice(bodyStart).trim();
      if (partial) thinkParts.push(partial);
      isThinkingOpen = true;
      break;
    }

    const inner = rawContent.slice(bodyStart, endIdx).trim();
    if (inner) thinkParts.push(inner);
    cursor = endIdx + matchedPair.close.length;
  }

  return {
    reasoning: thinkParts.length > 0 ? thinkParts.join("\n\n") : null,
    content: visible.trimStart(),
    isThinkingOpen,
  };
}
