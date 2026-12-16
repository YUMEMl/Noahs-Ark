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

const sessionPromptCache = new Map<string, number>();
let lastPickedIndex: number | null = null;

function hashSessionId(sessionId: string): number {
  let hash = 2166136261;
  for (let i = 0; i < sessionId.length; i += 1) {
    hash ^= sessionId.charCodeAt(i);
    hash = Math.imul(hash, 16777619);
  }
  return hash >>> 0;
}

/**
 * Picks a stable welcome heading for a given empty chat session, rotating cleanly
 * on every new chat and every app launch without flickering during re-renders.
 */
export function pickWelcomeMessage(
  sessionId: string,
  lang: LanguageMode,
  options?: { hour?: number; randomFn?: () => number },
): string {
  const pool = getWelcomePromptPool(options?.hour);
  const key = sessionId.trim() || "__default__";

  let idx = sessionPromptCache.get(key);
  if (idx === undefined || idx < 0 || idx >= pool.length) {
    const useRandom =
      options?.randomFn !== undefined || typeof window !== "undefined";
    if (useRandom) {
      const rand = options?.randomFn ?? Math.random;
      let candidate = Math.floor(Math.max(0, Math.min(0.999999, rand())) * pool.length);
      if (lastPickedIndex !== null && pool.length > 1 && candidate === lastPickedIndex) {
        candidate = (candidate + 1) % pool.length;
      }
      idx = candidate;
    } else {
      idx = hashSessionId(key) % pool.length;
    }

    if (sessionPromptCache.size >= 128) {
      const oldestKey = sessionPromptCache.keys().next().value;
      if (oldestKey !== undefined) {
        sessionPromptCache.delete(oldestKey);
      }
    }
    sessionPromptCache.set(key, idx);
    lastPickedIndex = idx;
  }

  const chosen = pool[idx] ?? WELCOME_PROMPTS[0];
  return lang === "en" ? chosen.en : chosen.ja;
}

export function resetWelcomeMessageCacheForTests(): void {
  sessionPromptCache.clear();
  lastPickedIndex = null;
}
