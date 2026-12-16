import { afterAll, describe, expect, spyOn, test } from "bun:test";
import React, { type ReactElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import App from "../src/App";
import { ChatView } from "../src/components/ChatView";
import {
  detectInitialSetupLanguage,
  LanguageSetupScreen,
} from "../src/components/LanguageSetupScreen";
import { ConnectionTab } from "../src/components/settings/ConnectionTab";
import { DEFAULT_SERVER_CONFIG } from "../src/components/settings/shared";
import {
  recommendMainModelId,
  recommendRuntimeBackend,
} from "../src/lib/modelRecommendations";
import { tauriApi } from "../src/lib/tauri";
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

  test("model recommendation chooses the highest-fidelity main model within detected GPU VRAM", () => {
    const mainModels = [
      { id: "q8", role: "main", minVramGb: 12 },
      { id: "q6", role: "main", minVramGb: 10 },
      { id: "q5", role: "main", minVramGb: 9 },
      { id: "vision", role: "vision", minVramGb: 1 },
    ] as Parameters<typeof recommendMainModelId>[0];

    expect(recommendMainModelId(mainModels, 11)).toBe("q6");
    expect(recommendMainModelId(mainModels, 9.5)).toBe("q5");
    expect(recommendMainModelId(mainModels, 8)).toBeNull();
    expect(recommendMainModelId(mainModels)).toBeNull();
  });

  test("runtime backend recommendation selects CUDA for NVIDIA, Vulkan for AMD/Intel/unknown, and CPU for software/0-VRAM", () => {
    expect(recommendRuntimeBackend("NVIDIA GeForce RTX 2080 Ti", 11)).toBe("cuda");
    expect(recommendRuntimeBackend("GeForce GTX 1660 SUPER", 6)).toBe("cuda");
    expect(recommendRuntimeBackend("AMD Radeon RX 7800 XT", 16)).toBe("vulkan");
    expect(recommendRuntimeBackend("Intel(R) Arc(TM) A770 Graphics", 16)).toBe("vulkan");
    expect(recommendRuntimeBackend("Microsoft Basic Render Driver", 0)).toBe("cpu");
    expect(recommendRuntimeBackend("Unknown", 0)).toBe("cpu");
    expect(recommendRuntimeBackend(undefined, undefined)).toBe("vulkan");
  });

  test("detected local runtime gets an explicit configure-and-start action in JA & EN", () => {
    seedOfflineEmpty("ja");
    useChatStore.setState({
      threeTierPreset: {
        ...DEFAULT_SERVER_CONFIG,
        binaryPath: "C:/llama/llama-server.exe",
        modelPath: "C:/models/noahs-ark-9b.gguf",
        modelAlias: "Huihui-Qwen3.6-35B-A3B-abliterated-ggml-model-Q4",
      },
    });
    const ja = renderStatic(<ChatView />);
    expect(ja).toContain("検出した 35B モデルを設定して起動");
    expect(ja).toContain("このPCで llama-server と");
    expect(ja).toContain("有効");
    expect(ja).toContain("3B");
    expect(ja).toContain("総重み 35B 分が必要です");

    seedOfflineEmpty("en");
    useChatStore.setState({
      threeTierPreset: {
        ...DEFAULT_SERVER_CONFIG,
        binaryPath: "C:/llama/llama-server.exe",
        modelPath: "C:/models/noahs-ark-9b.gguf",
        modelAlias: "Huihui-Qwen3.6-35B-A3B-abliterated-ggml-model-Q4",
      },
    });
    const en = renderStatic(<ChatView />);
    expect(en).toContain("Configure and start detected 35B model");
    expect(en).toContain("Found llama-server and “Huihui-Qwen3.6-35B-A3B-abliterated-ggml-model-Q4”");
    expect(en).toContain("active per token");
    expect(en).toContain("hold all 35B of weights");
  });

  test("starting a detected setup synchronizes the selected model alias", async () => {
    seedOfflineEmpty("ja");
    const detected = {
      ...DEFAULT_SERVER_CONFIG,
      binaryPath: "C:/llama/llama-server.exe",
      modelPath: "C:/models/model.gguf",
      modelAlias: "detected-35b-model",
      port: 1235,
    };
    useChatStore.setState({ threeTierPreset: detected });
    const config = useChatStore.getState().config!;
    const configured = { ...config, server: detected, apiUrl: "http://127.0.0.1:1235" };
    const updateServerConfig = spyOn(tauriApi, "updateServerConfig").mockResolvedValue(configured);
    const setApiUrl = spyOn(tauriApi, "setApiUrl").mockResolvedValue(configured);
    const checkConnection = spyOn(tauriApi, "checkConnection").mockResolvedValue({
      ok: false,
      latencyMs: 0,
      modelCount: 0,
      models: [],
      error: "offline",
    });
    const setModel = spyOn(tauriApi, "setModel").mockResolvedValue(undefined);
    const listSessions = spyOn(tauriApi, "listSessions").mockResolvedValue([]);
    const startLocalServer = spyOn(tauriApi, "startLocalServer").mockResolvedValue({
      running: true,
      pid: 1234,
      url: "http://127.0.0.1:1235",
      logs: [],
      phase: "starting",
    });

    try {
      await useChatStore.getState().applyThreeTierPresetAndStart();
      expect(setModel).toHaveBeenCalledWith("detected-35b-model");
      expect(useChatStore.getState().currentSession?.model).toBe("detected-35b-model");
      expect(useChatStore.getState().config?.defaultModel).toBe("detected-35b-model");
    } finally {
      updateServerConfig.mockRestore();
      setApiUrl.mockRestore();
      checkConnection.mockRestore();
      setModel.mockRestore();
      listSessions.mockRestore();
      startLocalServer.mockRestore();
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

  test("First-launch LanguageSetupScreen preselects OS locale, renders bilingual options, and gates App only when languageConfigured is false", () => {
    expect(detectInitialSetupLanguage(["ja-JP", "en-US"])).toBe("ja");
    expect(detectInitialSetupLanguage(["ja"])).toBe("ja");
    expect(detectInitialSetupLanguage(["en-US", "ja-JP"])).toBe("en");
    expect(detectInitialSetupLanguage(["fr-FR"])).toBe("en");
    expect(detectInitialSetupLanguage([])).toBe("ja");

    seedOfflineEmpty("ja");
    const cfg = useChatStore.getState().config!;
    useChatStore.setState({
      config: {
        ...cfg,
        ui: { ...cfg.ui, languageConfigured: false },
      },
    });

    const screenHtml = renderStatic(<LanguageSetupScreen />);
    expect(screenHtml).toContain("Welcome to Noah&#x27;s Ark");
    expect(screenHtml).toContain('role="radiogroup"');
    expect(screenHtml).toContain("日本語");
    expect(screenHtml).toContain("English");
    expect(screenHtml).not.toMatch(/<select\b/i);

    const appFirstRunHtml = renderStatic(<App />);
    expect(appFirstRunHtml).toContain("Welcome to Noah&#x27;s Ark");
    expect(appFirstRunHtml).not.toContain("ui-composer-shell");

    useChatStore.setState({
      config: {
        ...cfg,
        ui: { ...cfg.ui, languageConfigured: true },
      },
    });
    const appConfiguredHtml = renderStatic(<App />);
    expect(appConfiguredHtml).not.toContain("Welcome to Noah&#x27;s Ark");
    expect(appConfiguredHtml).toContain("ui-composer-shell");
  });
});
