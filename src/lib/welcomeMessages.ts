import type { LanguageMode } from "../types/llm";

export interface WelcomePromptEntry {
  ja: string;
  en: string;
}

export const WELCOME_PROMPTS: readonly WelcomePromptEntry[] = [
  { ja: "何をお手伝いしましょうか？", en: "What can I help you with?" },
  { ja: "今日は何を作りましょうか？", en: "What are we building today?" },
  { ja: "何から始めましょうか？", en: "Where should we begin?" },
  { ja: "気になっていることはありますか？", en: "What's on your mind?" },
  { ja: "どんな作業を進めましょうか？", en: "What are you working on?" },
  { ja: "相談したいことがあればどうぞ。", en: "Anything you'd like to talk through?" },
  { ja: "一緒に整理しましょうか？", en: "Let's think it through together." },
  {
    ja: "コードでも文章でも、何でもどうぞ。",
    en: "Code, writing, or ideas — ask anything.",
  },
  { ja: "今取り組みたいことは何ですか？", en: "What do you want to work on now?" },
  { ja: "試してみたいアイデアはありますか？", en: "Got an idea to explore?" },
  {
    ja: "調べたいことや試したいことはありますか？",
    en: "What would you like to explore?",
  },
  { ja: "今日のタスクを片付けましょう。", en: "Let's get something done." },
  {
    ja: "詰まっているところはありますか？",
    en: "Stuck on something?",
  },
  { ja: "何について話しましょうか？", en: "What should we talk about?" },
  { ja: "新しいチャットです。何をしましょうか？", en: "New chat. What's next?" },
  {
    ja: "設計・実装・調査、どれから進めますか？",
    en: "Design, debug, or research — where to start?",
  },
  {
    ja: "思いついたことからそのまま書いてみてください。",
    en: "Start with whatever comes to mind.",
  },
  {
    ja: "次に解決したい課題は何ですか？",
    en: "What problem are we tackling next?",
  },
];

function timeAwarePrompt(hour: number): WelcomePromptEntry {
  if (hour >= 5 && hour <= 10) {
    return {
      ja: "おはようございます。今日は何から始めましょうか？",
      en: "Good morning. What's first today?",
    };
  }
  if (hour >= 11 && hour <= 17) {
    return {
      ja: "こんにちは。今進めていることはありますか？",
      en: "Good afternoon. What are you working on?",
    };
  }
  if (hour >= 18 && hour <= 22) {
    return {
      ja: "こんばんは。今夜は何を進めましょうか？",
      en: "Good evening. What's on your mind tonight?",
    };
  }
  return {
    ja: "遅くまでお疲れさまです。何をしましょうか？",
    en: "Working late? What can I help with?",
  };
}

export function getWelcomePromptPool(hour?: number): WelcomePromptEntry[] {
  const h =
    typeof hour === "number" && Number.isFinite(hour)
      ? ((Math.floor(hour) % 24) + 24) % 24
      : new Date().getHours();
  return [...WELCOME_PROMPTS, timeAwarePrompt(h)];
}

// 会話ごとに選んだ見出しを覚えておき、再描画で文が変わらないようにする
const pickedBySession = new Map<string, number>();
let lastPickedIndex: number | null = null;

/**
 * 空のチャットのようこそ見出しを選ぶ。新しい会話ごとにランダムに選び、
 * 直前の会話と同じ文にはしない。同じ会話の中では同じ文を返す。
 */
export function pickWelcomeMessage(
  sessionId: string,
  lang: LanguageMode,
  options?: { hour?: number; randomFn?: () => number },
): string {
  const pool = getWelcomePromptPool(options?.hour);
  const key = sessionId.trim() || "__default__";

  let idx = pickedBySession.get(key);
  if (idx === undefined || idx >= pool.length) {
    const rand = options?.randomFn ?? Math.random;
    idx = Math.floor(Math.min(0.999999, Math.max(0, rand())) * pool.length);
    if (idx === lastPickedIndex && pool.length > 1) idx = (idx + 1) % pool.length;
    // 長時間使っても溜まり続けないよう、ある程度で忘れる（表示中の会話は選び直されるだけ）
    if (pickedBySession.size >= 128) pickedBySession.clear();
    pickedBySession.set(key, idx);
    lastPickedIndex = idx;
  }

  const chosen = pool[idx] ?? WELCOME_PROMPTS[0];
  return lang === "en" ? chosen.en : chosen.ja;
}

export function resetWelcomeMessageCacheForTests(): void {
  pickedBySession.clear();
  lastPickedIndex = null;
}
