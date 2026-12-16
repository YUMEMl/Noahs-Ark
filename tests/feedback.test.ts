import { beforeEach, describe, expect, test } from "bun:test";
import { mergeClipboardIntoPrompt } from "../src/components/QuickAskModal";
import { parseImportedSessionJson } from "../src/lib/exportMarkdown";
import { localizeParamPreset } from "../src/lib/presetLocalization";
import { useChatStore } from "../src/store/chatStore";
import type { ParamPreset } from "../src/types/llm";

const setLanguage = (language: "ja" | "en") =>
  useChatStore.setState({ config: { ui: { language } } as never });

describe("operation errors are reported apart from generation errors", () => {
  beforeEach(() => {
    useChatStore.setState({ lastError: null, toast: null, config: null });
  });

  test("showError raises an error toast with a localized summary", () => {
    setLanguage("en");
    useChatStore
      .getState()
      .showError("名前を変更できませんでした", "Couldn't rename the chat", new Error("disk full"));
    const toast = useChatStore.getState().toast;
    expect(toast?.tone).toBe("error");
    expect(toast?.message).toBe("Couldn't rename the chat: disk full");
    expect(useChatStore.getState().lastError).toBeNull();
  });

  test("a failed save returns false, shows an error toast, and never touches lastError", async () => {
    setLanguage("ja");
    // テスト環境には Tauri の IPC が無いので、呼び出しは必ず失敗する
    const ok = await useChatStore.getState().renameSession("missing", "新しい名前");
    expect(ok).toBe(false);
    const state = useChatStore.getState();
    expect(state.lastError).toBeNull();
    expect(state.toast?.tone).toBe("error");
    expect(state.toast?.message.startsWith("名前を変更できませんでした")).toBe(true);
  });

  test("a newer toast replaces an older one even when the text is the same", () => {
    const { showToast } = useChatStore.getState();
    showToast("保存しました");
    const first = useChatStore.getState().toast?.id;
    showToast("保存しました");
    expect(useChatStore.getState().toast?.id).not.toBe(first);
  });
});

describe("Quick Ask clipboard paste keeps what was typed", () => {
  test("plain paste inserts at the cursor", () => {
    expect(mergeClipboardIntoPrompt("abcdef", "XY", "", 3)).toEqual({
      text: "abcXYdef",
      cursor: 5,
    });
  });

  test("plain paste without a cursor appends", () => {
    expect(mergeClipboardIntoPrompt("draft", "!", "", null).text).toBe("draft!");
  });

  test("an empty clipboard leaves the draft as it is", () => {
    expect(mergeClipboardIntoPrompt("draft", "", "", 2).text).toBe("draft");
  });

  test("a preset puts the instruction and clipboard first and keeps the draft after it", () => {
    const res = mergeClipboardIntoPrompt("箇条書きで", "本文", "要約して:\n\n", null);
    expect(res.text).toBe("要約して:\n\n本文\n\n箇条書きで");
    expect(res.cursor).toBe("要約して:\n\n本文".length);
  });
});

describe("session import validation keeps valid images", () => {
  const png = "data:image/png;base64,iVBORw0KGgo=";

  test("valid images survive and unsafe ones are dropped", () => {
    const raw = JSON.stringify({
      title: "画像つき",
      messages: [
        {
          id: "m1",
          role: "user",
          content: "見て",
          images: [
            { name: "ok.png", mimeType: "image/png", dataUrl: png },
            { name: "svg.svg", mimeType: "image/svg+xml", dataUrl: "data:image/svg+xml;base64,PHN2Zz4=" },
            { name: "lie.png", mimeType: "image/png", dataUrl: "data:image/jpeg;base64,AAAA" },
            "not an object",
          ],
        },
      ],
    });
    const session = parseImportedSessionJson(raw);
    expect(session.messages[0].images).toEqual([
      { name: "ok.png", mimeType: "image/png", dataUrl: png },
    ]);
  });
});

describe("built-in parameter preset descriptions", () => {
  const preset: ParamPreset = {
    id: "preset-local-dry",
    name: "ローカル長文・反復抑制 (DRY)",
    description: "llama.cpp DRY サンプラー有効・長文のループ崩壊を強力に抑制",
    params: {
      temperature: 0.7,
      topP: 0.9,
      topK: null,
      minP: null,
      repeatPenalty: null,
      maxTokens: 2048,
      seed: null,
      grammar: null,
    },
  };

  test("Japanese UI shows the calmer description for the stored built-in text", () => {
    const ja = localizeParamPreset(preset, "ja");
    expect(ja.description).not.toContain("強力");
    expect(ja.name).toBe(preset.name);
  });

  test("a description the user edited is left alone", () => {
    const edited = { ...preset, description: "自分用のメモ" };
    expect(localizeParamPreset(edited, "ja").description).toBe("自分用のメモ");
  });
});
