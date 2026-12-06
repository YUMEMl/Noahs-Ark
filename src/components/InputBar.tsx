import {
  ArrowUp,
  Ban,
  BookOpen,
  Bot,
  Check,
  FileCode2,
  FileText,
  Film,
  Globe,
  Hand,
  Image as ImageIcon,
  Mic,
  MicOff,
  Plus,
  RefreshCw,
  Route,
  ShieldAlert,
  ShieldCheck,
  Square,
  X,
} from "lucide-react";
import {
  useEffect,
  useRef,
  useState,
  type ClipboardEvent,
  type DragEvent,
  type KeyboardEvent,
} from "react";
import {
  MAX_ATTACHMENTS_PER_MESSAGE,
  composePromptWithAttachments,
  formatBytes,
  isSupportedImageFile,
  isSupportedVideoFile,
  processVideoAttachment,
  readGeneralFileSafely,
  readImageFileAsAttachment,
  validateAttachmentCandidate,
  validateImageCandidate,
} from "../lib/attachments";
import { formatSessionAsMarkdown } from "../lib/exportMarkdown";
import { formatCompactCtx } from "../lib/settingsUtils";
import { resolveLanguage, tr } from "../lib/i18n";
import { tauriApi } from "../lib/tauri";
import { estimateSessionContextTokens } from "../lib/tokenEstimate";
import { useChatStore } from "../store/chatStore";
import {
  DEFAULT_AUTO_ROUTER_CONFIG,
  type AttachedFile,
  type ImageAttachment,
  type LanguageMode,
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

function getPermissionOptions(lang: LanguageMode): {
  level: PermissionLevel;
  title: string;
  desc: string;
}[] {
  return [
    {
      level: "off",
      title: tr(lang, "オフ", "Off"),
      desc: tr(
        lang,
        "シェルコマンドを許可しない",
        "Disallow shell commands",
      ),
    },
    {
      level: "ask",
      title: tr(lang, "毎回確認", "Ask Every Time"),
      desc: tr(
        lang,
        "コマンドを実行するたびに確認",
        "Confirm before executing every command",
      ),
    },
    {
      level: "auto_review",
      title: tr(lang, "自動レビュー", "Auto-Review"),
      desc: tr(
        lang,
        "エージェントがコマンドをレビュー",
        "Auto-allow safe read-only commands; prompt for writes/risky ops",
      ),
    },
    {
      level: "allow_all",
      title: tr(lang, "すべて許可", "Allow All"),
      desc: tr(
        lang,
        "エージェントにすべてのコマンドの実行を許可",
        "Allow agent to run all commands without prompting",
      ),
    },
  ];
}

function PermissionIcon({
  level,
  className = "h-4 w-4",
}: {
  level: PermissionLevel;
  className?: string;
}) {
  if (level === "off") return <Ban className={className} />;
  if (level === "ask") return <Hand className={className} />;
  if (level === "auto_review") return <ShieldCheck className={className} />;
  return <ShieldAlert className={className} />;
}

export function InputBar({ centered = false }: InputBarProps) {
  const [text, setText] = useState("");
  const [attachments, setAttachments] = useState<AttachedFile[]>([]);
  const [images, setImages] = useState<ImageAttachment[]>([]);
  const [imageSizes, setImageSizes] = useState<number[]>([]);
  const [attachError, setAttachError] = useState<string | null>(null);
  const [attachProcessing, setAttachProcessing] = useState(false);
  const [dragging, setDragging] = useState(false);
  const [plusMenuOpen, setPlusMenuOpen] = useState(false);
  const [permMenuOpen, setPermMenuOpen] = useState(false);
  const [slashIndex, setSlashIndex] = useState(0);
  const [mentionIndex, setMentionIndex] = useState(0);
  const [mentionDismissed, setMentionDismissed] = useState(false);
  const [listening, setListening] = useState(false);
  const [historyCursor, setHistoryCursor] = useState<number | null>(null);
  const [slashFeedback, setSlashFeedback] = useState<string | null>(null);

  const fileInputRef = useRef<HTMLInputElement | null>(null);
  const mediaInputRef = useRef<HTMLInputElement | null>(null);
  const plusMenuRef = useRef<HTMLDivElement | null>(null);
  const permMenuRef = useRef<HTMLDivElement | null>(null);
  const recognitionRef = useRef<SpeechRecognitionInstance | null>(null);
  const sendingRef = useRef(false);

  const currentSession = useChatStore((s) => s.currentSession);
  const config = useChatStore((s) => s.config);
  const serverCtxSize = useChatStore((s) => s.serverCtxSize);
  const connectionStatus = useChatStore((s) => s.connectionStatus);
  const gpuTelemetry = useChatStore((s) => s.gpuTelemetry);
  const models = useChatStore((s) => s.models);
  const modelsLoading = useChatStore((s) => s.modelsLoading);
  const workspaceFiles = useChatStore((s) => s.workspaceFiles);
  const streamingMessages = useChatStore((s) => s.streamingMessages);
  const compareMode = useChatStore((s) => s.compareMode);
  const isLight = config?.ui.theme === "light";
  const lang = resolveLanguage(config?.ui.language);
  const permissionOptions = getPermissionOptions(lang);

  const sendMessage = useChatStore((s) => s.sendMessage);
  const abortCurrentSession = useChatStore((s) => s.abortCurrentSession);
  const compactSession = useChatStore((s) => s.compactSession);
  const compacting = useChatStore((s) => s.compacting);
  const setModel = useChatStore((s) => s.setModel);
  const applyProfile = useChatStore((s) => s.applyProfile);
  const refreshModels = useChatStore((s) => s.refreshModels);
  const updateRagConfig = useChatStore((s) => s.updateRagConfig);
  const updatePermissionLevel = useChatStore((s) => s.updatePermissionLevel);
  const setAgentMode = useChatStore((s) => s.setAgentMode);
  const setWebSearchEnabled = useChatStore((s) => s.setWebSearchEnabled);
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

  const slashItems: {
    cmd: string;
    desc: string;
    run: () => void | Promise<void>;
  }[] = [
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
        `Web 検索コンテキスト注入を ${config?.webSearchEnabled ? "OFF" : "ON"} に切替`,
        `Turn Web Search injection ${config?.webSearchEnabled ? "OFF" : "ON"}`,
      ),
      run: async () => {
        if (!config) return;
        await setWebSearchEnabled(!config.webSearchEnabled);
      },
    },
    {
      cmd: "/memory",
      desc: tr(
        lang,
        "右インスペクターの長期記憶 (Memory) タブを開く",
        "Open Long-Term Memory tab in Inspector",
      ),
      run: () => openRightDrawerTab("memory"),
    },
    {
      cmd: "/clear",
      desc: tr(lang, "現在のチャット履歴をクリア", "Clear current chat history"),
      run: () => clearCurrentSession(),
    },
    {
      cmd: "/compare",
      desc: tr(
        lang,
        "並列比較モード (Compare) を切替",
        "Toggle side-by-side Compare Mode",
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
                "標準ポート (1235/8080/1234/11434) で稼働中サーバーが見つかりません",
                "No running server found on standard ports (1235/8080/1234/11434)",
              ),
        );
        setTimeout(() => setSlashFeedback(null), 2500);
      },
    },
    {
      cmd: "/server",
      desc: tr(
        lang,
        "右インスペクターの Server タブを開く",
        "Open Server tab in Inspector",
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
        "Auto-Router (126M 意図分類) の ON/OFF を切替",
        "Toggle Auto-Router (126M intent classifier)",
      ),
      run: async () => {
        const next = !routerCfg.enabled;
        await setRouterConfig({ ...routerCfg, enabled: next });
        setSlashFeedback(
          next
            ? tr(lang, "Auto-Router を ON にしました", "Auto-Router enabled")
            : tr(lang, "Auto-Router を OFF にしました", "Auto-Router disabled"),
        );
        setTimeout(() => setSlashFeedback(null), 2000);
      },
    },
    ...(config?.promptPresets ?? []).map((p) => ({
      cmd: `/preset:${p.name}`,
      desc: tr(
        lang,
        "System Prompt プリセットを適用",
        "Apply System Prompt preset",
      ),
      run: async () => {
        await setSystemPrompt(p.content);
        setSlashFeedback(
          tr(
            lang,
            `プリセット「${p.name}」を適用しました`,
            `Applied preset "${p.name}"`,
          ),
        );
        setTimeout(() => setSlashFeedback(null), 2000);
      },
    })),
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
    setText("");
    setSlashIndex(0);
    setHistoryCursor(null);
    void item.run();
  };

  // @ Workspace ファイルメンション補完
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

  const toggleVoiceInput = () => {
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
      setAttachError(
        tr(
          lang,
          "この WebView 環境では音声入力 (Web Speech API) が利用できません",
          "Voice input (Web Speech API) is unavailable in this WebView",
        ),
      );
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
          if (
            event.error === "service-not-allowed" ||
            event.error === "not-allowed" ||
            event.error === "network"
          ) {
            setAttachError(
              tr(
                lang,
                "この WebView2 環境では標準音声認識が制限されています（Windows の Win+H 音声入力はそのまま使えます）",
                "Speech recognition is restricted in this WebView2 environment (Windows Win+H dictation works natively)",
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

  useEffect(() => {
    if (!permMenuOpen && !plusMenuOpen) return;
    const onDocClick = (e: MouseEvent) => {
      if (
        permMenuOpen &&
        permMenuRef.current &&
        !permMenuRef.current.contains(e.target as Node)
      ) {
        setPermMenuOpen(false);
      }
      if (
        plusMenuOpen &&
        plusMenuRef.current &&
        !plusMenuRef.current.contains(e.target as Node)
      ) {
        setPlusMenuOpen(false);
      }
    };
    const onKey = (e: globalThis.KeyboardEvent) => {
      if (e.key === "Escape") {
        setPermMenuOpen(false);
        setPlusMenuOpen(false);
      }
    };
    document.addEventListener("mousedown", onDocClick);
    window.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("mousedown", onDocClick);
      window.removeEventListener("keydown", onKey);
    };
  }, [permMenuOpen, plusMenuOpen]);

  const isStreaming = Boolean(
    currentSession &&
      (currentSession.isStreaming || streamingMessages[currentSession.id]),
  );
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
    if (isSlashMode && matchedSlash.length > 0) {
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
        e.preventDefault();
        setText("");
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

  const iconBtnCls = `flex h-7 w-7 items-center justify-center rounded-md transition-colors duration-75 disabled:opacity-35 ${
    isLight
      ? "text-zinc-500 hover:bg-black/[0.06] hover:text-zinc-900"
      : "text-zinc-400 hover:bg-white/[0.07] hover:text-zinc-100"
  }`;

  const permBtnCls =
    permissionLevel === "allow_all"
      ? "bg-amber-500/12 text-amber-400 hover:bg-amber-500/20"
      : permissionLevel === "auto_review"
        ? "bg-emerald-500/12 text-emerald-400 hover:bg-emerald-500/20"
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
        centered ? "w-full max-w-[680px] px-4" : "w-full px-4 pb-4 pt-1"
      }
    >
      <div className={centered ? "w-full" : "mx-auto max-w-[740px]"}>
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
        <input
          ref={mediaInputRef}
          type="file"
          accept="image/png,image/jpeg,image/webp,image/gif,video/*"
          multiple
          className="hidden"
          onChange={(e) => {
            if (e.target.files?.length) void addFiles(e.target.files);
            e.target.value = "";
          }}
        />

        {/* Linear / Zed 準拠の端正な 1px ヘアライン・コンポーザー */}
        <div
          className={`relative rounded-[10px] border transition-colors duration-75 ${
            dragging ? "ring-1 ring-[var(--accent)]" : ""
          }`}
          style={{
            backgroundColor: "var(--bg-input)",
            borderColor: dragging
              ? "var(--accent)"
              : "var(--border-strong)",
          }}
        >
          {isSlashMode && matchedSlash.length > 0 && (
            <div
              className="animate-popover-in absolute bottom-full left-0 right-0 z-40 mb-1.5 overflow-hidden rounded-lg border p-1"
              style={{
                backgroundColor: "var(--bg-elevated)",
                borderColor: "var(--border-strong)",
                color: "var(--text-primary)",
              }}
            >
              <div
                className="px-2.5 py-1 text-[10px] font-medium"
                style={{ color: "var(--text-muted)" }}
              >
                {tr(
                  lang,
                  "スラッシュコマンド（↑↓ 選択 · Enter 実行）",
                  "Slash commands (↑↓ Select · Enter Run)",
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
            <div
              className="animate-popover-in absolute bottom-full left-0 right-0 z-40 mb-1.5 overflow-hidden rounded-lg border p-1"
              style={{
                backgroundColor: "var(--bg-elevated)",
                borderColor: "var(--border-strong)",
                color: "var(--text-primary)",
              }}
            >
              <div
                className="px-2.5 py-1 text-[10px] font-medium"
                style={{ color: "var(--text-muted)" }}
              >
                {tr(
                  lang,
                  "@ Workspace ファイル参照（↑↓ 選択 · Enter / Tab で添付）",
                  "@ Workspace file mention (↑↓ Select · Enter / Tab Attach)",
                )}
              </div>
              {!config?.workspaceDir ? (
                <div
                  className="px-2.5 py-2 text-xs"
                  style={{ color: "var(--text-muted)" }}
                >
                  {tr(
                    lang,
                    "左サイドバーの「プロジェクト」からフォルダを選択すると、@ファイル名で安全に添付できます。",
                    'Select a folder under "Workspace" in the sidebar to safely attach files with @filename.',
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
                  <img
                    src={img.dataUrl}
                    alt={img.name}
                    className="h-full w-full object-cover"
                  />
                  <button
                    type="button"
                    onClick={() => {
                      setImages((prev) => prev.filter((_, i) => i !== idx));
                      setImageSizes((prev) => prev.filter((_, i) => i !== idx));
                    }}
                    className="absolute right-0.5 top-0.5 rounded-full bg-black/75 p-0.5 text-white hover:bg-rose-600"
                    aria-label={`Remove ${img.name}`}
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
                    className="text-zinc-400 hover:text-rose-400"
                    aria-label={`Remove ${file.name}`}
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
                "メディアを処理中（圧縮／動画キーフレーム抽出）...",
                "Processing media (compression / video keyframes)...",
              )}
            </p>
          )}

          {attachError && (
            <p className="px-4 pt-2 text-xs text-amber-400">{attachError}</p>
          )}

          {slashFeedback && (
            <p className="px-4 pt-2 text-xs text-emerald-400">{slashFeedback}</p>
          )}

          <textarea
            value={text}
            onChange={(e) => {
              setText(e.target.value);
              setHistoryCursor(null);
              setSlashIndex(0);
              setMentionIndex(0);
              setMentionDismissed(false);
            }}
            onKeyDown={handleKeyDown}
            onPaste={handlePaste}
            rows={2}
            placeholder={
              compacting
                ? tr(
                    lang,
                    "過去の会話を要約して圧縮中...",
                    "Compacting conversation context...",
                  )
                : tr(lang, "メッセージを入力...", "Send a message...")
            }
            disabled={isStreaming || compacting}
            className={`max-h-48 min-h-[52px] w-full resize-none bg-transparent px-4 pb-2 pt-3.5 text-sm leading-relaxed outline-none disabled:opacity-50 ${
              isLight
                ? "text-zinc-900 placeholder-zinc-400"
                : "text-zinc-100 placeholder-zinc-500"
            }`}
          />

          {/* Bionic / Ollama 準拠の引き算ツールバー: 左 = + 統合メニュー + 権限 / 右 = モデル + マイク + 円形送信 */}
          <div className="flex flex-wrap items-center justify-between gap-1.5 px-2.5 pb-2 pt-0.5">
            <div className="flex flex-wrap items-center gap-1">
              {/* + 統合アクションポップオーバー */}
              <div ref={plusMenuRef} className="relative">
                <button
                  type="button"
                  onClick={() => {
                    setPermMenuOpen(false);
                    setPlusMenuOpen((o) => !o);
                  }}
                  disabled={isStreaming || compacting || attachProcessing}
                  className={iconBtnCls}
                  title={tr(lang, "添付・モード切替", "Attach & Modes")}
                  aria-label={tr(
                    lang,
                    "添付とモードメニュー",
                    "Attachments and mode menu",
                  )}
                  aria-expanded={plusMenuOpen}
                >
                  <Plus className="h-4 w-4" />
                </button>

                {plusMenuOpen && (
                  <div
                    className="animate-popover-in absolute bottom-9 left-0 z-40 w-64 overflow-hidden rounded-lg border p-1"
                    style={{
                      backgroundColor: "var(--bg-elevated)",
                      borderColor: "var(--border-strong)",
                      color: "var(--text-primary)",
                    }}
                  >
                    <button
                      type="button"
                      onClick={() => {
                        setPlusMenuOpen(false);
                        fileInputRef.current?.click();
                      }}
                      className="flex w-full items-center gap-2.5 rounded-md px-2.5 py-1.5 text-left text-xs transition-colors duration-100 hover:bg-black/[0.05] dark:hover:bg-white/[0.05]"
                    >
                      <FileText
                        className="h-3.5 w-3.5 shrink-0"
                        style={{ color: "var(--text-muted)" }}
                      />
                      <span>
                        {tr(lang, "ファイルを添付", "Attach files")}
                      </span>
                    </button>
                    <button
                      type="button"
                      onClick={() => {
                        setPlusMenuOpen(false);
                        mediaInputRef.current?.click();
                      }}
                      className="flex w-full items-center gap-2.5 rounded-md px-2.5 py-1.5 text-left text-xs transition-colors duration-100 hover:bg-black/[0.05] dark:hover:bg-white/[0.05]"
                    >
                      <ImageIcon
                        className="h-3.5 w-3.5 shrink-0"
                        style={{ color: "var(--text-muted)" }}
                      />
                      <span>
                        {tr(lang, "画像・動画を添付", "Attach images / video")}
                      </span>
                    </button>

                    {config && (
                      <>
                        <div
                          className="my-1 h-px"
                          style={{ backgroundColor: "var(--border-subtle)" }}
                        />
                        <div
                          className="px-2.5 py-1 text-[10px] font-medium"
                          style={{ color: "var(--text-muted)" }}
                        >
                          {tr(lang, "モード切替", "Modes")}
                        </div>

                        {[
                          {
                            id: "auto",
                            label: "Auto-Router (126M)",
                            icon: Route,
                            active: routerCfg.enabled,
                            toggle: () =>
                              void setRouterConfig({
                                ...routerCfg,
                                enabled: !routerCfg.enabled,
                              }),
                          },
                          {
                            id: "agent",
                            label: tr(lang, "自律エージェント", "Agent Mode"),
                            icon: Bot,
                            active: config.agentMode,
                            toggle: () => void setAgentMode(!config.agentMode),
                          },
                          {
                            id: "rag",
                            label: tr(lang, "ローカル RAG", "Local RAG"),
                            icon: BookOpen,
                            active: ragEnabled,
                            toggle: () =>
                              void updateRagConfig({
                                ...config.rag,
                                enabled: !ragEnabled,
                              }),
                          },
                          {
                            id: "web",
                            label: tr(lang, "Web 検索", "Web Search"),
                            icon: Globe,
                            active: config.webSearchEnabled,
                            toggle: () =>
                              void setWebSearchEnabled(!config.webSearchEnabled),
                          },
                        ].map((item) => {
                          const Icon = item.icon;
                          return (
                            <button
                              key={item.id}
                              type="button"
                              onClick={item.toggle}
                              className="flex w-full items-center justify-between gap-2 rounded-md px-2.5 py-1.5 text-left text-xs transition-colors duration-100 hover:bg-black/[0.05] dark:hover:bg-white/[0.05]"
                            >
                              <span className="flex items-center gap-2.5">
                                <Icon
                                  className="h-3.5 w-3.5 shrink-0"
                                  style={{
                                    color: item.active
                                      ? "var(--text-primary)"
                                      : "var(--text-muted)",
                                  }}
                                />
                                <span>{item.label}</span>
                              </span>
                              {item.active && (
                                <Check
                                  className="h-3.5 w-3.5 shrink-0"
                                  style={{ color: "var(--accent)" }}
                                />
                              )}
                            </button>
                          );
                        })}
                      </>
                    )}
                  </div>
                )}
              </div>

              {/* 4 段階コマンド実行権限セレクター */}
              <div ref={permMenuRef} className="relative">
                <button
                  type="button"
                  onClick={() => {
                    setPlusMenuOpen(false);
                    setPermMenuOpen((o) => !o);
                  }}
                  className={`flex h-7 w-7 items-center justify-center rounded-md transition-colors duration-100 ${permBtnCls}`}
                  title={`${tr(lang, "コマンド実行権限", "Command permission")}: ${
                    permissionOptions.find((p) => p.level === permissionLevel)
                      ?.title ?? tr(lang, "オフ", "Off")
                  }`}
                  aria-label="Command execution permission level"
                >
                  <PermissionIcon level={permissionLevel} className="h-3.5 w-3.5" />
                </button>

                {permMenuOpen && (
                  <div
                    className="animate-popover-in absolute bottom-9 left-0 z-40 w-72 overflow-hidden rounded-lg border p-1"
                    style={{
                      backgroundColor: "var(--bg-elevated)",
                      borderColor: "var(--border-strong)",
                      color: "var(--text-primary)",
                    }}
                  >
                    <div
                      className="px-2.5 py-1.5 text-[11px] font-medium"
                      style={{ color: "var(--text-muted)" }}
                    >
                      {tr(
                        lang,
                        "コマンド実行の承認ポリシー",
                        "Command execution approval policy",
                      )}
                    </div>
                    <div className="space-y-0.5">
                      {permissionOptions.map((opt) => {
                        const selected = permissionLevel === opt.level;
                        return (
                          <button
                            key={opt.level}
                            type="button"
                            onClick={() => {
                              setPermMenuOpen(false);
                              void updatePermissionLevel(opt.level);
                            }}
                            className="flex w-full items-start gap-2.5 rounded-md px-2.5 py-1.5 text-left transition-colors duration-100 hover:bg-black/5 dark:hover:bg-white/[0.05]"
                            style={{
                              backgroundColor: selected
                                ? "var(--nav-active-bg)"
                                : undefined,
                            }}
                          >
                            <PermissionIcon
                              level={opt.level}
                              className={`mt-0.5 h-3.5 w-3.5 shrink-0 ${
                                opt.level === "allow_all"
                                  ? "text-amber-400"
                                  : opt.level === "auto_review"
                                    ? "text-emerald-400"
                                    : "text-zinc-400"
                              }`}
                            />
                            <div className="min-w-0 flex-1">
                              <div className="text-xs font-medium leading-tight">
                                {opt.title}
                              </div>
                              <div
                                className="mt-0.5 text-[11px]"
                                style={{ color: "var(--text-muted)" }}
                              >
                                {opt.desc}
                              </div>
                            </div>
                            {selected && (
                              <Check
                                className="mt-0.5 h-3.5 w-3.5 shrink-0"
                                style={{ color: "var(--accent)" }}
                              />
                            )}
                          </button>
                        );
                      })}
                    </div>
                  </div>
                )}
              </div>

              {/* 有効化中モードのみの極小インジケーター */}
              {config && (
                <div className="flex flex-wrap items-center gap-1 pl-0.5">
                  {routerCfg.enabled && (
                    <button
                      type="button"
                      onClick={() =>
                        void setRouterConfig({ ...routerCfg, enabled: false })
                      }
                      className="inline-flex h-6 items-center gap-1 rounded-md px-1.5 font-mono text-[10.5px] transition-colors duration-100 hover:opacity-80"
                      style={{
                        backgroundColor: "var(--nav-active-bg)",
                        color: "var(--text-secondary)",
                      }}
                      title={tr(
                        lang,
                        "Auto-Router 有効中（クリックで OFF）",
                        "Auto-Router active (click to disable)",
                      )}
                    >
                      <Route className="h-3 w-3" />
                      Auto
                    </button>
                  )}
                  {config.agentMode && (
                    <button
                      type="button"
                      onClick={() => void setAgentMode(false)}
                      className="inline-flex h-6 items-center gap-1 rounded-md px-1.5 font-mono text-[10.5px] transition-colors duration-100 hover:opacity-80"
                      style={{
                        backgroundColor: "var(--nav-active-bg)",
                        color: "var(--text-secondary)",
                      }}
                      title={tr(
                        lang,
                        "Agent Mode 有効中（クリックで OFF）",
                        "Agent Mode active (click to disable)",
                      )}
                    >
                      <Bot className="h-3 w-3" />
                      Agent
                    </button>
                  )}
                  {ragEnabled && (
                    <button
                      type="button"
                      onClick={() =>
                        void updateRagConfig({ ...config.rag, enabled: false })
                      }
                      className="inline-flex h-6 items-center gap-1 rounded-md px-1.5 font-mono text-[10.5px] transition-colors duration-100 hover:opacity-80"
                      style={{
                        backgroundColor: "var(--nav-active-bg)",
                        color: "var(--text-secondary)",
                      }}
                      title={tr(
                        lang,
                        "ローカル RAG 有効中（クリックで OFF）",
                        "Local RAG active (click to disable)",
                      )}
                    >
                      <BookOpen className="h-3 w-3" />
                      RAG
                    </button>
                  )}
                  {config.webSearchEnabled && (
                    <button
                      type="button"
                      onClick={() => void setWebSearchEnabled(false)}
                      className="inline-flex h-6 items-center gap-1 rounded-md px-1.5 font-mono text-[10.5px] transition-colors duration-100 hover:opacity-80"
                      style={{
                        backgroundColor: "var(--nav-active-bg)",
                        color: "var(--text-secondary)",
                      }}
                      title={tr(
                        lang,
                        "Web 検索有効中（クリックで OFF）",
                        "Web Search active (click to disable)",
                      )}
                    >
                      <Globe className="h-3 w-3" />
                      Web
                    </button>
                  )}
                  {hasGrammar && (
                    <span
                      className="inline-flex h-6 items-center rounded-md px-1.5 font-mono text-[10px]"
                      style={{
                        backgroundColor: "var(--nav-active-bg)",
                        color: "var(--text-muted)",
                      }}
                    >
                      GBNF
                    </span>
                  )}
                </div>
              )}
            </div>

            <div className="ml-auto flex items-center gap-1.5">
              {/* v3.0.0: Local ⇄ Cloud エンドポイントプロファイル 1 クリック切替 */}
              {(config?.profiles?.length ?? 0) > 1 && (
                <select
                  value={
                    config?.profiles.find(
                      (p) =>
                        p.apiUrl.replace(/\/+$/, "") ===
                        (config.apiUrl ?? "").replace(/\/+$/, ""),
                    )?.id ?? ""
                  }
                  onChange={(e) => {
                    const prof = config?.profiles.find((p) => p.id === e.target.value);
                    if (prof) void applyProfile(prof);
                  }}
                  className="h-6 max-w-[130px] truncate rounded-full border px-2 text-[11px] outline-none"
                  style={{
                    backgroundColor: "var(--bg-surface)",
                    borderColor: "var(--border-subtle)",
                    color: "var(--text-secondary)",
                  }}
                  title={tr(
                    lang,
                    "ローカル / クラウド API プロファイルを 1 クリック切替",
                    "1-click switch between Local and Cloud API profiles",
                  )}
                >
                  <option value="" disabled>
                    {tr(lang, "プロファイル", "Profile")}
                  </option>
                  {(config?.profiles ?? []).map((p) => (
                    <option key={p.id} value={p.id}>
                      {p.name}
                    </option>
                  ))}
                </select>
              )}
              <div
                className="flex items-center gap-1.5 rounded-full border px-2 py-0.5"
                style={{
                  backgroundColor: "var(--bg-surface)",
                  borderColor: "var(--border-subtle)",
                }}
              >
                <span
                  className={`h-1.5 w-1.5 shrink-0 rounded-full ${
                    connectionStatus === "connected"
                      ? "bg-emerald-400"
                      : connectionStatus === "error"
                        ? "bg-rose-400"
                        : "bg-zinc-500"
                  }`}
                  title={
                    connectionStatus === "connected"
                      ? tr(lang, "接続済み", "Connected")
                      : connectionStatus === "error"
                        ? tr(lang, "未接続", "Disconnected")
                        : tr(lang, "接続待機中", "Waiting for connection")
                  }
                />
                {models.length > 0 ? (
                  <select
                    value={currentSession?.model ?? ""}
                    onChange={(e) => void setModel(e.target.value)}
                    className="h-6 max-w-[180px] truncate bg-transparent pr-1 text-[11.5px] outline-none"
                    style={{ color: "var(--text-secondary)" }}
                    title={tr(lang, "使用モデルを選択", "Select active model")}
                  >
                    {currentSession?.model &&
                      !models.includes(currentSession.model) && (
                        <option value={currentSession.model}>
                          {currentSession.model}
                        </option>
                      )}
                    {models.map((m) => (
                      <option key={m} value={m}>
                        {m}
                      </option>
                    ))}
                  </select>
                ) : (
                  <button
                    type="button"
                    onClick={() => void refreshModels()}
                    disabled={modelsLoading}
                    className="flex h-6 items-center gap-1.5 px-1 text-[11.5px]"
                    style={{ color: "var(--text-secondary)" }}
                    title={tr(
                      lang,
                      "サーバーからモデル一覧を再取得",
                      "Refresh model list from server",
                    )}
                  >
                    <RefreshCw
                      className={`h-3 w-3 ${modelsLoading ? "animate-spin" : ""}`}
                    />
                    {modelsLoading
                      ? tr(lang, "読込中...", "Loading...")
                      : currentSession?.model ||
                        tr(lang, "未接続", "Disconnected")}
                  </button>
                )}
              </div>

              <button
                type="button"
                onClick={toggleVoiceInput}
                disabled={isStreaming || compacting}
                className={`flex h-7 w-7 shrink-0 items-center justify-center rounded-md transition-colors duration-100 disabled:opacity-35 ${
                  listening
                    ? "bg-rose-500/15 text-rose-400"
                    : isLight
                      ? "text-zinc-500 hover:bg-black/[0.06] hover:text-zinc-900"
                      : "text-zinc-400 hover:bg-white/[0.07] hover:text-zinc-100"
                }`}
                title={
                  listening
                    ? tr(lang, "音声入力を停止", "Stop voice input")
                    : tr(
                        lang,
                        "音声入力（非対応環境では Win+H）",
                        "Voice input (use Win+H if unsupported)",
                      )
                }
                aria-label="Voice input"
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
                  className="flex h-7 w-7 shrink-0 items-center justify-center rounded-full bg-zinc-200 text-zinc-950 transition-opacity duration-100 hover:opacity-90"
                  title={tr(lang, "停止 (Esc)", "Stop (Esc)")}
                  aria-label="Stop generation"
                >
                  <Square className="h-2.5 w-2.5 fill-current" />
                </button>
              ) : (
                <button
                  type="button"
                  onClick={() => void handleSend()}
                  disabled={!canSend}
                  className="flex h-7 w-7 shrink-0 items-center justify-center rounded-full transition-colors duration-100 hover:opacity-90 disabled:cursor-not-allowed disabled:opacity-35"
                  style={
                    canSend
                      ? {
                          backgroundColor: "var(--accent)",
                          color: "var(--accent-fg)",
                        }
                      : {
                          backgroundColor: "var(--slider-track)",
                          color: "var(--text-muted)",
                        }
                  }
                  title={
                    config?.ui.sendOnEnter === false
                      ? tr(lang, "送信 (Ctrl+Enter)", "Send (Ctrl+Enter)")
                      : tr(lang, "送信 (Enter)", "Send (Enter)")
                  }
                  aria-label="Send message"
                >
                  <ArrowUp className="h-3.5 w-3.5 stroke-[2.4]" />
                </button>
              )}
            </div>
          </div>
        </div>

        {/* ステータスバー OFF 時はコンポーザー直下に 1 行の静かなコンテキスト長のみ表示 */}
        {config?.ui.showStatusBar !== true && (
          <div
            className="mt-1.5 flex items-center justify-end gap-3 px-1 font-mono text-[11px] tabular-nums"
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
                  ? tr(lang, "圧縮中...", "Compacting...")
                  : tr(lang, "圧縮", "Compact")}
              </button>
            )}
            <span
              className={
                ctxPct >= 85
                  ? "text-rose-400"
                  : ctxPct >= 65
                    ? "text-amber-400"
                    : undefined
              }
              title={`Context: ${estTokens.toLocaleString()} / ${ctxLimit.toLocaleString()} tokens (${ctxPct}%)${
                gpuTelemetry
                  ? ` · VRAM ${(gpuTelemetry.vramUsedMb / 1024).toFixed(1)}/${(gpuTelemetry.vramTotalMb / 1024).toFixed(0)}GB (${gpuTelemetry.temperatureC}°C)`
                  : ""
              }`}
            >
              {tr(lang, "コンテキスト長", "Context")} :{" "}
              {estTokens.toLocaleString()} / {formatCompactCtx(ctxLimit)}
            </span>
          </div>
        )}
      </div>
    </div>
  );
}
