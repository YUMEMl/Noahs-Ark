import type { LanguageMode } from "../types/llm";
import { tr } from "./i18n";
import type { ConnectionStatus } from "../store/chatStore";

/**
 * 接続状態の呼び名。タイトルバー・ステータスバー・インスペクターで同じ言い方にする。
 * "idle" は起動直後など、まだ 1 回も確認していない状態。
 */
export function connectionStatusLabel(status: ConnectionStatus, lang: LanguageMode): string {
  if (status === "connected") return tr(lang, "接続中", "Connected");
  if (status === "error") return tr(lang, "未接続", "Not connected");
  return tr(lang, "確認中", "Checking");
}
