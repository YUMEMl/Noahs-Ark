import type { LanguageMode, PermissionLevel } from "../types/llm";
import { tr } from "./i18n";

export interface PermissionOption {
  level: PermissionLevel;
  title: string;
  /** 入力欄のメニュー用の短い説明 */
  desc: string;
  /** 設定画面用の説明 */
  detail: string;
}

/** コマンド実行権限の 4 段階（入力欄のメニューと設定画面で共通） */
export function getPermissionOptions(lang: LanguageMode): PermissionOption[] {
  return [
    {
      level: "off",
      title: tr(lang, "オフ", "Off"),
      desc: tr(lang, "シェルコマンドを許可しない", "Disallow shell commands"),
      detail: tr(lang, "コマンドを実行しません", "Never runs shell commands"),
    },
    {
      level: "ask",
      title: tr(lang, "毎回確認", "Ask every time"),
      desc: tr(lang, "コマンドを実行するたびに確認", "Confirm before executing every command"),
      detail: tr(lang, "実行前に承認を求めます", "Asks for approval before every command"),
    },
    {
      level: "auto_review",
      title: tr(lang, "自動レビュー", "Auto-Review"),
      desc: tr(lang, "読み取りは自動、変更は確認", "Auto-run safe reads, ask before changes"),
      detail: tr(
        lang,
        "読み取り専用のコマンドは自動で実行し、それ以外は実行前に確認します",
        "Runs read-only commands automatically and asks before anything else",
      ),
    },
    {
      level: "allow_all",
      title: tr(lang, "すべて許可", "Allow all"),
      desc: tr(
        lang,
        "エージェントにすべてのコマンドの実行を許可",
        "Allow agent to run all commands without prompting",
      ),
      detail: tr(
        lang,
        "エージェントにすべてのコマンド実行を許可します",
        "Lets the agent run every command without asking",
      ),
    },
  ];
}
