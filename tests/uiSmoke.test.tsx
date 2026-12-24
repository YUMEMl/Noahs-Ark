import { afterAll, describe, expect, test } from "bun:test";
import React, { type ReactElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { ChatView } from "../src/components/ChatView";
import {
  ImageLightbox,
  openImageLightbox,
  useLightbox,
} from "../src/components/ImageLightbox";
import {
  DrawerFallback,
  SettingsFallback,
} from "../src/components/LazyFallbacks";
import { ModelProfileUsagePicker } from "../src/components/input/ModelProfileUsagePicker";
import { CompareView } from "../src/components/CompareView";
import { InputBar } from "../src/components/InputBar";
import { MessageBubble } from "../src/components/MessageBubble";
import { PlusActionMenu } from "../src/components/input/PlusActionMenu";
import { QuickAskModal } from "../src/components/QuickAskModal";
import { RightDrawer } from "../src/components/RightDrawer";
import { SettingsModal } from "../src/components/SettingsModal";
import { Sidebar } from "../src/components/Sidebar";
import { TaskProgressCard } from "../src/components/TaskProgressCard";
import { localizeTaskProgressLabel } from "../src/lib/presetLocalization";
import { ToggleSwitch } from "../src/components/ToggleSwitch";
import { SelectMenu } from "../src/components/ui/SelectMenu";
import { APP_VERSION } from "../src/lib/i18n";
import { SETTINGS_NAV_ENTRIES } from "../src/lib/settingsNav";
import { LocalServerSection } from "../src/components/settings/LocalServerSection";
import {
  getWelcomePromptPool,
  pickWelcomeMessage,
  resetWelcomeMessageCacheForTests,
} from "../src/lib/welcomeMessages";
import { useChatStore } from "../src/store/chatStore";
import {
  DEFAULT_AUTO_ROUTER_CONFIG,
  DEFAULT_SHORTCUTS,
  type AppConfig,
  type Session,
} from "../src/types/llm";

function buildFixtureConfig(language: "ja" | "en" = "ja"): AppConfig {
  return {
    apiUrl: "http://127.0.0.1:1235",
    apiKey: "",
    defaultModel: "noahs-ark-9b",
    systemPrompt: "",
    defaultParams: {
      temperature: 0.6,
      topP: 0.95,
      maxTokens: 2048,
    },
    paramPresets: [
      {
        id: "p1",
        name: "Balanced",
        description: "Default",
        params: { temperature: 0.6, topP: 0.95, maxTokens: 2048 },
      },
    ],
    promptPresets: [
      { id: "pp1", name: "Coding", content: "You are a senior engineer." },
    ],
    profiles: [
      {
        id: "prof-local",
        name: "llama-server (1235)",
        apiUrl: "http://127.0.0.1:1235",
        apiKey: "",
        defaultModel: "noahs-ark-9b",
      },
      {
        id: "prof-cloud",
        name: "OpenAI",
        apiUrl: "https://api.openai.com/v1",
        apiKey: "__REDACTED_KEEP_EXISTING__",
        defaultModel: "gpt-4o",
      },
    ],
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
}

function buildFixtureSession(withMessages: boolean): Session {
  return {
    id: "sess-ui-1",
    title: "UI Smoke Session",
    model: "noahs-ark-9b",
    systemPrompt: "",
    params: { temperature: 0.6, topP: 0.95, maxTokens: 2048 },
    messages: withMessages
      ? [
          {
            id: "u1",
            role: "user",
            content: "Compare 32K vs 256K context.",
            createdAt: "2026-12-08T00:00:00Z",
          },
          {
            id: "a1",
            role: "assistant",
            content: "| Mode | Context |\n|---|---|\n| Daily | 32K |\n| Dev | 256K |",
            reasoning: "Inspecting the available context settings.",
            taskProgress: {
              focus: "Verifying 256K context",
              steps: [
                { title: "Inspect model metadata", status: "done" },
                { title: "Confirm runtime support", status: "in_progress" },
              ],
            },
            toolCalls: [
              {
                id: "tool-1",
                name: "inspect_context",
                arguments: "{}",
                result: "256K supported",
                ok: true,
              },
            ],
            createdAt: "2026-12-08T00:00:02Z",
          },
        ]
      : [],
    createdAt: "2026-12-08T00:00:00Z",
    updatedAt: "2026-12-08T00:00:02Z",
    pinned: false,
    isStreaming: false,
  };
}

const ORIG_STATE = useChatStore.getState();

/**
 * React 19's `renderToStaticMarkup` uses `useSyncExternalStore`'s 3rd arg
 * (`getServerSnapshot`), which Zustand v5 binds to `api.getInitialState()`.
 * Passing `getSnapshot` as the server snapshot lets SSR smoke tests verify
 * live seeded store states without mutating Zustand internals or needing a DOM.
 */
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

function seedStore(language: "ja" | "en", withMessages: boolean) {
  const cfg = buildFixtureConfig(language);
  const sess = buildFixtureSession(withMessages);
  useChatStore.setState({
    config: cfg,
    currentSession: sess,
    sessions: [
      {
        id: sess.id,
        title: sess.title,
        model: sess.model,
        updatedAt: sess.updatedAt,
        messageCount: sess.messages.length,
        preview: "Compare 32K vs 256K context.",
        pinned: false,
        isStreaming: false,
      },
    ],
    models: ["noahs-ark-9b", "gpt-4o"],
    connectionStatus: "connected",
    lastLatencyMs: 12,
    pendingCommandApproval: null,
    rightDrawerTab: "params",
  });
}

afterAll(() => {
  useChatStore.setState(ORIG_STATE, true);
});

describe("UI component render smoke & design-system invariants", () => {
  test("primitives (SelectMenu, ToggleSwitch, TaskProgressCard) render cleanly without native <select>", () => {
    const selectHtml = renderStatic(
      <SelectMenu
        value="262144"
        onChange={() => {}}
        options={[
          { value: "32768", label: "32K ctx" },
          { value: "262144", label: "256K ctx" },
        ]}
        ariaLabel="Context selector"
      />,
    );
    expect(selectHtml).toContain("256K ctx");
    expect(selectHtml).toContain('aria-haspopup="listbox"');
    expect(selectHtml).not.toMatch(/<select\b/i);

    const toggleHtml = renderStatic(
      <ToggleSwitch checked onChange={() => {}} ariaLabel="Flash Attention" />,
    );
    expect(toggleHtml).toContain('role="switch"');
    expect(toggleHtml).toContain('aria-checked="true"');

    const progressHtml = renderStatic(
      <TaskProgressCard
        progress={{
          focus: "Verifying 256K context",
          steps: [
            { title: "Inspect GGUF", status: "done" },
            { title: "Run NIAH", status: "in_progress" },
          ],
        }}
        isStreaming
      />,
    );
    expect(progressHtml).toContain("Verifying 256K context");
    expect(progressHtml).toContain("Inspect GGUF");
  });

  test("Sidebar, ChatView empty hero (JA/EN), active messages, and approval banner render cleanly", () => {
    seedStore("ja", false);
    const sidebarHtml = renderStatic(
      <Sidebar onOpenSettings={() => {}} />,
    );
    expect(sidebarHtml).toContain("width:240px");
    expect(sidebarHtml).toContain(`v${APP_VERSION}`);

    resetWelcomeMessageCacheForTests();
    const expectedJa = pickWelcomeMessage("sess-ui-1", "ja");
    const emptyJa = renderStatic(<ChatView />);
    expect(emptyJa).toContain(expectedJa);
    expect(emptyJa).toContain("ui-composer-shell");
    expect(emptyJa).toContain("noahs-ark-9b");
    expect(emptyJa).not.toMatch(/<select\b/i);
    // A10: 応答スタイルのチップは全会話に効くことを明記し、押されている状態を伝える
    expect(emptyJa).toContain("応答スタイル（すべての会話に適用）");
    expect(emptyJa).toContain(`aria-pressed="false"`);

    seedStore("en", false);
    const expectedEn = pickWelcomeMessage("sess-ui-1", "en");
    const emptyEn = renderStatic(<ChatView />);
    expect(emptyEn).toContain(expectedEn.replace(/'/g, "&#x27;"));
    expect(emptyEn).toContain("Response style (applies to all chats)");

    // Consecutive new chats never repeat back-to-back even if RNG collides, while same session stays stable
    resetWelcomeMessageCacheForTests();
    const first = pickWelcomeMessage("chat-a", "ja", { hour: 9, randomFn: () => 0 });
    const firstRepeat = pickWelcomeMessage("chat-a", "ja", { hour: 9, randomFn: () => 0.9 });
    const second = pickWelcomeMessage("chat-b", "ja", { hour: 9, randomFn: () => 0 });
    expect(firstRepeat).toBe(first);
    expect(second).not.toBe(first);
    expect(getWelcomePromptPool(9).length).toBeGreaterThanOrEqual(19);

    seedStore("en", true);
    useChatStore.setState({
      pendingCommandApproval: {
        requestId: "req-1",
        sessionId: "sess-ui-1",
        command: "git status",
        risk: "needs_approval",
        cwd: "workspace",
      },
    });
    const activeHtml = renderStatic(<ChatView />);
    expect(activeHtml).toContain("<table>");
    // Approvals are answered in the approval window Rust opens above the composer, so the
    // page draws no approval card and no button that could approve on its own.
    expect(activeHtml).not.toContain("command-approval-card");
    expect(activeHtml).not.toContain("command-approval-allow");
    expect(activeHtml).not.toContain("Allow &amp; Run");
    expect(activeHtml).toContain('class="assistant-activity-card"');
    expect(activeHtml).toContain("Activity");
    expect(activeHtml).toContain("Tool calls");
    expect(activeHtml).toContain("Thinking");
    useChatStore.setState({ pendingCommandApproval: null });
  });

  test("conversation send errors provide localized retry and connection settings actions", () => {
    for (const lang of ["ja", "en"] as const) {
      seedStore(lang, true);
      const config = useChatStore.getState().config!;
      useChatStore.setState({
        lastError: "Connection refused",
        config: {
          ...config,
          server: { ...config.server, binaryPath: "llama-server.exe", modelPath: "model.gguf" },
        },
      });
      const html = renderStatic(<ChatView onOpenSettings={() => {}} />);
      expect(html).toContain('role="alert"');
      expect(html).toContain(lang === "ja" ? "回答を生成できませんでした" : "Could not generate a response");
      expect(html).toContain(lang === "ja" ? "再試行" : "Retry");
      expect(html).toContain(lang === "ja" ? "接続設定" : "Connection settings");
      expect(html).toContain(lang === "ja" ? "サーバー起動" : "Start server");
      expect(html).toContain("Connection refused");
      expect(html).not.toMatch(/<select\b/i);
    }
    useChatStore.setState({ lastError: null });
  });

  test("model picker keeps refresh available and shows the model each profile will activate", () => {
    for (const lang of ["ja", "en"] as const) {
      seedStore(lang, false);
      useChatStore.setState({ models: ["noahs-ark-9b"] });
      const html = renderStatic(
        <ModelProfileUsagePicker
          lang={lang}
          isLight={false}
          ctxPct={0}
          ctxLimit={32768}
          estTokens={0}
          modelMenuOpen
          setModelMenuOpen={() => {}}
          usagePanelOpen={false}
          setUsagePanelOpen={() => {}}
          setPlusMenuOpen={() => {}}
          setPermMenuOpen={() => {}}
          modelMenuRef={React.createRef<HTMLDivElement>()}
        />,
      );
      expect(html).toContain(lang === "ja" ? "使用可能なモデル (1)" : "Available models (1)");
      expect(html).toContain(lang === "ja" ? "更新" : "Refresh");
      expect(html).toContain("noahs-ark-9b");
      expect(html).toContain("gpt-4o");
      expect(html).not.toMatch(/<select\b/i);
    }
  });

  test("SettingsModal renders every tab in JA & EN with 240px rail, 256K presets, and zero native <select>", () => {
    for (const lang of ["ja", "en"] as const) {
      seedStore(lang, false);
      for (const entry of SETTINGS_NAV_ENTRIES) {
        const html = renderStatic(
          <SettingsModal
            tab={entry.id}
            onNavigate={() => {}}
            onSavedPulse={() => {}}
          />,
        );
        expect(html).toContain("w-[240px]");
        expect(html).not.toMatch(/<select\b/i);
        if (entry.id === "general") {
          expect(html).toContain(
            lang === "ja" ? "更新を確認" : "Check for updates",
          );
        }
        if (entry.id === "params") {
          expect(html).toContain("sampling-slider-input");
        }
        if (entry.id === "server") {
          // CLI フラグ相当の項目は「詳細設定」に畳まれている
          expect(html).toContain(lang === "ja" ? "詳細設定" : "Advanced");
          expect(html).not.toContain("--spec-type");
          const advanced = renderStatic(
            <LocalServerSection onSavedPulse={() => {}} defaultAdvancedOpen />,
          );
          expect(advanced).toContain("256K");
          expect(advanced).toContain("128K");
          expect(advanced).toContain("--spec-type");
          expect(advanced).toContain("--cache-reuse");
          expect(advanced).toContain("Flash attention");
        }
        if (entry.id === "runtime") {
          expect(html).toContain("llama-server.exe");
          expect(html).toContain("Vulkan");
        }
      }
    }
  });

  test("RightDrawer (all 5 tabs + log masking), InputBar, and CompareView render cleanly without legacy blue buttons or <select>", () => {
    seedStore("en", true);
    const cfg = useChatStore.getState().config!;
    useChatStore.setState({
      config: {
        ...cfg,
        ui: { ...cfg.ui, maskServerLogs: true },
      },
      serverStatus: {
        ...useChatStore.getState().serverStatus,
        logs: ['slot 0: prompt="TOP_SECRET_USER_PROMPT"'],
      },
    });
    for (const tab of ["params", "rag", "memory", "server", "changes"] as const) {
      useChatStore.setState({ rightDrawerTab: tab });
      const html = renderStatic(<RightDrawer />);
      expect(html).not.toMatch(/<select\b/i);
      if (tab === "server") {
        // 値は表示のみ。変更は設定画面に一本化している
        expect(html).toContain("Context length");
        expect(html).not.toContain("TOP_SECRET_USER_PROMPT");
      }
      if (tab === "changes") {
        expect(html).toContain("File changes");
      }
    }

    const inputHtml = renderStatic(<InputBar />);
    expect(inputHtml).toContain("ui-composer-shell");
    expect(inputHtml).not.toMatch(/<select\b/i);

    const compareHtml = renderStatic(<CompareView />);
    expect(compareHtml).toContain("ui-composer-shell");
    expect(compareHtml).not.toContain("#2563eb");
    expect(compareHtml).not.toMatch(/<select\b/i);
  });

  test("LocalServerSection renders DFlash draft picker and --spec-draft-n-max cleanly in JA & EN", () => {
    for (const lang of ["ja", "en"] as const) {
      seedStore(lang, false);
      const cfg = useChatStore.getState().config!;
      useChatStore.setState({
        config: {
          ...cfg,
          server: {
            ...cfg.server,
            specMode: "dflash_ngram",
            specDraftModelPath: "C:/models/Qwen3.5-9B-DFlash.gguf",
            specDraftNMax: 8,
            cacheReuse: 256,
          },
        },
      });
      const html = renderStatic(
        <LocalServerSection onSavedPulse={() => {}} defaultAdvancedOpen />,
      );
      expect(html).toContain("Qwen3.5-9B-DFlash.gguf");
      expect(html).toContain("--spec-draft-n-max");
      expect(html).toContain("--cache-reuse");
      expect(html).not.toMatch(/<select\b/i);
    }
  });

  test("v3.2.3 Local GGUF Hot-Swap, HF Search, RAG collections, and Screen Capture render cleanly in JA & EN", () => {
    for (const lang of ["ja", "en"] as const) {
      seedStore(lang, false);
      const cfg = useChatStore.getState().config!;
      useChatStore.setState({
        models: ["noahs-ark-9b"],
        ggufModels: [
          {
            name: "Noahs-Ark-9B-Q6_K.gguf",
            path: "C:/models/Noahs-Ark-9B-Q6_K.gguf",
            sizeMb: 7536,
          },
          {
            name: "Noahs-Ark-9B-mmproj-F16.gguf",
            path: "C:/models/Noahs-Ark-9B-mmproj-F16.gguf",
            sizeMb: 900,
          },
          {
            name: "Qwen3.5-9B-DFlash-Q4_K_M.gguf",
            path: "C:/models/Qwen3.5-9B-DFlash-Q4_K_M.gguf",
            sizeMb: 600,
          },
        ],
        ragSources: [
          {
            docPath: "C:/workspace/docs/architecture.md",
            docName: "architecture.md",
            chunkCount: 6,
            updatedAt: "2026-12-16T00:00:00Z",
          },
          {
            docPath: "C:/workspace/docs/security.md",
            docName: "security.md",
            chunkCount: 4,
            updatedAt: "2026-12-16T00:00:00Z",
          },
        ],
        config: {
          ...cfg,
          rag: {
            ...cfg.rag,
            enabled: true,
            disabledSources: ["C:/workspace/docs/security.md"],
          },
        },
      });

      const pickerHtml = renderStatic(
        <ModelProfileUsagePicker
          lang={lang}
          isLight={false}
          ctxPct={10}
          ctxLimit={32768}
          estTokens={3200}
          modelMenuOpen
          setModelMenuOpen={() => {}}
          usagePanelOpen={false}
          setUsagePanelOpen={() => {}}
          setPlusMenuOpen={() => {}}
          setPermMenuOpen={() => {}}
          modelMenuRef={React.createRef<HTMLDivElement>()}
        />,
      );
      expect(pickerHtml).toContain(
        lang === "ja" ? "このPCのモデル (1)" : "Models on this PC (1)",
      );
      expect(pickerHtml).toContain("Noahs-Ark-9B-Q6_K");
      expect(pickerHtml).not.toContain("mmproj");
      expect(pickerHtml).not.toContain("DFlash");

      const runtimeHtml = renderStatic(
        <SettingsModal
          tab="runtime"
          onNavigate={() => {}}
          onSavedPulse={() => {}}
        />,
      );
      expect(runtimeHtml).toContain(
        lang === "ja" ? "Hugging Face で探す" : "Search Hugging Face",
      );

      useChatStore.setState({ rightDrawerTab: "rag" });
      const ragHtml = renderStatic(<RightDrawer />);
      expect(ragHtml).toContain("docs");
      expect(ragHtml).toContain("1/2");
      expect(ragHtml).toContain("architecture.md");
      expect(ragHtml).toContain("security.md");

      const plusHtml = renderStatic(
        <PlusActionMenu
          lang={lang}
          disabled={false}
          iconBtnCls="p-1"
          plusMenuOpen
          setPlusMenuOpen={() => {}}
          setPermMenuOpen={() => {}}
          plusMenuRef={React.createRef<HTMLDivElement>()}
          fileInputRef={React.createRef<HTMLInputElement>()}
          onCaptureScreen={() => {}}
        />,
      );
      expect(plusHtml).toContain(
        lang === "ja" ? "画面をキャプチャ" : "Capture screen",
      );

      const quickAskHtml = renderStatic(
        <QuickAskModal open onClose={() => {}} />,
      );
      expect(quickAskHtml).toContain(
        lang === "ja" ? "画面をキャプチャ" : "Capture screen",
      );
    }

    // Historical Japanese auto-progress strings translate cleanly to English when lang='en'
    expect(localizeTaskProgressLabel("完了 (2/2 ステップ)", "en")).toBe(
      "Completed (2/2 steps)",
    );
    expect(
      localizeTaskProgressLabel("Web 検索: tell me about this app", "en"),
    ).toBe("Web search: tell me about this app");
    expect(
      localizeTaskProgressLabel("Web 検索で最新情報を収集中...", "en"),
    ).toBe("Searching the web for up-to-date information...");
    expect(localizeTaskProgressLabel("回答を生成", "en")).toBe(
      "Generate response",
    );

    // Vision mmproj disabled error renders dedicated 1-click "Enable Vision & Retry" recovery
    seedStore("en", true);
    const cfgEn = useChatStore.getState().config!;
    useChatStore.setState({
      lastError:
        'API error (500): {"error":{"code":500,"message":"image input is not supported - hint: if this is unexpected, you may need to provide the mmproj"}}',
      threeTierPreset: {
        ...cfgEn.server,
        binaryPath: "C:/llama/llama-server.exe",
        modelPath: "C:/models/Noahs-Ark-9B-Q6_K.gguf",
        mmprojPath: "C:/models/Noahs-Ark-9B-mmproj-F16.gguf",
        withVision: true,
      },
      serverStatus: {
        running: true,
        pid: 1234,
        url: "http://127.0.0.1:1235",
        logs: [],
        phase: "ready",
        mainExternal: false,
      },
    });
    const visionErrHtml = renderStatic(<ChatView onOpenSettings={() => {}} />);
    expect(visionErrHtml).toContain(
      "Vision (mmproj) is not enabled on the active server",
    );
    expect(visionErrHtml).toContain("Enable Vision &amp; Retry");
    expect(visionErrHtml).not.toContain("Start server");
    useChatStore.setState({ lastError: null });
  });

  test("v3.2.6 ImageLightbox store, bilingual aria labels, LazyFallbacks, and RightDrawer GGUF filtering work cleanly", () => {
    // 1) Empty array is a safe no-op
    useLightbox.getState().close();
    openImageLightbox([]);
    expect(useLightbox.getState().images.length).toBe(0);
    expect(renderStatic(<ImageLightbox />)).toBe("");

    // 2) Out-of-range initial index clamps cleanly and step(+1/-1) wraps around
    openImageLightbox(
      [
        { src: "data:image/png;base64,AAA", alt: "First" },
        { src: "data:image/png;base64,BBB", alt: "Second" },
      ],
      99,
    );
    expect(useLightbox.getState().index).toBe(1);
    useLightbox.getState().step(1);
    expect(useLightbox.getState().index).toBe(0);
    useLightbox.getState().step(-1);
    expect(useLightbox.getState().index).toBe(1);

    // 3) Bilingual aria-label rendering in JA and EN
    seedStore("ja", false);
    const lbJa = renderStatic(<ImageLightbox />);
    expect(lbJa).toContain('aria-label="閉じる"');
    expect(lbJa).toContain('aria-label="前の画像"');
    expect(lbJa).toContain('aria-label="次の画像"');
    expect(lbJa).toContain("Second (2/2)");

    seedStore("en", false);
    const lbEn = renderStatic(<ImageLightbox />);
    expect(lbEn).toContain('aria-label="Close"');
    expect(lbEn).toContain('aria-label="Previous image"');
    expect(lbEn).toContain('aria-label="Next image"');

    useLightbox.getState().close();
    expect(useLightbox.getState().images.length).toBe(0);

    // 4) LazyFallbacks render frame-matched skeletons with aria-busy
    expect(renderStatic(<SettingsFallback />)).toContain('aria-busy="true"');
    expect(renderStatic(<DrawerFallback />)).toContain('aria-busy="true"');

    // 5) モデルの切り替えは入力欄のモデルメニューに一本化した（mmproj と DFlash を除いた件数は
    //    「このPCのモデル (1)」として別のテストで確認している）
  });

  test("compact tool-call rows, standalone file diffs, revert states, and spoof escaping render cleanly", () => {
    seedStore("en", false);
    const htmlEn = renderStatic(
      <MessageBubble
        isStreaming={false}
        message={{
          id: "msg-tools-1",
          role: "assistant",
          content: "Updated endpoint handler.",
          createdAt: "2026-12-17T00:00:00Z",
          toolCalls: [
            {
              id: "tc-1",
              name: "list_files",
              arguments: JSON.stringify({ subdir: "src/lib" }),
              result: "src/lib/endpoint.ts",
              ok: true,
            },
            {
              id: "tc-2",
              name: "update_plan",
              arguments: JSON.stringify({ steps: [{ title: "Audit origin reset", status: "in_progress" }] }),
              result: "ok",
              ok: true,
            },
            {
              id: "tc-3",
              name: "run_command",
              arguments: JSON.stringify({ command: "git\u180Estatus" }),
              result: "blocked",
              ok: false,
            },
            {
              id: "tc-4",
              name: "write_file",
              arguments: JSON.stringify({ path: "src/lib/endpoint.ts", content: "new" }),
              result: "Wrote src/lib/endpoint.ts",
              ok: true,
              filePath: "src/lib/endpoint.ts",
              checkpointId: "cp-1",
              reverted: false,
              diff: "--- a/src/lib/endpoint.ts\n+++ b/src/lib/endpoint.ts\n@@ -1,1 +1,1 @@\n-old\n+new",
            },
            {
              id: "tc-5",
              name: "write_file",
              arguments: JSON.stringify({ path: "src/lib/old.ts", content: "x" }),
              result: "Wrote src/lib/old.ts",
              ok: true,
              checkpointId: "cp-2",
              reverted: true,
              diff: "--- a/src/lib/old.ts\n+++ b/src/lib/old.ts\n@@ -1,1 +1,1 @@\n-a\n+x",
            },
          ],
        }}
      />,
    );
    // 1) A finished turn shows no extra "Complete" badge; compact 1-line tool summaries (including subdir, steps fallback, and U+180E escaping)
    expect(htmlEn).not.toContain("assistant-activity-state");
    expect(htmlEn).not.toContain(">Complete<");
    expect(htmlEn).toContain("src/lib</span>");
    expect(htmlEn).toContain("Audit origin reset</span>");
    expect(htmlEn).toContain("git⟦U+180E⟧status");
    expect(htmlEn).toContain("is-error");
    // Tool results remain collapsed until clicked
    expect(htmlEn).not.toContain('class="activity-tool-result"');
    // 2) Standalone file diff block strips ---/+++ headers and renders Revert / Reverted
    expect(htmlEn).toContain('class="activity-file-diffs"');
    expect(htmlEn).not.toContain("--- a/src/lib/endpoint.ts");
    expect(htmlEn).not.toContain("+++ b/src/lib/endpoint.ts");
    expect(htmlEn).toContain(">Revert</button>");
    expect(htmlEn).toContain(">Reverted</span>");
    // Fallback diffTargetPath extracted src/lib/old.ts from +++ b/ header
    expect(htmlEn).toContain('title="src/lib/old.ts"');

    // 3) Streaming disables Revert button and keeps In progress state
    const htmlStreaming = renderStatic(
      <MessageBubble
        isStreaming={true}
        message={{
          id: "msg-tools-2",
          role: "assistant",
          content: "",
          createdAt: "2026-12-17T00:00:00Z",
          toolCalls: [
            {
              id: "tc-s1",
              name: "write_file",
              arguments: "{}",
              result: "ok",
              ok: true,
              filePath: "a.ts",
              checkpointId: "cp-s1",
              diff: "--- a/a.ts\n+++ b/a.ts\n@@ -1 +1 @@\n-1\n+2",
            },
          ],
        }}
      />,
    );
    expect(htmlStreaming).toContain("In progress");
    expect(htmlStreaming).not.toContain("is-complete");
    expect(htmlStreaming).toMatch(/<button[^>]*class="activity-file-diff-action"[^>]*disabled=""/);
  });

  test("a reply with thinking but no answer opens the thinking and says so", () => {
    seedStore("en", false);
    const render = (content: string, canRegenerate: boolean) =>
      renderStatic(
        <MessageBubble
          isStreaming={false}
          canRegenerate={canRegenerate}
          onRegenerate={() => {}}
          message={{
            id: "msg-empty-1",
            role: "assistant",
            content,
            reasoning: "Draft kept in the thinking.",
            createdAt: "2026-12-24T00:00:00Z",
          }}
        />,
      );

    const last = render("", true);
    expect(last).toContain('data-open="true"');
    expect(last).toContain("There is no answer text. Try regenerating.");
    // An older reply has no Regenerate button, so it must not suggest one
    const older = render("", false);
    expect(older).toContain("There is no answer text.");
    expect(older).not.toContain("Try regenerating");
    // A normal reply keeps its thinking collapsed
    const normal = render("Answer.", true);
    expect(normal).toContain('data-open="false"');
    expect(normal).not.toContain("There is no answer text");
  });

  test("compare view says there is no answer when a slot has only thinking and whitespace", () => {
    seedStore("en", false);
    const slot = { isStreaming: false, error: null, metrics: null };
    const previous = useChatStore.getState().compareResults;
    useChatStore.setState({
      compareResults: {
        left: { ...slot, content: " \n", reasoning: "Only thinking." },
        right: { ...slot, content: "Answer.", reasoning: "" },
      },
    });
    const html = renderStatic(<CompareView />);
    useChatStore.setState({ compareResults: previous });
    expect(html.split("There is no answer text.").length - 1).toBe(1);
    expect(html).not.toContain("Enter a prompt to run");
  });

  test("a finished reply shows the right result under a wrong calculation and keeps its text", () => {
    seedStore("en", false);
    const render = (content: string, extra: { isStreaming?: boolean; role?: "user" | "assistant" } = {}) =>
      renderStatic(
        <MessageBubble
          isStreaming={extra.isStreaming ?? false}
          message={{
            id: "msg-calc-1",
            role: extra.role ?? "assistant",
            content,
            createdAt: "2026-12-24T00:00:00Z",
          }}
        />,
      );
    const wrong = "Total: 3480 + 1250 = 4,630";
    const html = render(wrong);
    expect(html).toContain("arithmetic-check");
    expect(html).toContain("<strong>4,730</strong>");
    expect(html).toContain("(the answer says 4,630)");
    expect(html).toContain(wrong);

    expect(render("Total: 3480 + 1250 = 4,730")).not.toContain("arithmetic-check");
    expect(render(wrong, { isStreaming: true })).not.toContain("arithmetic-check");
    expect(render(wrong, { role: "user" })).not.toContain("arithmetic-check");
    // Thinking is not part of the answer
    expect(render("<think>1 + 1 = 3</think>Done.")).not.toContain("arithmetic-check");

    const many = render(Array.from({ length: 7 }, (_, i) => `${i} + 1 = 99`).join("\n"));
    expect(many.match(/the answer says/g)).toHaveLength(5);
    expect(many).toContain("2 more");
  });
});
