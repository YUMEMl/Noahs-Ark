import type { ChatMessage } from "../types/llm";

/** 日本語・英数混在テキストの実用的なトークン概算（ASCII ~4文字/tok, 非ASCII ~1.2文字/tok） */
export function estimateTokens(text: string): number {
  if (!text) return 0;
  let asciiChars = 0;
  let nonAsciiChars = 0;
  for (let i = 0; i < text.length; i++) {
    if (text.charCodeAt(i) <= 0x7f) {
      asciiChars += 1;
    } else {
      nonAsciiChars += 1;
    }
  }
  return Math.ceil(asciiChars / 4 + nonAsciiChars / 1.2);
}

/** セッション全体（System Prompt + 全メッセージ + 入力中テキスト）の概算コンテキスト使用トークン数 */
export function estimateSessionContextTokens(
  systemPrompt: string,
  messages: ChatMessage[],
  draftText: string,
): number {
  let total = estimateTokens(systemPrompt) + estimateTokens(draftText);
  for (const m of messages) {
    // ロール・フォーマット用オーバーヘッド約 4 tok + 本文
    total += 4 + estimateTokens(m.content);
  }
  return total;
}
