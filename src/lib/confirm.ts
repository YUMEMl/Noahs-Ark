/** 構えてから実行を受け付けるまでの最短時間。ダブルクリックの 2 回目で実行されないようにする。 */
export const CONFIRM_MIN_DELAY_MS = 400;

/**
 * 2 段階ボタンのクリックをどう扱うかを決める。
 * - 構えていなければ構える（"arm"）
 * - 構えた直後のクリックは無視する（"ignore"）
 * - それ以降のクリックで実行する（"confirm"）
 */
export function confirmClickAction(
  armedAt: number | null,
  now: number,
  minDelayMs: number = CONFIRM_MIN_DELAY_MS,
): "arm" | "ignore" | "confirm" {
  if (armedAt === null) return "arm";
  return now - armedAt < minDelayMs ? "ignore" : "confirm";
}
