import { afterAll, describe, expect, test } from "bun:test";
import React, { type ReactElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { ChatView } from "../src/components/ChatView";
import { ConnectionTab } from "../src/components/settings/ConnectionTab";
import {
  PROVIDER_QUICK_PRESETS,
  shouldShowFirstRunSetup,
} from "../src/lib/providerPresets";
import { useChatStore } from "../src/store/chatStore";
import {
  DEFAULT_AUTO_ROUTER_CONFIG,
  DEFAULT_SHORTCUTS,
  type AppConfig,
  type Session,
} from "../src/types/llm";

const ORIG_STATE = useChatStore.getState();

function renderStatic(element: ReactElement): string {
  const orig = React.useSyncExternalStore;
  React.useSyncExternalStore = (<T,>(
    subscribe: (onStoreChange: () => void) => () => void,
    getSnapshot: () => T,
  ) => orig(subscribe, getSnapshot, getSnapshot)) as typeof React.useSyncExternalStore;
  try {
    return renderToStaticMarkup(element);
  } finally {
    React.useSyncExternalStore = orig;
  }
}

function seedOfflineEmpty(language: "ja" | "en") {
  const cfg: AppConfig = {
    apiUrl: "http://127.0.0.1:1235",
    apiKey: "",
    defaultModel: "noahs-ark-9b",
    systemPrompt: "",
    defaultParams: { temperature: 0.6, topP: 0.95, maxTokens: 2048 },
    paramPresets: [],
    promptPresets: [],
    profiles: [],
    ui: {
      theme: "dark",
      accent: "blue",
      fontSize: "md",
      language,
      sendKey: "enter",
      showStatusBar: false,
      showCodeLineNumbers: true,
      shortcuts: DEFAULT_SHORTCUTS,
    },
    rag: { enabled: false, topK: 5, minScore: 0.15 },
    server: {
      binaryPath: "",
      modelPath: "",
      host: "127.0.0.1",
      port: 1235,
      ctxSize: 32768,
      gpuLayers: 99,
      kvCacheType: "q8_0",
      flashAttn: true,
    },
    permissionLevel: "auto_review",
    workspaceDir: "",
    agentMode: false,
    webSearchEnabled: false,
    router: DEFAULT_AUTO_ROUTER_CONFIG,
    mcpServers: [],
  };
  const sess: Session = {
    id: "sess-onboard-1",
    title: "New Chat",
    model: "noahs-ark-9b",
    systemPrompt: "",
    params: { temperature: 0.6, topP: 0.95, maxTokens: 2048 },
    messages: [],
    createdAt: "2026-12-08T00:00:00Z",
    updatedAt: "2026-12-08T00:00:00Z",
    pinned: false,
    isStreaming: false,
  };
  useChatStore.setState({
    config: cfg,
    currentSession: sess,
    sessions: [],
    models: [],
    connectionStatus: "error",
    discoveredServers: [],
    threeTierPreset: null,
    serverStatus: {
      running: false,
      pid: null,
      url: null,
      logs: [],
      phase: "idle",
    },
  });
}

afterAll(() => {
  useChatStore.setState(ORIG_STATE, true);
});

describe("First-Run Onboarding & 1-Click Cloud Provider Presets", () => {
  test("shouldShowFirstRunSetup only triggers when offline, empty, unconfigured, and not dismissed", () => {
    const base = {
      connectionStatus: "offline",
      isServerStarting: false,
      bannerDismissed: false,
      hasConfiguredServer: false,
      hasDiscoveredServer: false,
      hasThreeTierPreset: false,
      hasMessages: false,
    };
    expect(shouldShowFirstRunSetup(base)).toBe(true);
    expect(shouldShowFirstRunSetup({ ...base, connectionStatus: "error" })).toBe(true);
    expect(shouldShowFirstRunSetup({ ...base, connectionStatus: "connected" })).toBe(false);
    expect(shouldShowFirstRunSetup({ ...base, isServerStarting: true })).toBe(false);
    expect(shouldShowFirstRunSetup({ ...base, bannerDismissed: true })).toBe(false);
    expect(shouldShowFirstRunSetup({ ...base, hasConfiguredServer: true })).toBe(false);
    expect(shouldShowFirstRunSetup({ ...base, hasDiscoveredServer: true })).toBe(false);
    expect(shouldShowFirstRunSetup({ ...base, hasThreeTierPreset: true })).toBe(false);
    expect(shouldShowFirstRunSetup({ ...base, hasMessages: true })).toBe(false);
  });

  test("PROVIDER_QUICK_PRESETS contains valid local and cloud OpenAI-compatible bases including Gemini /v1beta/openai", () => {
    const byId = new Map(PROVIDER_QUICK_PRESETS.map((p) => [p.id, p]));
    expect(byId.get("openai")?.apiUrl).toBe("https://api.openai.com/v1");
    expect(byId.get("openrouter")?.apiUrl).toBe("https://openrouter.ai/api/v1");
    expect(byId.get("gemini")?.apiUrl).toBe(
      "https://generativelanguage.googleapis.com/v1beta/openai",
    );
    expect(byId.get("groq")?.apiUrl).toBe("https://api.groq.com/openai/v1");
    expect(byId.get("deepseek")?.apiUrl).toBe("https://api.deepseek.com/v1");
    expect(byId.get("llama-server")?.kind).toBe("local");
    for (const p of PROVIDER_QUICK_PRESETS) {
      expect(p.apiUrl.startsWith("http://") || p.apiUrl.startsWith("https://")).toBe(true);
      if (p.kind === "cloud") {
        expect(p.apiUrl.startsWith("https://")).toBe(true);
        expect(p.requiresKey).toBe(true);
      }
    }
  });

  test("ChatView renders First-Run Quick Setup actions in JA & EN when offline and hides them when connected", () => {
    seedOfflineEmpty("ja");
    const jaOffline = renderStatic(<ChatView onOpenSettings={() => {}} />);
    expect(jaOffline).toContain("ランタイム＆モデル導入");
    expect(jaOffline).toContain("クラウド API 接続");

    seedOfflineEmpty("en");
    const enOffline = renderStatic(<ChatView onOpenSettings={() => {}} />);
    expect(enOffline).toContain("Install Runtime &amp; Model");
    expect(enOffline).toContain("Connect Cloud API");

    useChatStore.setState({ connectionStatus: "connected" });
    const enConnected = renderStatic(<ChatView onOpenSettings={() => {}} />);
    expect(enConnected).not.toContain("Install Runtime &amp; Model");
  });

  test("ConnectionTab renders all 1-click Local & Cloud Provider preset buttons without native <select>", () => {
    seedOfflineEmpty("en");
    const html = renderStatic(<ConnectionTab onSavedPulse={() => {}} />);
    expect(html).toContain("Google Gemini");
    expect(html).toContain("OpenRouter");
    expect(html).toContain("OpenAI");
    expect(html).toContain("Groq");
    expect(html).toContain("DeepSeek");
    expect(html).toContain("Ollama");
    expect(html).not.toMatch(/<select\b/i);
  });
});
