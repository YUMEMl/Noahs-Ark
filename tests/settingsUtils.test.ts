import { describe, expect, test } from "bun:test";
import { APP_VERSION, resolveLanguage, tr } from "../src/lib/i18n";
import {
  applyDownloadedModelToServerConfig,
  areCompanionGgufPathsCompatible,
  buildExternalToolLaunchSnippets,
  deriveModelAliasFromPath,
  extractModelFamilyTag,
  formatCompactCtx,
  formatSamplingValue,
  isRunnableMainGgufName,
  maskServerLogLine,
  notifyTurnCompletedIfBackground,
  parseClampedFloat,
  pickBestCompatibleMmproj,
  withSyncedModelPath,
} from "../src/lib/settingsUtils";
import { useChatStore } from "../src/store/chatStore";

describe("v2.7.0 settings utilities & native features", () => {
  test("maskServerLogLine masks Bearer tokens, API keys, and prompt JSON payloads", () => {
    const authLine = "POST /v1/chat/completions Authorization: Bearer sk-secret-123456";
    const maskedAuth = maskServerLogLine(authLine);
    expect(maskedAuth).not.toContain("sk-secret-123456");
    expect(maskedAuth).toContain("Bearer [MASKED]");

    const bodyLine = '{"model":"mimo","content":"極秘の設計メモ","prompt":"秘密質問"}';
    const maskedBody = maskServerLogLine(bodyLine);
    expect(maskedBody).not.toContain("極秘の設計メモ");
    expect(maskedBody).not.toContain("秘密質問");
    expect(maskedBody).toContain('"content":"[MASKED]"');
    expect(maskedBody).toContain('"prompt":"[MASKED]"');

    const safeLine = "slot print_timing: eval time = 24.8 ms / 8 tokens";
    expect(maskServerLogLine(safeLine)).toBe(safeLine);
  });

  test("formatCompactCtx renders K suffixes cleanly", () => {
    expect(formatCompactCtx(32768)).toBe("32K");
    expect(formatCompactCtx(16384)).toBe("16K");
    expect(formatCompactCtx(8192)).toBe("8K");
    expect(formatCompactCtx(512)).toBe("512");
  });

  test("clearServerLogs empties log buffer while preserving running status", () => {
    useChatStore.setState({
      serverStatus: {
        running: true,
        pid: 4242,
        url: "http://127.0.0.1:1235",
        logs: ["line 1", "line 2"],
      },
    });
    useChatStore.getState().clearServerLogs();
    const st = useChatStore.getState().serverStatus;
    expect(st.running).toBe(true);
    expect(st.pid).toBe(4242);
    expect(st.logs).toEqual([]);
  });

  test("notifyTurnCompletedIfBackground safely no-ops when disabled or without DOM", () => {
    expect(notifyTurnCompletedIfBackground(false, "テスト")).toBe(false);
    expect(notifyTurnCompletedIfBackground(undefined, "テスト")).toBe(false);
    // Bun headless test environment has no document -> returns false without throwing
    expect(notifyTurnCompletedIfBackground(true, "テスト")).toBe(false);
  });

  test("Auto-Router state stays single-source synchronized in chatStore across Chat and Settings", () => {
    useChatStore.setState({
      config: {
        apiUrl: "http://127.0.0.1:1235",
        apiKey: "",
        defaultModel: "mimo-9b",
        systemPrompt: "",
        defaultParams: {
          temperature: 0.7,
          topP: 0.9,
          topK: null,
          minP: null,
          repeatPenalty: null,
          maxTokens: 2048,
          seed: null,
          grammar: null,
        },
        promptPresets: [],
        profiles: [],
        ui: {
          theme: "dark",
          accent: "blue",
          fontSize: "md",
          sidebarCollapsed: false,
          rightDrawerOpen: false,
          showStatusBar: false,
        },
        rag: { enabled: false, topK: 4, minScore: 0.15 },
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
        permissionLevel: "off",
        workspaceDir: "",
        agentMode: false,
        webSearchEnabled: false,
        router: {
          enabled: true,
          apiUrl: "http://127.0.0.1:1236",
          model: "scratch-126m-v2",
          timeoutMs: 1500,
          codeDryMultiplier: 0.8,
          autoEnableRag: true,
          autoEnableAgent: true,
        },
      },
    });
    expect(useChatStore.getState().config?.router?.enabled).toBe(true);
    useChatStore.setState((s) => ({
      config: s.config
        ? { ...s.config, router: { ...s.config.router!, enabled: false } }
        : null,
    }));
    expect(useChatStore.getState().config?.router?.enabled).toBe(false);
  });

  test("handleServerStatus tracks 3-tier starting/ready/error lifecycle cleanly", () => {
    const store = useChatStore.getState();
    store.handleServerStatus({
      running: true,
      pid: 1234,
      url: "http://127.0.0.1:1235",
      logs: ["[launcher] started main"],
      phase: "starting",
      mainExternal: false,
      routerRunning: true,
      routerExternal: false,
      routerPid: 5678,
      routerUrl: "http://127.0.0.1:1236",
      lastError: null,
    });
    expect(useChatStore.getState().serverStatus.phase).toBe("starting");
    expect(useChatStore.getState().serverStatus.routerRunning).toBe(true);
    expect(useChatStore.getState().serverStatus.routerPid).toBe(5678);

    store.handleServerStatus({
      running: false,
      pid: null,
      url: "http://127.0.0.1:1235",
      logs: [],
      phase: "error",
      lastError: "port 1235 busy",
    });
    expect(useChatStore.getState().serverStatus.phase).toBe("error");
    expect(useChatStore.getState().lastError).toBe("port 1235 busy");
  });

  test("i18n helper switches ja/en cleanly and exposes APP_VERSION", () => {
    expect(APP_VERSION).toMatch(/^\d+\.\d+\.\d+$/);
    expect(resolveLanguage(undefined)).toBe("ja");
    expect(resolveLanguage("ja")).toBe("ja");
    expect(resolveLanguage("en")).toBe("en");
    expect(tr("ja", "設定", "Settings")).toBe("設定");
    expect(tr("en", "設定", "Settings")).toBe("Settings");
  });

  test("buildExternalToolLaunchSnippets generates clean CLI commands for Claude/OpenCode/Codex/Cline", () => {
    const snippets = buildExternalToolLaunchSnippets({
      serverUrl: "http://0.0.0.0:1235",
      model: "noahs-ark-9b",
    });
    expect(snippets.claudeCli).toBe(
      "noahs-ark-cli launch claude --url http://127.0.0.1:1235 --model noahs-ark-9b",
    );
    expect(snippets.opencodeCli).toContain("launch opencode");
    expect(snippets.codexCli).toContain("launch codex");
    expect(snippets.clineCli).toContain("launch cline");
  });

  test("deriveModelAliasFromPath and withSyncedModelPath keep modelAlias synced and CLI-safe", () => {
    expect(
      deriveModelAliasFromPath(
        "C:\\Users\\sunna\\.lmstudio\\models\\y0mes\\Noahs-Ark-9B-GGUF\\Noahs-Ark-9B-Q8_0.gguf",
      ),
    ).toBe("Noahs-Ark-9B-Q8_0");
    expect(deriveModelAliasFromPath("/models/--weird model (v2)!!.gguf")).toBe(
      "weird-model-v2",
    );
    expect(deriveModelAliasFromPath("C:\\models\\日本語モデル.gguf")).toBe("");
    expect(
      deriveModelAliasFromPath(`/models/${"a".repeat(80)}.gguf`).length,
    ).toBeLessThanOrEqual(48);

    const switched = withSyncedModelPath(
      {
        modelPath: "C:\\models\\Huihui-Qwen3.6-35B-A3B-Q4_K_M.gguf",
        modelAlias: "Huihui-Qwen3.6-35B-A3B",
      },
      "C:\\Users\\sunna\\.lmstudio\\models\\y0mes\\Noahs-Ark-9B-Q8_0.gguf",
    );
    expect(switched.modelAlias).toBe("Noahs-Ark-9B-Q8_0");

    // Same path preserves user's custom alias
    const unchanged = withSyncedModelPath(
      {
        modelPath: "C:\\models\\Noahs-Ark-9B-Q8_0.gguf",
        modelAlias: "my-custom-alias",
      },
      "C:\\models\\Noahs-Ark-9B-Q8_0.gguf",
    );
    expect(unchanged.modelAlias).toBe("my-custom-alias");

    // Non-ASCII stem clears stale alias instead of leaving old model name
    const nonAscii = withSyncedModelPath(
      {
        modelPath: "C:\\models\\Huihui-Qwen3.6-35B-A3B.gguf",
        modelAlias: "Huihui-Qwen3.6-35B-A3B",
      },
      "C:\\models\\日本語モデル.gguf",
    );
    expect(nonAscii.modelAlias).toBe("");
  });

  test("parseClampedFloat and formatSamplingValue handle clamping, full-width input, and invalid strings", () => {
    expect(parseClampedFloat("0.65", 0, 2)).toBe(0.65);
    expect(parseClampedFloat("０．７５", 0, 2)).toBe(0.75);
    expect(parseClampedFloat(".85", 0.01, 1)).toBe(0.85);
    expect(parseClampedFloat("5", 0, 2)).toBe(2);
    expect(parseClampedFloat("-1", 0, 2)).toBe(0);
    expect(parseClampedFloat("0", 0.01, 1)).toBe(0.01);
    expect(parseClampedFloat("0.955", 0.01, 1)).toBe(0.955);
    expect(parseClampedFloat("", 0, 2)).toBeNull();
    expect(parseClampedFloat("abc", 0, 2)).toBeNull();
    expect(parseClampedFloat("0.6.5", 0, 2)).toBeNull();

    expect(formatSamplingValue(0)).toBe("0.00");
    expect(formatSamplingValue(0.6)).toBe("0.60");
    expect(formatSamplingValue(0.85)).toBe("0.85");
    expect(formatSamplingValue(0.955)).toBe("0.955");
  });

  test("areCompanionGgufPathsCompatible avoids flat Model Hub mismatches while supporting LM Studio repo subfolders", () => {
    const flatModels = "C:\\Users\\demo\\AppData\\Roaming\\io.github.yumeml.noahs-ark\\models";
    const noah9b = `${flatModels}\\Noahs-Ark-9B-Q4_K_M.gguf`;
    const noahMmproj = `${flatModels}\\Noahs-Ark-9B-mmproj-F16.gguf`;
    const qwenDflash = `${flatModels}\\Qwen3.5-9B-DFlash-Q4_K_M.gguf`;
    const llama3b = `${flatModels}\\Llama-3.2-3B-Instruct-Q4_K_M.gguf`;
    const genericMmprojInFlat = `${flatModels}\\mmproj-model-f16.gguf`;

    expect(extractModelFamilyTag(noah9b)).toBe("qwen3.5-9b");
    expect(extractModelFamilyTag(noahMmproj)).toBe("qwen3.5-9b");
    expect(extractModelFamilyTag(qwenDflash)).toBe("qwen3.5-9b");
    expect(extractModelFamilyTag(genericMmprojInFlat)).toBeNull();

    expect(areCompanionGgufPathsCompatible(noah9b, noahMmproj)).toBe(true);
    expect(areCompanionGgufPathsCompatible(noah9b, qwenDflash)).toBe(true);
    expect(areCompanionGgufPathsCompatible(llama3b, noahMmproj)).toBe(false);
    expect(areCompanionGgufPathsCompatible(llama3b, qwenDflash)).toBe(false);
    expect(areCompanionGgufPathsCompatible(llama3b, genericMmprojInFlat)).toBe(false);

    const lmsSubdir = "C:\\Users\\demo\\.lmstudio\\models\\ggml-org\\gemma-3-12b-it-GGUF";
    expect(
      areCompanionGgufPathsCompatible(
        `${lmsSubdir}\\gemma-3-12b-it-Q4_K_M.gguf`,
        `${lmsSubdir}\\mmproj-model-f16.gguf`,
      ),
    ).toBe(true);
  });

  test("applyDownloadedModelToServerConfig composes concurrent Hub downloads without clobbering and resets incompatible companions", () => {
    const base = {
      binaryPath: "",
      modelPath: "",
      host: "127.0.0.1",
      port: 1235,
      ctxSize: 32768,
      gpuLayers: 99,
      kvCacheType: "q8_0" as const,
      flashAttn: true,
      autoStart: false,
      autoStopOnExit: true,
      modelAlias: "local",
      withVision: false,
      mmprojPath: "",
      launchRouter: false,
      routerModelPath: "",
      routerPort: 1236,
      routerAlias: "noahs-ark-router-126m",
      routerCpuOnly: false,
      specMode: "off" as const,
      specDraftModelPath: "",
      specDraftNMax: 8,
      cacheReuse: 0,
    };

    const s1 = applyDownloadedModelToServerConfig(base, "runtime", "C:\\rt\\llama-server.exe");
    const s2 = applyDownloadedModelToServerConfig(s1, "main", "C:\\models\\Noahs-Ark-9B-Q4_K_M.gguf");
    const s3 = applyDownloadedModelToServerConfig(s2, "vision", "C:\\models\\Noahs-Ark-9B-mmproj-F16.gguf");
    const s4 = applyDownloadedModelToServerConfig(s3, "draft", "C:\\models\\Qwen3.5-9B-DFlash-Q4_K_M.gguf");
    const s5 = applyDownloadedModelToServerConfig(s4, "router", "C:\\models\\Noahs-Ark-Router-126M.gguf");

    expect(s5.binaryPath).toBe("C:\\rt\\llama-server.exe");
    expect(s5.modelPath).toBe("C:\\models\\Noahs-Ark-9B-Q4_K_M.gguf");
    expect(s5.withVision).toBe(true);
    expect(s5.mmprojPath).toBe("C:\\models\\Noahs-Ark-9B-mmproj-F16.gguf");
    expect(s5.specMode).toBe("dflash");
    expect(s5.launchRouter).toBe(true);

    // Switching main model to an incompatible family automatically turns off incompatible mmproj & dflash
    const s6 = applyDownloadedModelToServerConfig(s5, "main", "C:\\models\\Llama-3.2-3B-Instruct-Q4_K_M.gguf");
    expect(s6.withVision).toBe(false);
    expect(s6.specMode).toBe("off");
    expect(s6.launchRouter).toBe(true);

    // Auxiliary weights are excluded from main GGUF selectors
    expect(isRunnableMainGgufName("Noahs-Ark-9B-Q4_K_M.gguf")).toBe(true);
    expect(isRunnableMainGgufName("drafts-assistant-7b.gguf")).toBe(true);
    expect(isRunnableMainGgufName("Noahs-Ark-9B-mmproj-F16.gguf")).toBe(false);
    expect(isRunnableMainGgufName("Qwen3.5-9B-DFlash-Q4_K_M.gguf")).toBe(false);
    expect(isRunnableMainGgufName("Noahs-Ark-Router-126M.gguf")).toBe(false);
    expect(isRunnableMainGgufName("Qwen3-draft-0.6B.gguf")).toBe(false);
  });

  test("pickBestCompatibleMmproj prefers dedicated model stem and sibling folder over larger parent-family mmproj", () => {
    const noahMain = "C:\\models\\y0mes\\Noahs-Ark-9B-GGUF\\Noahs-Ark-9B-Q4_K_M.gguf";
    const qwenMain = "C:\\models\\lmstudio-community\\Qwen3.5-9B-GGUF\\Qwen3.5-9B-Q4_K_M.gguf";
    const llamaMain = "C:\\models\\Llama-3.2-3B-Instruct-Q4_K_M.gguf";
    const qwenMmproj = {
      name: "mmproj-Qwen3.5-9B-BF16.gguf",
      path: "C:\\models\\lmstudio-community\\Qwen3.5-9B-GGUF\\mmproj-Qwen3.5-9B-BF16.gguf",
      sizeMb: 879,
    };
    const noahMmproj = {
      name: "Noahs-Ark-9B-mmproj-F16.gguf",
      path: "C:\\models\\y0mes\\Noahs-Ark-9B-GGUF\\Noahs-Ark-9B-mmproj-F16.gguf",
      sizeMb: 875,
    };

    expect(
      pickBestCompatibleMmproj(noahMain, [qwenMmproj, noahMmproj], qwenMmproj.path),
    ).toBe(noahMmproj.path);
    expect(
      pickBestCompatibleMmproj(qwenMain, [qwenMmproj, noahMmproj], noahMmproj.path),
    ).toBe(qwenMmproj.path);
    expect(
      pickBestCompatibleMmproj(llamaMain, [qwenMmproj, noahMmproj], noahMmproj.path),
    ).toBeNull();
  });
});
