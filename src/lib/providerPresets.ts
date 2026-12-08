export interface ProviderQuickPreset {
  id: string;
  label: string;
  kind: "local" | "cloud";
  apiUrl: string;
  defaultModel: string;
  requiresKey: boolean;
}

export const PROVIDER_QUICK_PRESETS: ProviderQuickPreset[] = [
  {
    id: "llama-server",
    label: "llama-server",
    kind: "local",
    apiUrl: "http://127.0.0.1:1235",
    defaultModel: "noahs-ark-9b",
    requiresKey: false,
  },
  {
    id: "lm-studio",
    label: "LM Studio",
    kind: "local",
    apiUrl: "http://127.0.0.1:1234",
    defaultModel: "",
    requiresKey: false,
  },
  {
    id: "ollama",
    label: "Ollama",
    kind: "local",
    apiUrl: "http://127.0.0.1:11434",
    defaultModel: "",
    requiresKey: false,
  },
  {
    id: "openai",
    label: "OpenAI",
    kind: "cloud",
    apiUrl: "https://api.openai.com/v1",
    defaultModel: "gpt-4o",
    requiresKey: true,
  },
  {
    id: "openrouter",
    label: "OpenRouter",
    kind: "cloud",
    apiUrl: "https://openrouter.ai/api/v1",
    defaultModel: "anthropic/claude-3.7-sonnet",
    requiresKey: true,
  },
  {
    id: "gemini",
    label: "Google Gemini",
    kind: "cloud",
    apiUrl: "https://generativelanguage.googleapis.com/v1beta/openai",
    defaultModel: "gemini-2.5-flash",
    requiresKey: true,
  },
  {
    id: "groq",
    label: "Groq",
    kind: "cloud",
    apiUrl: "https://api.groq.com/openai/v1",
    defaultModel: "llama-3.3-70b-versatile",
    requiresKey: true,
  },
  {
    id: "deepseek",
    label: "DeepSeek",
    kind: "cloud",
    apiUrl: "https://api.deepseek.com/v1",
    defaultModel: "deepseek-chat",
    requiresKey: true,
  },
  {
    id: "xai",
    label: "xAI",
    kind: "cloud",
    apiUrl: "https://api.x.ai/v1",
    defaultModel: "grok-3-mini",
    requiresKey: true,
  },
];

export function shouldShowFirstRunSetup(params: {
  connectionStatus: string;
  isServerStarting: boolean;
  bannerDismissed: boolean;
  hasConfiguredServer: boolean;
  hasDiscoveredServer: boolean;
  hasThreeTierPreset: boolean;
  hasMessages: boolean;
}): boolean {
  return (
    (params.connectionStatus === "offline" ||
      params.connectionStatus === "error") &&
    !params.isServerStarting &&
    !params.bannerDismissed &&
    !params.hasConfiguredServer &&
    !params.hasDiscoveredServer &&
    !params.hasThreeTierPreset &&
    !params.hasMessages
  );
}
