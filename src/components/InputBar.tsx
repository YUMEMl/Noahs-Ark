import {
  ArrowUp,
  BookOpen,
  Bot,
  FileCode2,
  FileText,
  Film,
  Globe,
  Mic,
  MicOff,
  Plane,
  Route,
  Square,
  X,
} from "lucide-react";
import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type ClipboardEvent,
  type SetStateAction,
  type DragEvent,
  type KeyboardEvent,
} from "react";
import {
  MAX_ATTACHMENTS_PER_MESSAGE,
  MAX_EXTRACTABLE_DOC_BYTES,
  composePromptWithAttachments,
  formatBytes,
  isExtractableDocumentFile,
  isSupportedImageFile,
  isSupportedVideoFile,
  processVideoAttachment,
  readFileAsBase64,
  readGeneralFileSafely,
  readImageFileAsAttachment,
  validateAttachmentCandidate,
  validateImageCandidate,
} from "../lib/attachments";
import { formatSessionAsMarkdown } from "../lib/exportMarkdown";
import { formatCompactCtx } from "../lib/settingsUtils";
import { resolveLanguage, tr } from "../lib/i18n";
import { localizePromptPreset } from "../lib/presetLocalization";
import { tauriApi } from "../lib/tauri";
import { estimateSessionContextTokens } from "../lib/tokenEstimate";
import { useChatStore } from "../store/chatStore";
import { useOverlay } from "../lib/overlayStack";
import { ModelProfileUsagePicker } from "./input/ModelProfileUsagePicker";
import { PermissionPicker } from "./input/PermissionPicker";
import { PlusActionMenu } from "./input/PlusActionMenu";
import { openImageLightbox } from "./ImageLightbox";
import {
  DEFAULT_AUTO_ROUTER_CONFIG,
  type AttachedFile,
  type ImageAttachment,
  type PermissionLevel,
} from "../types/llm";

interface SpeechRecognitionResultEventLike {
  results: {
    length: number;
    [index: number]: {
      0?: { transcript?: string };
    };
  };
}

interface SpeechRecognitionErrorEventLike {
  error?: string;
}

interface SpeechRecognitionInstance {
  lang: string;
  interimResults: boolean;
  continuous: boolean;
  onresult: ((event: SpeechRecognitionResultEventLike) => void) | null;
  onerror: ((event: SpeechRecognitionErrorEventLike) => void) | null;
  onend: (() => void) | null;
  start: () => void;
  stop: () => void;
}

type SpeechRecognitionCtor = new () => SpeechRecognitionInstance;

interface InputBarProps {
  centered?: boolean;
}


const VOICE_UNSUPPORTED_KEY = "noahs-ark.voice-unsupported";

/**
 * Errors that mean the built-in speech service won't work in this WebView at all (not a
 * one-off such as silence or a denied microphone prompt). After one of these, the mic
 * button guides to Windows dictation (Win+H) instead of failing again.
 */
export function isPermanentVoiceFailure(error: string | undefined): boolean {
  return error === "service-not-allowed" || error === "network";
}

function readVoiceUnsupported(): boolean {
  try {
    return window.localStorage.getItem(VOICE_UNSUPPORTED_KEY) === "1";
  } catch {
    return false;
  }
}

type ComposerMenu = "plus" | "perm" | "model" | null;

/** Opening one composer menu closes the others; closing a menu that isn't open changes nothing. */
export function nextComposerMenu(
  prev: ComposerMenu,
  menu: Exclude<ComposerMenu, null>,
  v: SetStateAction<boolean>,
): ComposerMenu {
  const isOpen = prev === menu;
  const wantOpen = typeof v === "function" ? v(isOpen) : v;
  if (wantOpen) return menu;
  return isOpen ? null : prev;
}

export function InputBar({ centered = false }: InputBarProps) {
  const [text, setText] = useState("");
  const [attachments, setAttachments] = useState<AttachedFile[]>([]);
  const [images, setImages] = useState<ImageAttachment[]>([]);
  const [imageSizes, setImageSizes] = useState<number[]>([]);
  const [attachError, setAttachError] = useState<string | null>(null);
  const [attachProcessing, setAttachProcessing] = useState(false);
  const [dragging, setDragging] = useState(false);
  // One state for the composer's menus, so at most one is ever open (it used to be three
  // booleans that each menu closed by hand, and the keyboard could open two at once).
  const [openMenu, setOpenMenu] = useState<ComposerMenu>(null);
  const [usagePanelOpen, setUsagePanelOpen] = useState(false);
  const plusMenuOpen = openMenu === "plus";
  const permMenuOpen = openMenu === "perm";
  const modelMenuOpen = openMenu === "model";
  const setPlusMenuOpen = useCallback(
    (v: SetStateAction<boolean>) => setOpenMenu((prev) => nextComposerMenu(prev, "plus", v)),
    [],
  );
  const setPermMenuOpen = useCallback(
    (v: SetStateAction<boolean>) => setOpenMenu((prev) => nextComposerMenu(prev, "perm", v)),
    [],
  );
  const setModelMenuOpen = useCallback(
    (v: SetStateAction<boolean>) => setOpenMenu((prev) => nextComposerMenu(prev, "model", v)),
    [],
  );
  const [slashIndex, setSlashIndex] = useState(0);
  const [mentionIndex, setMentionIndex] = useState(0);
  const [mentionDismissed, setMentionDismissed] = useState(false);
  // Esc で閉じたスラッシュ候補（入力は消さない。次に文字を打つとまた開く）
  const [slashDismissed, setSlashDismissed] = useState(false);
  const [listening, setListening] = useState(false);
  // Remembered across launches: once speech recognition is known not to work here, the
  // mic button points to Win+H instead of trying again.
  const [voiceUnsupported, setVoiceUnsupported] = useState(readVoiceUnsupported);
  const [historyCursor, setHistoryCursor] = useState<number | null>(null);
  const [slashFeedback, setSlashFeedback] = useState<string | null>(null);

  const fileInputRef = useRef<HTMLInputElement | null>(null);
  const textareaRef = useRef<HTMLTextAreaElement | null>(null);
  const plusMenuRef = useRef<HTMLDivElement | null>(null);
  const permMenuRef = useRef<HTMLDivElement | null>(null);
  const composerShellRef = useRef<HTMLDivElement | null>(null);
  const modelMenuRef = useRef<HTMLDivElement | null>(null);
  const recognitionRef = useRef<SpeechRecognitionInstance | null>(null);
  const sendingRef = useRef(false);

  const currentSession = useChatStore((s) => s.currentSession);
  const config = useChatStore((s) => s.config);
  const serverCtxSize = useChatStore((s) => s.serverCtxSize);
  const serverSupportsVision = useChatStore((s) => s.serverSupportsVision);
  const gpuTelemetry = useChatStore((s) => s.gpuTelemetry);
  const models = useChatStore((s) => s.models);
  const workspaceFiles = useChatStore((s) => s.workspaceFiles);
  const streamingMessages = useChatStore((s) => s.streamingMessages);
  const compareMode = useChatStore((s) => s.compareMode);
  const isLight = config?.ui.theme === "light";
  const lang = resolveLanguage(config?.ui.language);

  const sendMessage = useChatStore((s) => s.sendMessage);
  const abortCurrentSession = useChatStore((s) => s.abortCurrentSession);
  const compactSession = useChatStore((s) => s.compactSession);
  const compacting = useChatStore((s) => s.compacting);
  const setModel = useChatStore((s) => s.setModel);
  const updateRagConfig = useChatStore((s) => s.updateRagConfig);
  const updatePermissionLevel = useChatStore((s) => s.updatePermissionLevel);
  const setAgentMode = useChatStore((s) => s.setAgentMode);
  const setWebSearchEnabled = useChatStore((s) => s.setWebSearchEnabled);
  const setOfflineMode = useChatStore((s) => s.setOfflineMode);
  const showToast = useChatStore((s) => s.showToast);
  const setRouterConfig = useChatStore((s) => s.setRouterConfig);
  const routerCfg = config?.router ?? DEFAULT_AUTO_ROUTER_CONFIG;
  const refreshWorkspaceFiles = useChatStore((s) => s.refreshWorkspaceFiles);
  const createSession = useChatStore((s) => s.createSession);
  const createTemporarySession = useChatStore((s) => s.createTemporarySession);
  const clearCurrentSession = useChatStore((s) => s.clearCurrentSession);
  const setCompareMode = useChatStore((s) => s.setCompareMode);
  const setSystemPrompt = useChatStore((s) => s.setSystemPrompt);
  const openRightDrawerTab = useChatStore((s) => s.openRightDrawerTab);
  const autoDiscoverAndConnect = useChatStore((s) => s.autoDiscoverAndConnect);

  const userHistory = (currentSession?.messages ?? [])
    .filter((m) => m.role === "user" && m.content.trim().length > 0)
    .map((m) => m.content);

  const handleCaptureScreen = async () => {
    if (images.length + attachments.length >= MAX_ATTACHMENTS_PER_MESSAGE) {
      setAttachError(
        tr(
          lang,
          `添付ファイルは最大 ${MAX_ATTACHMENTS_PER_MESSAGE} 件までです`,
          `Maximum ${MAX_ATTACHMENTS_PER_MESSAGE} attachments per message`,
        ),
      );
      return;
    }
    setAttachError(null);
    setAttachProcessing(true);
    try {
      const img = await tauriApi.captureScreenImage(true);
      const approxBytes = Math.round((img.dataUrl.length * 3) / 4);
      setImages((prev) => [...prev, img]);
      setImageSizes((prev) => [...prev, approxBytes]);
      setSlashFeedback(
        tr(
          lang,
          "画面キャプチャを添付しました",
          "Attached screen capture",
        ),
      );
      setTimeout(() => setSlashFeedback(null), 2200);
    } catch (err) {
      setAttachError(err instanceof Error ? err.message : String(err));
    } finally {
      setAttachProcessing(false);
    }
  };

  const slashItems: {
    cmd: string;
    desc: string;
    insertText?: string;
    run?: () => void | Promise<void>;
  }[] = [
    {
      cmd: "/capture",
      desc: tr(
        lang,
        "現在の画面をキャプチャして画像添付",
        "Capture active screen and attach image",
      ),
      run: () => handleCaptureScreen(),
    },
    {
      cmd: "/summarize",
      desc: tr(
        lang,
        "要約プロンプトを入力欄へ挿入",
        "Insert summary prompt template",
      ),
      insertText: tr(
        lang,
        "以下の内容を重要な要点ごとに簡潔に要約してください:\n\n",
        "Summarize the following content into concise bullet points:\n\n",
      ),
    },
    {
      cmd: "/translate",
      desc: tr(
        lang,
        "日英翻訳プロンプトを入力欄へ挿入",
        "Insert JP↔EN translation prompt template",
      ),
      insertText: tr(
        lang,
        "以下を自然な日本語（日本語の場合は自然な英語）に翻訳してください:\n\n",
        "Translate the following into natural English (or Japanese if already English):\n\n",
      ),
    },
    {
      cmd: "/review",
      desc: tr(
        lang,
        "コードレビュー依頼を入力欄へ挿入",
        "Insert code review prompt template",
      ),
      insertText: tr(
        lang,
        "以下のコードのバグ・エッジケース・セキュリティリスク・改善案を具体的に指摘してください:\n\n",
        "Identify bugs, edge cases, security risks, and concrete improvements in this code:\n\n",
      ),
    },
    {
      cmd: "/new",
      desc: tr(lang, "新規チャットを作成", "Create a new chat"),
      run: () => createSession(),
    },
    {
      cmd: "/temp",
      desc: tr(
        lang,
        "一時チャット（履歴・メモリ非保存）を開始",
        "Start a temporary chat (not saved to history/memory)",
      ),
      run: () => createTemporarySession(),
    },
    {
      cmd: "/compact",
      desc: tr(
        lang,
        "過去の会話を要約してコンテキストを圧縮",
        "Summarize earlier turns to compact context",
      ),
      run: async () => {
        const ok = await compactSession(4);
        if (ok) {
          setSlashFeedback(
            tr(
              lang,
              "会話コンテキストを圧縮しました",
              "Conversation context compacted",
            ),
          );
          setTimeout(() => setSlashFeedback(null), 2500);
        }
      },
    },
    {
      cmd: "/agent",
      desc: tr(
        lang,
        `自律エージェントモードを ${config?.agentMode ? "OFF" : "ON"} に切替`,
        `Turn Agent Mode ${config?.agentMode ? "OFF" : "ON"}`,
      ),
      run: async () => {
        if (!config) return;
        await setAgentMode(!config.agentMode);
      },
    },
    {
      cmd: "/web",
      desc: tr(
        lang,
        `Web 検索を${config?.webSearchEnabled ? "オフ" : "オン"}にする`,
        `Turn web search ${config?.webSearchEnabled ? "off" : "on"}`,
      ),
      run: async () => {
        if (!config) return;
        if (config.offlineMode) {
          setSlashFeedback(
            tr(
              lang,
              "オフラインロック中は Web 検索をオンにできません",
              "Turn off Offline Lock to use web search",
            ),
          );
          setTimeout(() => setSlashFeedback(null), 2500);
          return;
        }
        await setWebSearchEnabled(!config.webSearchEnabled);
      },
    },
    {
      cmd: "/offline",
      desc: tr(
        lang,
        `オフラインロックを${config?.offlineMode ? "オフ" : "オン"}にする`,
        `Turn Offline Lock ${config?.offlineMode ? "off" : "on"}`,
      ),
      run: async () => {
        if (!config) return;
        await setOfflineMode(!config.offlineMode);
      },
    },
    {
      cmd: "/memory",
      desc: tr(
        lang,
        "インスペクターのメモリタブを開く",
        "Open the inspector's memory tab",
      ),
      run: () => openRightDrawerTab("memory"),
    },
    {
      cmd: "/clear",
      desc: tr(lang, "現在のチャット履歴をクリア", "Clear current chat history"),
      // Clearing can't be undone, so like "Clear messages" in the menu it takes a second,
      // deliberate step: the toast's button.
      run: () =>
        showToast(
          tr(lang, "このチャットのメッセージをすべて消去しますか？", "Clear all messages in this chat?"),
          "info",
          {
            action: {
              label: tr(lang, "消去する", "Clear"),
              run: () => void clearCurrentSession(),
            },
          },
        ),
    },
    {
      cmd: "/compare",
      desc: tr(
        lang,
        "並列比較モード (Compare) を切替",
        "Toggle side-by-side compare mode",
      ),
      run: () => setCompareMode(!compareMode),
    },
    {
      cmd: "/rag",
      desc: tr(
        lang,
        `ローカル RAG を ${config?.rag.enabled ? "OFF" : "ON"} に切替`,
        `Turn Local RAG ${config?.rag.enabled ? "OFF" : "ON"}`,
      ),
      run: async () => {
        if (!config) return;
        await updateRagConfig({ ...config.rag, enabled: !config.rag.enabled });
      },
    },
    {
      cmd: "/discover",
      desc: tr(
        lang,
        "稼働中のローカルサーバーを自動検出して接続",
        "Auto-discover and connect to running local server",
      ),
      run: async () => {
        const ok = await autoDiscoverAndConnect();
        setSlashFeedback(
          ok
            ? tr(
                lang,
                "ローカルサーバーを検出して接続しました",
                "Detected and connected to local server",
              )
            : tr(
                lang,
                "起動中のローカルサーバーが見つかりませんでした",
                "No running local server found",
              ),
        );
        setTimeout(() => setSlashFeedback(null), 2500);
      },
    },
    {
      cmd: "/server",
      desc: tr(
        lang,
        "インスペクターのサーバータブを開く",
        "Open the inspector's server tab",
      ),
      run: () => openRightDrawerTab("server"),
    },
    {
      cmd: "/export",
      desc: tr(
        lang,
        "現在の会話を Markdown でコピー",
        "Copy current conversation as Markdown",
      ),
      run: async () => {
        if (!currentSession || currentSession.messages.length === 0) return;
        await navigator.clipboard.writeText(
          formatSessionAsMarkdown(currentSession),
        );
        setSlashFeedback(
          tr(
            lang,
            "Markdown をクリップボードへコピーしました",
            "Copied Markdown to clipboard",
          ),
        );
        setTimeout(() => setSlashFeedback(null), 2000);
      },
    },
    {
      cmd: "/auto",
      desc: tr(
        lang,
        `自動振り分けを${routerCfg.enabled ? "オフ" : "オン"}にする`,
        `Turn auto routing ${routerCfg.enabled ? "off" : "on"}`,
      ),
      run: async () => {
        const next = !routerCfg.enabled;
        // 保存に失敗したら（エラーは別に表示される）、成功の文は出さない
        if (!(await setRouterConfig({ ...routerCfg, enabled: next }))) return;
        setSlashFeedback(
          next
            ? tr(lang, "Auto-Router を ON にしました", "Auto-Router enabled")
            : tr(lang, "Auto-Router を OFF にしました", "Auto-Router disabled"),
        );
        setTimeout(() => setSlashFeedback(null), 2000);
      },
    },
    ...(config?.promptPresets ?? []).map((rawPreset) => {
      const p = localizePromptPreset(rawPreset, lang);
      return {
        cmd: `/tpl:${p.name}`,
        desc: tr(
          lang,
          "保存済みプロンプトを入力欄へ挿入",
          "Insert saved prompt template into composer",
        ),
        insertText: `${p.content}\n\n`,
      };
    }),
    ...(config?.promptPresets ?? []).map((rawPreset) => {
      const p = localizePromptPreset(rawPreset, lang);
      return {
        cmd: `/preset:${p.name}`,
        desc: tr(
          lang,
          "System Prompt プリセットを適用",
          "Apply system prompt preset",
        ),
        run: async () => {
          if (!(await setSystemPrompt(p.content))) return;
          setSlashFeedback(
            tr(
              lang,
              `プリセット「${p.name}」を適用しました`,
              `Applied preset "${p.name}"`,
            ),
          );
          setTimeout(() => setSlashFeedback(null), 2000);
        },
      };
    }),
    ...models.slice(0, 6).map((m) => ({
      cmd: `/model:${m}`,
      desc: tr(lang, "モデルを切り替え", "Switch active model"),
      run: async () => {
        await setModel(m);
        setSlashFeedback(
          tr(
            lang,
            `モデルを「${m}」に切り替えました`,
            `Switched model to "${m}"`,
          ),
        );
        setTimeout(() => setSlashFeedback(null), 2000);
      },
    })),
  ];

  const isSlashMode = text.startsWith("/") && !text.includes("\n");
  const slashQuery = isSlashMode ? text.slice(1).toLowerCase() : "";
  const matchedSlash = isSlashMode
    ? slashItems
        .filter(
          (item) =>
            item.cmd.slice(1).toLowerCase().includes(slashQuery) ||
            item.desc.toLowerCase().includes(slashQuery),
        )
        .slice(0, 8)
    : [];

  const executeSlashItem = (item: (typeof slashItems)[number]) => {
    if (compacting) return;
    setSlashIndex(0);
    setHistoryCursor(null);
    if (typeof item.insertText === "string") {
      const next = item.insertText;
      setText(next);
      requestAnimationFrame(() => {
        const el = textareaRef.current;
        if (el) {
          el.focus();
          el.setSelectionRange(next.length, next.length);
        }
      });
      return;
    }
    // 生成中は下書きだけ書ける。コマンドの実行は生成が終わってから。
    if (isStreaming) return;
    setText("");
    void item.run?.();
  };

  // @ Workspace ファイルメンション補完
  const showSlashMenu = isSlashMode && !slashDismissed && matchedSlash.length > 0;
  const mentionMatch = !isSlashMode ? /(?:^|\s)@([^\s@]*)$/.exec(text) : null;
  const isMentionMode = Boolean(mentionMatch && !mentionDismissed);
  const mentionQuery = mentionMatch ? mentionMatch[1].toLowerCase() : "";
  const matchedMentions = isMentionMode
    ? workspaceFiles
        .filter((p) => p.toLowerCase().includes(mentionQuery))
        .slice(0, 8)
    : [];

  useEffect(() => {
    if (isMentionMode && config?.workspaceDir && workspaceFiles.length === 0) {
      void refreshWorkspaceFiles();
    }
  }, [isMentionMode, config?.workspaceDir, workspaceFiles.length, refreshWorkspaceFiles]);

  // Tell Rust where the composer is, so approval windows open right above it.
  useEffect(() => {
    const shell = composerShellRef.current;
    if (!shell || typeof ResizeObserver === "undefined") return;
    let last = "";
    let frame = 0;
    const report = () => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() => {
        const rect = shell.getBoundingClientRect();
        const key = `${Math.round(rect.left)}:${Math.round(rect.top)}:${Math.round(rect.width)}`;
        if (key === last || rect.width === 0) return;
        last = key;
        void tauriApi
          .setComposerAnchor(rect.left, rect.top, rect.width)
          .catch(() => undefined);
      });
    };
    const observer = new ResizeObserver(report);
    observer.observe(shell);
    observer.observe(document.body);
    window.addEventListener("resize", report);
    // The sidebar or inspector can move the composer sideways without resizing it.
    const timer = window.setInterval(report, 1000);
    report();
    return () => {
      cancelAnimationFrame(frame);
      window.clearInterval(timer);
      observer.disconnect();
      window.removeEventListener("resize", report);
    };
  }, []);

  useEffect(() => {
    return () => {
      try {
        recognitionRef.current?.stop();
      } catch {
        // ignore
      }
    };
  }, []);

  const selectMentionFile = async (relPath: string) => {
    setMentionIndex(0);
    setMentionDismissed(true);
    setText((prev) => prev.replace(/@([^\s@]*)$/, `@${relPath} `));

    if (attachments.some((a) => a.name === relPath)) {
      return;
    }
    if (images.length + attachments.length >= MAX_ATTACHMENTS_PER_MESSAGE) {
      setAttachError(
        tr(
          lang,
          `添付ファイルは最大 ${MAX_ATTACHMENTS_PER_MESSAGE} 件までです`,
          `Maximum ${MAX_ATTACHMENTS_PER_MESSAGE} attachments per message`,
        ),
      );
      return;
    }
    setAttachError(null);
    try {
      const content = await tauriApi.readWorkspaceFile(relPath);
      const item: AttachedFile = {
        id:
          typeof crypto !== "undefined" && "randomUUID" in crypto
            ? crypto.randomUUID()
            : `ws-${Date.now()}-${Math.random()}`,
        name: relPath,
        size: new TextEncoder().encode(content).byteLength,
        kind: "text",
        content,
      };
      setAttachments((prev) =>
        prev.some((a) => a.name === relPath) ? prev : [...prev, item],
      );
    } catch (err) {
      setAttachError(
        tr(
          lang,
          `@${relPath} の読み込みに失敗しました: ${err instanceof Error ? err.message : String(err)}`,
          `Failed to read @${relPath}: ${err instanceof Error ? err.message : String(err)}`,
        ),
      );
    }
  };

  const rememberVoiceUnsupported = () => {
    setVoiceUnsupported(true);
    try {
      window.localStorage.setItem(VOICE_UNSUPPORTED_KEY, "1");
    } catch {
      // Not saved; the guide still shows for this run.
    }
  };

  const showDictationGuide = () => {
    // Win+H types into the focused field, so put the cursor in the message box first.
    textareaRef.current?.focus();
    showToast(
      tr(
        lang,
        "このアプリ内の音声認識は使えません。メッセージ欄で Win+H を押すと、Windows の音声入力で話した内容が入力されます。",
        "Speech recognition isn't available in this app. Press Win+H in the message box to dictate with Windows voice typing.",
      ),
      "info",
    );
  };

  const toggleVoiceInput = () => {
    if (voiceUnsupported && !listening) {
      showDictationGuide();
      return;
    }
    if (listening) {
      try {
        recognitionRef.current?.stop();
      } catch {
        // ignore
      }
      setListening(false);
      return;
    }
    const win = window as unknown as {
      SpeechRecognition?: SpeechRecognitionCtor;
      webkitSpeechRecognition?: SpeechRecognitionCtor;
    };
    const Ctor = win.SpeechRecognition ?? win.webkitSpeechRecognition;
    if (!Ctor) {
      rememberVoiceUnsupported();
      showDictationGuide();
      return;
    }
    setAttachError(null);
    try {
      const rec = new Ctor();
      rec.lang = lang === "en" ? "en-US" : "ja-JP";
      rec.interimResults = false;
      rec.continuous = false;
      rec.onresult = (event) => {
        const chunks: string[] = [];
        for (let i = 0; i < event.results.length; i += 1) {
          const transcript = event.results[i]?.[0]?.transcript?.trim();
          if (transcript) chunks.push(transcript);
        }
        const spoken = chunks.join(" ").trim();
        if (spoken) {
          setText((prev) => (prev ? `${prev} ${spoken}` : spoken));
        }
      };
      rec.onerror = (event) => {
        if (event.error && event.error !== "no-speech" && event.error !== "aborted") {
          if (isPermanentVoiceFailure(event.error)) {
            rememberVoiceUnsupported();
            showDictationGuide();
          } else if (event.error === "not-allowed") {
            setAttachError(
              tr(
                lang,
                "マイクの使用が許可されていません。Windows の設定でマイクを許可するか、Win+H の音声入力を使ってください。",
                "Microphone access isn't allowed. Allow it in Windows settings, or use Win+H voice typing.",
              ),
            );
          } else {
            setAttachError(
              tr(
                lang,
                `音声入力エラー: ${event.error}`,
                `Voice input error: ${event.error}`,
              ),
            );
          }
        }
        setListening(false);
      };
      rec.onend = () => {
        setListening(false);
      };
      recognitionRef.current = rec;
      rec.start();
      setListening(true);
    } catch (err) {
      setAttachError(
        tr(
          lang,
          `音声入力を開始できませんでした: ${err instanceof Error ? err.message : String(err)}`,
          `Failed to start voice input: ${err instanceof Error ? err.message : String(err)}`,
        ),
      );
      setListening(false);
    }
  };

  const permissionLevel: PermissionLevel = config?.permissionLevel ?? "off";

  // Esc and outside clicks close the open menu when it is the topmost layer (lib/overlayStack).
  useOverlay(openMenu !== null, () => setOpenMenu(null), {
    refs: [permMenuRef, plusMenuRef, modelMenuRef],
  });
  useEffect(() => {
    if (openMenu !== "model") setUsagePanelOpen(false);
  }, [openMenu]);

  const isStreaming = Boolean(
    currentSession &&
      (currentSession.isStreaming || streamingMessages[currentSession.id]),
  );

  // A menu left open must not stay usable while a reply is generating.
  useEffect(() => {
    if (isStreaming) setOpenMenu(null);
  }, [isStreaming]);

  // The permission menu disappears when commands can't run; don't let it come back open.
  const showPermissionPicker = Boolean(
    config?.agentMode || (routerCfg.enabled && Boolean(config?.workspaceDir)),
  );
  useEffect(() => {
    if (!showPermissionPicker) setOpenMenu((prev) => (prev === "perm" ? null : prev));
  }, [showPermissionPicker]);

  // 生成が終わったら入力欄に戻る（ほかの入力欄やボタンにフォーカスがあるときは奪わない）
  // 空のチャットで最初に送信すると、中央の入力欄が下の入力欄（別のマウント）に替わり、
  // フォーカスが body に落ちる。どこにもフォーカスが無いときだけ、新しい入力欄で受け直す。
  useEffect(() => {
    const active = document.activeElement;
    if (!active || active === document.body) {
      textareaRef.current?.focus();
    }
  }, []);

  const wasStreamingRef = useRef(isStreaming);
  useEffect(() => {
    const finished = wasStreamingRef.current && !isStreaming;
    wasStreamingRef.current = isStreaming;
    if (!finished) return;
    const active = document.activeElement;
    if (!active || active === document.body || active === textareaRef.current) {
      textareaRef.current?.focus();
    }
  }, [isStreaming]);
  const hasGrammar = Boolean(currentSession?.params.grammar?.trim());
  const ragEnabled = Boolean(config?.rag.enabled);
  const totalAttachmentCount = images.length + attachments.length;
  const ctxLimit =
    currentSession?.params.contextLimit ??
    serverCtxSize ??
    config?.server.ctxSize ??
    8192;
  const estTokens = estimateSessionContextTokens(
    config?.systemPrompt ?? "",
    currentSession?.messages ?? [],
    text,
  );
  const ctxPct = Math.min(
    100,
    Math.round((estTokens / Math.max(1, ctxLimit)) * 100),
  );

  const addFiles = async (fileList: FileList | File[]) => {
    setAttachError(null);
    setAttachProcessing(true);
    const files = Array.from(fileList);
    let currentTotalBytes =
      attachments.reduce((sum, f) => sum + f.size, 0) +
      imageSizes.reduce((sum, n) => sum + n, 0);
    let currentCount = images.length + attachments.length;
    const nextFiles: AttachedFile[] = [];
    const nextImages: ImageAttachment[] = [];
    const nextImageSizes: number[] = [];

    try {
      for (const file of files) {
        if (isSupportedImageFile(file)) {
          const err = validateImageCandidate(
            file.name,
            file.type,
            file.size,
            currentCount,
            currentTotalBytes,
            lang,
          );
          if (err) {
            setAttachError(err);
            continue;
          }
          try {
            const encoded = await readImageFileAsAttachment(file);
            nextImages.push(encoded);
            nextImageSizes.push(file.size);
            currentCount += 1;
            currentTotalBytes += file.size;
            if (serverSupportsVision === false) {
              showToast(
                tr(
                  lang,
                  "接続中サーバーで Vision (mmproj) が未ロードのため、画像を認識できない場合があります",
                  "Connected server reports Vision (mmproj) disabled; image input may be ignored",
                ),
                "info",
              );
            }
          } catch {
            setAttachError(
              tr(
                lang,
                `画像「${file.name}」を読み込めませんでした`,
                `Failed to read image "${file.name}"`,
              ),
            );
          }
          continue;
        }

        const err = validateAttachmentCandidate(
          file.name,
          file.size,
          currentTotalBytes,
          currentCount,
          lang,
        );
        if (err) {
          setAttachError(err);
          continue;
        }

        if (isSupportedVideoFile(file)) {
          try {
            const processed = await processVideoAttachment(file);
            nextFiles.push(processed);
            currentCount += 1;
            currentTotalBytes += file.size;
          } catch {
            setAttachError(
              tr(
                lang,
                `動画「${file.name}」の処理に失敗しました`,
                `Failed to process video "${file.name}"`,
              ),
            );
          }
          continue;
        }

        if (isExtractableDocumentFile(file)) {
          if (file.size > MAX_EXTRACTABLE_DOC_BYTES) {
            setAttachError(
              tr(
                lang,
                `ドキュメント「${file.name}」は直接抽出上限 (8 MB) を超えています（大容量文書は右パネルの RAG へ登録してください）`,
                `Document "${file.name}" exceeds the 8 MB inline extraction limit (index large docs in RAG panel)`,
              ),
            );
            continue;
          }
          try {
            const b64 = await readFileAsBase64(file);
            const extracted = await tauriApi.extractAttachmentDocumentText(
              file.name,
              b64,
            );
            nextFiles.push({
              id: `${file.name}-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`,
              name: file.name,
              size: file.size,
              kind: "text",
              content: extracted,
            });
            currentCount += 1;
            currentTotalBytes += file.size;
          } catch (extractErr) {
            setAttachError(
              tr(
                lang,
                `「${file.name}」のテキスト抽出に失敗しました: ${extractErr instanceof Error ? extractErr.message : String(extractErr)}`,
                `Failed extracting text from "${file.name}": ${extractErr instanceof Error ? extractErr.message : String(extractErr)}`,
              ),
            );
          }
          continue;
        }

        try {
          const safeFile = await readGeneralFileSafely(file);
          nextFiles.push(safeFile);
          currentCount += 1;
          currentTotalBytes += file.size;
        } catch {
          setAttachError(
            tr(
              lang,
              `「${file.name}」を読み込めませんでした`,
              `Failed to read "${file.name}"`,
            ),
          );
        }
      }
    } finally {
      setAttachProcessing(false);
    }

    if (nextFiles.length > 0) {
      setAttachments((prev) => [...prev, ...nextFiles]);
    }
    if (nextImages.length > 0) {
      setImages((prev) => [...prev, ...nextImages]);
      setImageSizes((prev) => [...prev, ...nextImageSizes]);
    }
  };

  const handlePaste = (e: ClipboardEvent<HTMLTextAreaElement>) => {
    const items = e.clipboardData?.items;
    if (!items) return;
    const pastedFiles: File[] = [];
    for (const item of Array.from(items)) {
      if (item.kind === "file") {
        const f = item.getAsFile();
        if (f) pastedFiles.push(f);
      }
    }
    if (pastedFiles.length > 0) {
      e.preventDefault();
      void addFiles(pastedFiles);
    }
  };

  const handleSend = async () => {
    if (sendingRef.current) return;
    setOpenMenu(null);
    const composed = composePromptWithAttachments(text, attachments);
    const videoFrames = attachments.flatMap((a) => a.frames ?? []);
    const allImages = [...images, ...videoFrames];
    if (
      (!composed && allImages.length === 0) ||
      isStreaming ||
      compacting ||
      attachProcessing
    ) {
      return;
    }
    sendingRef.current = true;
    setText("");
    setAttachments([]);
    setImages([]);
    setImageSizes([]);
    setAttachError(null);
    try {
      await sendMessage(composed, allImages);
    } finally {
      sendingRef.current = false;
    }
  };

  const handleKeyDown = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    if (e.nativeEvent.isComposing) return;

    // スラッシュコマンド候補ナビゲーション
    if (showSlashMenu) {
      if (e.key === "ArrowDown") {
        e.preventDefault();
        setSlashIndex((i) => (i + 1) % matchedSlash.length);
        return;
      }
      if (e.key === "ArrowUp") {
        e.preventDefault();
        setSlashIndex((i) => (i - 1 + matchedSlash.length) % matchedSlash.length);
        return;
      }
      if ((e.key === "Enter" && !e.shiftKey) || e.key === "Tab") {
        e.preventDefault();
        const picked = matchedSlash[Math.min(slashIndex, matchedSlash.length - 1)];
        if (picked) executeSlashItem(picked);
        return;
      }
      if (e.key === "Escape") {
        // 候補だけを閉じる。入力した文字はそのまま残す
        e.preventDefault();
        setSlashDismissed(true);
        setSlashIndex(0);
        return;
      }
    }

    // @ Workspace ファイルメンション候補ナビゲーション
    if (isMentionMode && matchedMentions.length > 0) {
      if (e.key === "ArrowDown") {
        e.preventDefault();
        setMentionIndex((i) => (i + 1) % matchedMentions.length);
        return;
      }
      if (e.key === "ArrowUp") {
        e.preventDefault();
        setMentionIndex(
          (i) => (i - 1 + matchedMentions.length) % matchedMentions.length,
        );
        return;
      }
      if ((e.key === "Enter" && !e.shiftKey) || e.key === "Tab") {
        e.preventDefault();
        const picked =
          matchedMentions[Math.min(mentionIndex, matchedMentions.length - 1)];
        if (picked) void selectMentionFile(picked);
        return;
      }
      if (e.key === "Escape") {
        e.preventDefault();
        setMentionDismissed(true);
        setMentionIndex(0);
        return;
      }
    }

    // ターミナル風プロンプト履歴呼び出し（入力が空または履歴巡回中）
    if (
      e.key === "ArrowUp" &&
      !e.shiftKey &&
      !e.ctrlKey &&
      userHistory.length > 0 &&
      (text === "" || historyCursor !== null)
    ) {
      e.preventDefault();
      const nextIdx =
        historyCursor === null
          ? userHistory.length - 1
          : Math.max(0, historyCursor - 1);
      setHistoryCursor(nextIdx);
      setText(userHistory[nextIdx]);
      return;
    }
    if (
      e.key === "ArrowDown" &&
      !e.shiftKey &&
      !e.ctrlKey &&
      historyCursor !== null
    ) {
      e.preventDefault();
      if (historyCursor + 1 >= userHistory.length) {
        setHistoryCursor(null);
        setText("");
      } else {
        const nextIdx = historyCursor + 1;
        setHistoryCursor(nextIdx);
        setText(userHistory[nextIdx]);
      }
      return;
    }

    const sendOnEnter = config?.ui.sendOnEnter ?? true;
    if (sendOnEnter) {
      if (e.key === "Enter" && !e.shiftKey) {
        e.preventDefault();
        setHistoryCursor(null);
        void handleSend();
      }
    } else if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) {
      e.preventDefault();
      setHistoryCursor(null);
      void handleSend();
    }
  };

  const handleDrop = (e: DragEvent<HTMLDivElement>) => {
    e.preventDefault();
    setDragging(false);
    if (e.dataTransfer.files?.length) {
      void addFiles(e.dataTransfer.files);
    }
  };

  const canSend = Boolean(
    !attachProcessing &&
      !compacting &&
      (text.trim() || attachments.length > 0 || images.length > 0),
  );

  const iconBtnCls = `flex h-8 w-8 items-center justify-center rounded-full transition-colors duration-75 disabled:opacity-35 ${
    isLight
      ? "text-zinc-500 hover:bg-black/[0.06] hover:text-zinc-900"
      : "text-zinc-400 hover:bg-white/[0.08] hover:text-zinc-100"
  }`;

  const permBtnCls =
    permissionLevel === "allow_all"
      ? "bg-[var(--warning-soft)] text-[var(--warning)] hover:bg-[var(--warning-soft)]"
      : permissionLevel === "auto_review"
        ? "bg-[var(--success-soft)] text-[var(--success)] hover:bg-[var(--success-soft)]"
        : permissionLevel === "ask"
          ? isLight
            ? "bg-black/[0.06] text-zinc-800 hover:bg-black/[0.1]"
            : "bg-white/[0.08] text-zinc-200 hover:bg-white/[0.12]"
          : isLight
            ? "text-zinc-500 hover:bg-black/[0.06] hover:text-zinc-800"
            : "text-zinc-400 hover:bg-white/[0.07] hover:text-zinc-200";

  return (
    <div
      onDragOver={(e) => {
        e.preventDefault();
        setDragging(true);
      }}
      onDragLeave={() => setDragging(false)}
      onDrop={handleDrop}
      className={
        centered ? "composer-wrap w-full max-w-[768px] px-4" : "w-full px-4 pb-4 pt-1"
      }
    >
      <div className={centered ? "w-full" : "composer-wrap mx-auto max-w-[768px]"}>
        <input
          ref={fileInputRef}
          type="file"
          multiple
          className="hidden"
          onChange={(e) => {
            if (e.target.files?.length) void addFiles(e.target.files);
            e.target.value = "";
          }}
        />

        <div
          ref={composerShellRef}
          className={`ui-composer-shell relative ${
            dragging ? "ring-1 ring-[var(--accent)]" : ""
          }`}
          style={dragging ? { borderColor: "var(--accent)" } : undefined}
        >
          {showSlashMenu && (
            <div className="ui-popover animate-popover-in absolute bottom-full left-0 right-0 z-40 mb-2 overflow-hidden p-1.5">
              <div
                className="px-2.5 py-1 text-[10px] font-medium"
                style={{ color: "var(--text-muted)" }}
              >
                {tr(
                  lang,
                  "コマンド",
                  "Commands",
                )}
              </div>
              {matchedSlash.map((item, idx) => (
                <button
                  key={item.cmd}
                  type="button"
                  onMouseDown={(e) => {
                    e.preventDefault();
                    executeSlashItem(item);
                  }}
                  className={`flex w-full items-center justify-between gap-2 rounded-md px-2.5 py-1.5 text-left text-xs transition-colors duration-100 ${
                    idx === Math.min(slashIndex, matchedSlash.length - 1)
                      ? "font-medium"
                      : "hover:bg-black/[0.04] dark:hover:bg-white/[0.04]"
                  }`}
                  style={
                    idx === Math.min(slashIndex, matchedSlash.length - 1)
                      ? { backgroundColor: "var(--nav-active-bg)" }
                      : undefined
                  }
                >
                  <span className="truncate font-mono">{item.cmd}</span>
                  <span
                    className="shrink-0 text-[11px]"
                    style={{ color: "var(--text-muted)" }}
                  >
                    {item.desc}
                  </span>
                </button>
              ))}
            </div>
          )}
          {isMentionMode && (
            <div className="ui-popover animate-popover-in absolute bottom-full left-0 right-0 z-40 mb-2 overflow-hidden p-1.5">
              <div
                className="px-2.5 py-1 text-[10px] font-medium"
                style={{ color: "var(--text-muted)" }}
              >
                {tr(
                  lang,
                  "ワークスペースのファイル",
                  "Workspace files",
                )}
              </div>
              {!config?.workspaceDir ? (
                <div
                  className="px-2.5 py-2 text-xs"
                  style={{ color: "var(--text-muted)" }}
                >
                  {tr(
                    lang,
                    "サイドバーの「ワークスペースを開く」でフォルダを選ぶと、@ でファイルを添付できます",
                    "Open a workspace in the sidebar to attach its files with @",
                  )}
                </div>
              ) : matchedMentions.length === 0 ? (
                <div
                  className="px-2.5 py-2 text-xs"
                  style={{ color: "var(--text-muted)" }}
                >
                  {tr(lang, "一致するファイルがありません", "No matching files")}
                </div>
              ) : (
                matchedMentions.map((relPath, idx) => (
                  <button
                    key={relPath}
                    type="button"
                    onMouseDown={(e) => {
                      e.preventDefault();
                      void selectMentionFile(relPath);
                    }}
                    className={`flex w-full items-center gap-2 rounded-md px-2.5 py-1.5 text-left text-xs transition-colors duration-100 ${
                      idx === Math.min(mentionIndex, matchedMentions.length - 1)
                        ? "font-medium"
                        : "hover:bg-black/[0.04] dark:hover:bg-white/[0.04]"
                    }`}
                    style={
                      idx === Math.min(mentionIndex, matchedMentions.length - 1)
                        ? { backgroundColor: "var(--nav-active-bg)" }
                        : undefined
                    }
                  >
                    <FileCode2
                      className="h-3.5 w-3.5 shrink-0"
                      style={{ color: "var(--text-muted)" }}
                    />
                    <span className="truncate font-mono">{relPath}</span>
                  </button>
                ))
              )}
            </div>
          )}
          {(attachments.length > 0 || images.length > 0) && (
            <div className="flex flex-wrap items-center gap-2 px-3.5 pt-3">
              {images.map((img, idx) => (
                <div
                  key={`${img.name}-${idx}`}
                  className="group relative h-14 w-14 overflow-hidden rounded-xl border border-white/10 bg-black/30"
                  title={img.name}
                >
                  <button
                    type="button"
                    onClick={() =>
                      openImageLightbox(
                        images.map((it) => ({ src: it.dataUrl, alt: it.name })),
                        idx,
                      )
                    }
                    className="zoomable-thumb block h-full w-full"
                    aria-label={tr(lang, `${img.name} を拡大表示`, `View ${img.name}`)}
                  >
                    <img
                      src={img.dataUrl}
                      alt={img.name}
                      className="h-full w-full object-cover"
                    />
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      setImages((prev) => prev.filter((_, i) => i !== idx));
                      setImageSizes((prev) => prev.filter((_, i) => i !== idx));
                    }}
                    className="absolute right-0.5 top-0.5 rounded-full bg-black/75 p-0.5 text-white hover:bg-[var(--danger)]"
                    aria-label={tr(lang, `${img.name} を外す`, `Remove ${img.name}`)}
                  >
                    <X className="h-3 w-3" />
                  </button>
                </div>
              ))}

              {attachments.map((file) => (
                <span
                  key={file.id}
                  className={`flex items-center gap-1.5 rounded-xl border px-2.5 py-1 text-xs ${
                    isLight
                      ? "border-black/10 bg-white text-zinc-700"
                      : "border-white/10 bg-white/[0.06] text-zinc-200"
                  }`}
                >
                  {file.kind === "video" ? (
                    file.frames && file.frames[0] ? (
                      <img
                        src={file.frames[0].dataUrl}
                        alt={file.name}
                        className="h-5 w-7 rounded object-cover"
                      />
                    ) : (
                      <Film className="h-3.5 w-3.5 text-zinc-400" />
                    )
                  ) : (
                    <FileText className="h-3.5 w-3.5 text-zinc-400" />
                  )}
                  <span className="max-w-[160px] truncate">{file.name}</span>
                  <span className="text-[10px] text-zinc-500">
                    {formatBytes(file.size)}
                    {file.kind === "video" && file.frames?.length
                      ? ` · ${file.frames.length}f`
                      : ""}
                  </span>
                  <button
                    type="button"
                    onClick={() =>
                      setAttachments((prev) =>
                        prev.filter((item) => item.id !== file.id),
                      )
                    }
                    className="text-zinc-400 hover:text-[var(--danger)]"
                    aria-label={tr(lang, `${file.name} を外す`, `Remove ${file.name}`)}
                  >
                    <X className="h-3 w-3" />
                  </button>
                </span>
              ))}

              <span className="ml-auto font-mono text-[10px] text-zinc-500">
                {totalAttachmentCount}/{MAX_ATTACHMENTS_PER_MESSAGE}
              </span>
            </div>
          )}

          {attachProcessing && (
            <p className="px-4 pt-2 text-xs text-zinc-400">
              {tr(
                lang,
                "添付を準備しています…",
                "Preparing attachments…",
              )}
            </p>
          )}

          {attachError && (
            <p className="px-4 pt-2 text-xs text-[var(--warning)]">{attachError}</p>
          )}

          {slashFeedback && (
            <p className="px-4 pt-2 text-xs text-[var(--success)]">{slashFeedback}</p>
          )}

          <textarea
            ref={textareaRef}
            value={text}
            onChange={(e) => {
              setText(e.target.value);
              setHistoryCursor(null);
              setSlashIndex(0);
              setMentionIndex(0);
              setMentionDismissed(false);
              setSlashDismissed(false);
            }}
            onKeyDown={handleKeyDown}
            onPaste={handlePaste}
            rows={2}
            placeholder={
              compacting
                ? tr(
                    lang,
                    "これまでの会話を要約しています…",
                    "Summarizing the conversation so far…",
                  )
                : tr(lang, "メッセージを入力", "Message")
            }
            disabled={compacting}
            className="composer-textarea max-h-48 min-h-[54px] w-full resize-none overflow-y-auto bg-transparent px-5 pb-2 pt-4 text-[15px] leading-relaxed outline-none disabled:opacity-50"
            style={{ color: "var(--text-primary)" }}
          />

          {/* Composer toolbar: Left = + | Model & Profile Picker (with right-side Usage flyout) | Permission + Modes / Right = Mic + Send */}
          <div className="composer-toolbar flex flex-wrap items-center justify-between gap-2 px-3.5 pb-3 pt-1">
            <div className="composer-toolbar-main flex min-w-0 flex-wrap items-center gap-1.5">
              <PlusActionMenu
                lang={lang}
                disabled={isStreaming || compacting || attachProcessing}
                iconBtnCls={iconBtnCls}
                plusMenuOpen={plusMenuOpen}
                setPlusMenuOpen={setPlusMenuOpen}
                setPermMenuOpen={setPermMenuOpen}
                plusMenuRef={plusMenuRef}
                fileInputRef={fileInputRef}
                onCaptureScreen={() => void handleCaptureScreen()}
              />

              <ModelProfileUsagePicker
                lang={lang}
                isLight={isLight}
                ctxPct={ctxPct}
                ctxLimit={ctxLimit}
                estTokens={estTokens}
                modelMenuOpen={modelMenuOpen}
                setModelMenuOpen={setModelMenuOpen}
                usagePanelOpen={usagePanelOpen}
                setUsagePanelOpen={setUsagePanelOpen}
                setPlusMenuOpen={setPlusMenuOpen}
                setPermMenuOpen={setPermMenuOpen}
                modelMenuRef={modelMenuRef}
              />

              {/* コマンドを実行できる場面（エージェント、または作業フォルダ＋自動振り分け）でだけ出す */}
              {showPermissionPicker && (
                <PermissionPicker
                  lang={lang}
                  permissionLevel={permissionLevel}
                  permBtnCls={permBtnCls}
                  permMenuOpen={permMenuOpen}
                  setPermMenuOpen={setPermMenuOpen}
                  setPlusMenuOpen={setPlusMenuOpen}
                  permMenuRef={permMenuRef}
                  updatePermissionLevel={updatePermissionLevel}
                />
              )}

              {/* 有効化中モードのみの極小インジケーター */}
              {config && (
                <div className="flex flex-wrap items-center gap-1 pl-0.5">
                  {routerCfg.enabled && (
                    <button
                      type="button"
                      onClick={() =>
                        void setRouterConfig({ ...routerCfg, enabled: false })
                      }
                      className="inline-flex h-6 items-center gap-1 rounded-md px-1.5 text-[11px] transition-colors duration-100 hover:opacity-80"
                      style={{
                        backgroundColor: "var(--nav-active-bg)",
                        color: "var(--text-secondary)",
                      }}
                      title={tr(
                        lang,
                        "自動振り分けがオン（クリックでオフ）",
                        "Auto routing is on (click to turn off)",
                      )}
                    >
                      <Route className="h-3 w-3" />
                      {tr(lang, "自動", "Auto")}
                      <X className="h-2.5 w-2.5 opacity-60" aria-hidden="true" />
                    </button>
                  )}
                  {config.agentMode && (
                    <button
                      type="button"
                      onClick={() => void setAgentMode(false)}
                      className="inline-flex h-6 items-center gap-1 rounded-md px-1.5 text-[11px] transition-colors duration-100 hover:opacity-80"
                      style={{
                        backgroundColor: "var(--nav-active-bg)",
                        color: "var(--text-secondary)",
                      }}
                      title={tr(
                        lang,
                        "エージェントがオン（クリックでオフ）",
                        "Agent is on (click to turn off)",
                      )}
                    >
                      <Bot className="h-3 w-3" />
                      {tr(lang, "エージェント", "Agent")}
                      <X className="h-2.5 w-2.5 opacity-60" aria-hidden="true" />
                    </button>
                  )}
                  {ragEnabled && (
                    <button
                      type="button"
                      onClick={() =>
                        void updateRagConfig({ ...config.rag, enabled: false })
                      }
                      className="inline-flex h-6 items-center gap-1 rounded-md px-1.5 text-[11px] transition-colors duration-100 hover:opacity-80"
                      style={{
                        backgroundColor: "var(--nav-active-bg)",
                        color: "var(--text-secondary)",
                      }}
                      title={tr(
                        lang,
                        "RAG がオン（クリックでオフ）",
                        "RAG is on (click to turn off)",
                      )}
                    >
                      <BookOpen className="h-3 w-3" />
                      RAG
                      <X className="h-2.5 w-2.5 opacity-60" aria-hidden="true" />
                    </button>
                  )}
                  {config.offlineMode && (
                    // 誤クリックでロックが外れないよう、ここは表示だけにする（解除は設定から）
                    <span
                      role="status"
                      className="inline-flex h-6 cursor-default items-center gap-1 rounded-md px-1.5 text-[10.5px] text-[var(--warning)]"
                      style={{ backgroundColor: "var(--nav-active-bg)" }}
                      title={tr(
                        lang,
                        "オフラインロック中：localhost 以外への通信を止めています。解除は 設定 > 一般 から",
                        "Offline Lock on: all non-localhost traffic is blocked. Turn it off in Settings > General",
                      )}
                    >
                      <Plane className="h-3 w-3" />
                      {tr(lang, "オフラインロック", "Offline lock")}
                    </span>
                  )}
                  {config.webSearchEnabled && !config.offlineMode && (
                    <button
                      type="button"
                      onClick={() => void setWebSearchEnabled(false)}
                      className="inline-flex h-6 items-center gap-1 rounded-md px-1.5 text-[11px] transition-colors duration-100 hover:opacity-80"
                      style={{
                        backgroundColor: "var(--nav-active-bg)",
                        color: "var(--text-secondary)",
                      }}
                      title={tr(
                        lang,
                        "Web 検索がオン（クリックでオフ）",
                        "Web search is on (click to turn off)",
                      )}
                    >
                      <Globe className="h-3 w-3" />
                      Web
                      <X className="h-2.5 w-2.5 opacity-60" aria-hidden="true" />
                    </button>
                  )}
                  {hasGrammar && (
                    <span
                      className="inline-flex h-6 items-center rounded-md px-1.5 text-[10.5px]"
                      style={{
                        backgroundColor: "var(--nav-active-bg)",
                        color: "var(--text-muted)",
                      }}
                      title={tr(
                        lang,
                        "出力文法 (GBNF) で回答の形式を固定しています",
                        "An output grammar (GBNF) is fixing the response format",
                      )}
                    >
                      {tr(lang, "出力形式を固定", "Format locked")}
                    </span>
                  )}
                </div>
              )}
            </div>

            <div className="composer-toolbar-send ml-auto flex shrink-0 items-center gap-1.5">
              <button
                type="button"
                onClick={toggleVoiceInput}
                disabled={isStreaming || compacting}
                className={`flex h-8 w-8 shrink-0 items-center justify-center rounded-full transition-colors duration-100 disabled:opacity-35 ${
                  listening
                    ? "bg-[var(--danger-soft)] text-[var(--danger)]"
                    : isLight
                      ? "text-zinc-500 hover:bg-black/[0.06] hover:text-zinc-900"
                      : "text-zinc-400 hover:bg-white/[0.08] hover:text-zinc-100"
                }`}
                title={
                  listening
                    ? tr(lang, "音声入力を停止", "Stop voice input")
                    : voiceUnsupported
                      ? tr(
                          lang,
                          "Windows の音声入力（Win+H）の使い方",
                          "How to use Windows voice typing (Win+H)",
                        )
                      : tr(
                          lang,
                          "音声入力（非対応環境では Win+H）",
                          "Voice input (use Win+H if unsupported)",
                        )
                }
                aria-label={tr(lang, "音声入力", "Voice input")}
              >
                {listening ? (
                  <MicOff className="h-4 w-4" />
                ) : (
                  <Mic className="h-4 w-4" />
                )}
              </button>

              {isStreaming ? (
                <button
                  type="button"
                  onClick={() => void abortCurrentSession()}
                  className="flex h-9 w-9 shrink-0 items-center justify-center rounded-full transition-opacity duration-100 hover:opacity-90"
                  style={{ backgroundColor: "var(--accent)", color: "var(--accent-fg)" }}
                  title={tr(lang, "停止 (Esc)", "Stop (Esc)")}
                  aria-label={tr(lang, "生成を停止", "Stop generation")}
                >
                  <Square className="h-3.5 w-3.5 fill-current" />
                </button>
              ) : (
                <button
                  type="button"
                  onClick={() => void handleSend()}
                  disabled={!canSend}
                  className={`flex h-9 w-9 shrink-0 items-center justify-center rounded-full transition-all duration-100 disabled:cursor-not-allowed disabled:opacity-30 ${
                    canSend ? "hover:opacity-90" : ""
                  }`}
                  style={
                    !canSend
                      ? {
                          backgroundColor: "var(--nav-active-bg)",
                          color: "var(--text-muted)",
                        }
                      : {
                          backgroundColor: "var(--accent)",
                          color: "var(--accent-fg)",
                        }
                  }
                  title={
                    config?.ui.sendOnEnter === false
                      ? tr(lang, "送信 (Ctrl+Enter)", "Send (Ctrl+Enter)")
                      : tr(lang, "送信 (Enter)", "Send (Enter)")
                  }
                  aria-label={tr(lang, "メッセージを送信", "Send message")}
                >
                  <ArrowUp className="h-4 w-4 stroke-[2.5]" />
                </button>
              )}
            </div>
          </div>
        </div>

        {/* ステータスバーがオフで、コンテキストが 65% を超えたときだけ、入力欄の下に使用量と「圧縮」を出す */}
        {!centered && config?.ui.showStatusBar !== true && ctxPct >= 65 && (
          <div
            className="mt-2 flex items-center justify-center gap-3 px-2 text-[11px] tabular-nums"
            style={{ color: "var(--text-muted)" }}
          >
            {text.length > 0 && (
              <span>
                {text.length}{" "}
                {tr(resolveLanguage(config?.ui.language), "文字", "chars")}
              </span>
            )}
            {(currentSession?.messages.length ?? 0) >= 4 && !isStreaming && (
              <button
                type="button"
                disabled={compacting}
                onClick={() => void compactSession(4)}
                className="font-sans text-[11px] underline-offset-2 transition hover:underline disabled:opacity-50"
                style={{ color: "var(--text-secondary)" }}
                title={tr(
                  lang,
                  "過去の会話を要約してコンテキストを圧縮 (/compact)",
                  "Summarize earlier turns to compact context (/compact)",
                )}
              >
                {compacting
                  ? tr(lang, "圧縮中…", "Compacting…")
                  : tr(lang, "圧縮", "Compact")}
              </button>
            )}
            <span
              className={
                ctxPct >= 85
                  ? "text-[var(--danger)]"
                  : ctxPct >= 65
                    ? "text-[var(--warning)]"
                    : undefined
              }
              title={`Context: ${estTokens.toLocaleString()} / ${ctxLimit.toLocaleString()} tokens (${ctxPct}%)${
                gpuTelemetry
                  ? ` · VRAM ${(gpuTelemetry.vramUsedMb / 1024).toFixed(1)}/${(gpuTelemetry.vramTotalMb / 1024).toFixed(0)}GB (${gpuTelemetry.temperatureC}°C)`
                  : ""
              }`}
            >
              {tr(lang, "コンテキスト使用量", "Context used")}:{" "}
              {estTokens.toLocaleString()} / {formatCompactCtx(ctxLimit)}
            </span>
          </div>
        )}
      </div>
    </div>
  );
}
