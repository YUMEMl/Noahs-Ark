import type { AttachedFile, ImageAttachment, LanguageMode } from "../types/llm";

export const MAX_ATTACHMENTS_PER_MESSAGE = 15;
export const MAX_IMAGES_PER_MESSAGE = 15;
export const MAX_SINGLE_FILE_BYTES = 5 * 1024 * 1024 * 1024; // 5 GB
export const MAX_TOTAL_ATTACHMENTS_BYTES = 5 * 1024 * 1024 * 1024; // 5 GB
export const MAX_IMAGE_BYTES = 5 * 1024 * 1024 * 1024; // 5 GB (巨大画像は canvas で自動圧縮して安全送信)
export const MAX_EXTRACTABLE_DOC_BYTES = 8 * 1024 * 1024; // 8 MB (PDF / DOCX Pure-Rust 抽出上限)

const INLINE_TEXT_FULL_LIMIT = 512 * 1024; // 512 KB 以下は全文展開
const LARGE_TEXT_HEAD_BYTES = 64 * 1024; // 512 KB を超えるテキストは先頭 64KB と末尾 16KB だけを読む（全体をメモリに載せない）
const LARGE_TEXT_TAIL_BYTES = 16 * 1024;
const IMAGE_AUTO_COMPRESS_THRESHOLD = 4 * 1024 * 1024; // 4 MB 超は canvas で安全リサイズ
const VIDEO_KEYFRAME_COUNT = 4;

const SUPPORTED_IMAGE_MIMES = new Set([
  "image/png",
  "image/jpeg",
  "image/webp",
  "image/gif",
]);

const VIDEO_EXTENSIONS = new Set([
  "mp4",
  "webm",
  "mov",
  "mkv",
  "avi",
  "m4v",
  "ogv",
]);

const TEXT_EXTENSIONS = new Set([
  "txt",
  "md",
  "markdown",
  "rs",
  "ts",
  "tsx",
  "js",
  "jsx",
  "mjs",
  "cjs",
  "py",
  "c",
  "h",
  "cpp",
  "hpp",
  "cc",
  "go",
  "java",
  "kt",
  "cs",
  "rb",
  "php",
  "swift",
  "json",
  "jsonl",
  "toml",
  "yaml",
  "yml",
  "xml",
  "csv",
  "tsv",
  "log",
  "ini",
  "cfg",
  "env",
  "html",
  "htm",
  "css",
  "scss",
  "sh",
  "bash",
  "zsh",
  "ps1",
  "bat",
  "cmd",
  "sql",
  "gbnf",
  "dockerfile",
]);

export function formatBytes(bytes: number): string {
  if (bytes >= 1024 * 1024 * 1024) {
    return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
  }
  if (bytes >= 1024 * 1024) {
    return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  }
  if (bytes >= 1024) {
    return `${Math.max(1, Math.round(bytes / 1024))} KB`;
  }
  return `${bytes} B`;
}

export function getExtension(filename: string): string {
  const parts = filename.toLowerCase().split(".");
  return parts.length >= 2 ? parts[parts.length - 1] : "";
}

export function isSupportedImageFile(file: { type: string }): boolean {
  return SUPPORTED_IMAGE_MIMES.has(file.type);
}

export function isSupportedVideoFile(file: {
  name: string;
  type: string;
}): boolean {
  if (file.type.startsWith("video/")) return true;
  return VIDEO_EXTENSIONS.has(getExtension(file.name));
}

export function isExtractableDocumentFile(file: {
  name: string;
  type: string;
}): boolean {
  const ext = getExtension(file.name);
  if (ext === "pdf" || ext === "docx") return true;
  return (
    file.type === "application/pdf" ||
    file.type ===
      "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
  );
}

export function readFileAsBase64(file: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => {
      if (typeof reader.result !== "string") {
        reject(new Error("Failed to read file as base64"));
        return;
      }
      const comma = reader.result.indexOf(",");
      resolve(comma >= 0 ? reader.result.slice(comma + 1) : reader.result);
    };
    reader.onerror = () => reject(new Error("Failed reading file"));
    reader.readAsDataURL(file);
  });
}

export function isLikelyTextFile(file: {
  name: string;
  type: string;
}): boolean {
  if (
    file.type.startsWith("text/") ||
    file.type === "application/json" ||
    file.type === "application/xml" ||
    file.type === "application/javascript"
  ) {
    return true;
  }
  return TEXT_EXTENSIONS.has(getExtension(file.name));
}

export function validateImageCandidate(
  name: string,
  mimeType: string,
  size: number,
  currentCount: number,
  currentTotalBytes = 0,
  lang: LanguageMode = "ja",
): string | null {
  const isEn = lang === "en";
  if (!Number.isFinite(size) || size < 0) {
    return isEn
      ? `Invalid file size for image "${name}"`
      : `画像「${name}」のサイズが不正です`;
  }
  if (!Number.isFinite(currentCount) || currentCount < 0) {
    return isEn ? "Invalid attachment count" : "添付点数が不正です";
  }
  if (!Number.isFinite(currentTotalBytes) || currentTotalBytes < 0) {
    return isEn ? "Invalid total attachment size" : "添付合計サイズが不正です";
  }
  if (currentCount >= MAX_ATTACHMENTS_PER_MESSAGE) {
    return isEn
      ? `Maximum ${MAX_ATTACHMENTS_PER_MESSAGE} attachments per message`
      : `添付は1メッセージ最大 ${MAX_ATTACHMENTS_PER_MESSAGE} 点までです`;
  }
  if (!SUPPORTED_IMAGE_MIMES.has(mimeType)) {
    return isEn
      ? `Unsupported image format (${mimeType || name})`
      : `非対応の画像形式です (${mimeType || name})`;
  }
  if (size > MAX_IMAGE_BYTES) {
    return isEn
      ? `Image "${name}" exceeds the 5GB limit`
      : `画像「${name}」は 5GB 上限を超えています`;
  }
  if (currentTotalBytes + size > MAX_TOTAL_ATTACHMENTS_BYTES) {
    return isEn
      ? "Total attachment size exceeds the 5GB limit"
      : "添付ファイルの合計が 5GB 上限を超えます";
  }
  return null;
}

/** 添付ファイル（動画・テキスト・一般ファイル）を検証（最大 15 点・合計 5GB） */
export function validateAttachmentCandidate(
  name: string,
  size: number,
  currentTotalBytes: number,
  currentCount = 0,
  lang: LanguageMode = "ja",
): string | null {
  const isEn = lang === "en";
  if (!Number.isFinite(size) || size < 0) {
    return isEn
      ? `Invalid file size for "${name}"`
      : `「${name}」のファイルサイズが不正です`;
  }
  if (!Number.isFinite(currentCount) || currentCount < 0) {
    return isEn ? "Invalid attachment count" : "添付点数が不正です";
  }
  if (!Number.isFinite(currentTotalBytes) || currentTotalBytes < 0) {
    return isEn ? "Invalid total attachment size" : "添付合計サイズが不正です";
  }
  if (currentCount >= MAX_ATTACHMENTS_PER_MESSAGE) {
    return isEn
      ? `Maximum ${MAX_ATTACHMENTS_PER_MESSAGE} attachments per message`
      : `添付は1メッセージ最大 ${MAX_ATTACHMENTS_PER_MESSAGE} 点までです`;
  }
  if (size > MAX_SINGLE_FILE_BYTES) {
    return isEn
      ? `"${name}" exceeds the 5GB limit (${formatBytes(size)})`
      : `「${name}」は 5GB 上限を超えています (${formatBytes(size)})`;
  }
  if (currentTotalBytes + size > MAX_TOTAL_ATTACHMENTS_BYTES) {
    return isEn
      ? "Total attachment size exceeds the 5GB limit"
      : "添付ファイルの合計が 5GB 上限を超えます";
  }
  return null;
}

function readAsDataUrlRaw(file: Blob, name: string, mimeType: string): Promise<ImageAttachment> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => {
      if (typeof reader.result !== "string") {
        reject(new Error("Failed to encode image"));
        return;
      }
      resolve({
        name: name || "pasted-image.png",
        mimeType: mimeType || "image/png",
        dataUrl: reader.result,
      });
    };
    reader.onerror = () => reject(new Error(`Failed to read ${name}`));
    reader.readAsDataURL(file);
  });
}

/** 4MB 超の高解像度画像は canvas で安全に縮小・JPEG 圧縮し、WebView/SQLite OOM を防ぐ */
async function compressImageViaCanvas(file: File): Promise<ImageAttachment> {
  const objectUrl = URL.createObjectURL(file);
  try {
    const img = await new Promise<HTMLImageElement>((resolve, reject) => {
      const el = new Image();
      el.onload = () => resolve(el);
      el.onerror = () => reject(new Error("Failed to decode image"));
      el.src = objectUrl;
    });
    const maxDim = 2048;
    const scale = Math.min(1, maxDim / Math.max(img.width, img.height, 1));
    const width = Math.max(1, Math.round(img.width * scale));
    const height = Math.max(1, Math.round(img.height * scale));
    const canvas = document.createElement("canvas");
    canvas.width = width;
    canvas.height = height;
    const ctx = canvas.getContext("2d");
    if (!ctx) throw new Error("Canvas context unavailable");
    ctx.drawImage(img, 0, 0, width, height);
    const dataUrl = canvas.toDataURL("image/jpeg", 0.88);
    return {
      name: file.name || "compressed-image.jpg",
      mimeType: "image/jpeg",
      dataUrl,
    };
  } finally {
    URL.revokeObjectURL(objectUrl);
  }
}

export async function readImageFileAsAttachment(
  file: File,
): Promise<ImageAttachment> {
  if (
    file.size > IMAGE_AUTO_COMPRESS_THRESHOLD &&
    typeof document !== "undefined" &&
    typeof URL !== "undefined"
  ) {
    try {
      return await compressImageViaCanvas(file);
    } catch {
      // デコード不可時は元のデータ読込を試行（20MB 以上は Rust 側検証で保護）
    }
  }
  return readAsDataUrlRaw(
    file,
    file.name || "pasted-image.png",
    file.type || "image/png",
  );
}

/**
 * 大容量動画（最大 5GB）をメモリへ丸ごと読まず、ObjectURL 経由で代表キーフレーム最大 4 枚＋メタデータを安全抽出する
 */
export async function processVideoAttachment(file: File): Promise<AttachedFile> {
  const id = `${file.name}-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`;
  const frames: ImageAttachment[] = [];
  let durationSec: number | undefined;
  let resolution = "";

  if (typeof document !== "undefined" && typeof URL !== "undefined") {
    const objectUrl = URL.createObjectURL(file);
    try {
      const video = document.createElement("video");
      video.preload = "metadata";
      video.muted = true;
      video.playsInline = true;
      video.src = objectUrl;

      await new Promise<void>((resolve, reject) => {
        const timer = window.setTimeout(
          () => reject(new Error("Video metadata timeout")),
          6000,
        );
        video.onloadedmetadata = () => {
          window.clearTimeout(timer);
          resolve();
        };
        video.onerror = () => {
          window.clearTimeout(timer);
          reject(new Error("Unsupported video codec"));
        };
      });

      if (Number.isFinite(video.duration) && video.duration > 0) {
        durationSec = video.duration;
      }
      if (video.videoWidth > 0 && video.videoHeight > 0) {
        resolution = `${video.videoWidth}x${video.videoHeight}`;
        const maxW = 1024;
        const scale = Math.min(1, maxW / Math.max(video.videoWidth, 1));
        const canvas = document.createElement("canvas");
        canvas.width = Math.max(1, Math.round(video.videoWidth * scale));
        canvas.height = Math.max(1, Math.round(video.videoHeight * scale));
        const ctx = canvas.getContext("2d");

        if (ctx) {
          const total = durationSec ?? 1;
          const timestamps =
            total <= 1
              ? [0]
              : Array.from(
                  { length: VIDEO_KEYFRAME_COUNT },
                  (_, i) => ((i + 0.5) / VIDEO_KEYFRAME_COUNT) * total,
                );

          for (let i = 0; i < timestamps.length; i++) {
            const t = timestamps[i];
            try {
              await new Promise<void>((resolve, reject) => {
                const timer = window.setTimeout(
                  () => reject(new Error("Seek timeout")),
                  2500,
                );
                video.onseeked = () => {
                  window.clearTimeout(timer);
                  resolve();
                };
                video.currentTime = t;
              });
              ctx.drawImage(video, 0, 0, canvas.width, canvas.height);
              const dataUrl = canvas.toDataURL("image/jpeg", 0.82);
              frames.push({
                name: `${file.name} @ ${t.toFixed(1)}s`,
                mimeType: "image/jpeg",
                dataUrl,
              });
            } catch {
              // 個別フレームのシーク失敗は無視して続行
            }
          }
        }
      }
    } catch {
      // ブラウザ非対応コンテナ（MKV/HEVC等）はメタデータ添付へ安全フォールバック
    } finally {
      URL.revokeObjectURL(objectUrl);
    }
  }

  const metaLines = [
    `Type: Video (${file.type || getExtension(file.name) || "unknown"})`,
    `Size: ${formatBytes(file.size)}`,
    durationSec !== undefined ? `Duration: ${durationSec.toFixed(1)}s` : null,
    resolution ? `Resolution: ${resolution}` : null,
    frames.length > 0
      ? `Extracted Keyframes: ${frames.length} representative frames attached as images`
      : "Note: Browser could not decode frames for this codec; metadata only attached.",
  ].filter(Boolean);

  return {
    id,
    name: file.name,
    size: file.size,
    kind: "video",
    durationSec,
    frames,
    content: metaLines.join("\n"),
  };
}

/**
 * テキスト/一般ファイルを最大 5GB まで OOM せず安全読み込みする
 * - 512KB 以下のテキスト: 全文
 * - 512KB 超〜5GB のテキスト: Blob.slice() で先頭 64KB + 末尾 16KB のみ安全抽出
 * - バイナリ: メタデータサマリ
 */
export async function readGeneralFileSafely(file: File): Promise<AttachedFile> {
  const id = `${file.name}-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`;

  if (!isLikelyTextFile(file)) {
    return {
      id,
      name: file.name,
      size: file.size,
      kind: "binary",
      content: `Binary File Metadata\nName: ${file.name}\nMIME: ${file.type || "application/octet-stream"}\nSize: ${formatBytes(file.size)}`,
    };
  }

  if (file.size <= INLINE_TEXT_FULL_LIMIT) {
    const content = await file.text();
    return { id, name: file.name, size: file.size, kind: "text", content };
  }

  const head = await file.slice(0, LARGE_TEXT_HEAD_BYTES).text();
  const tail = await file
    .slice(Math.max(LARGE_TEXT_HEAD_BYTES, file.size - LARGE_TEXT_TAIL_BYTES))
    .text();
  const omitted = file.size - LARGE_TEXT_HEAD_BYTES - LARGE_TEXT_TAIL_BYTES;
  const content = `${head}\n\n... [Omitted ${formatBytes(Math.max(0, omitted))} from ${formatBytes(file.size)} file to prevent context/RAM overflow] ...\n\n${tail}`;

  return { id, name: file.name, size: file.size, kind: "text", content };
}

const EXT_TO_LANG: Record<string, string> = {
  rs: "rust",
  ts: "typescript",
  tsx: "tsx",
  js: "javascript",
  jsx: "jsx",
  py: "python",
  c: "c",
  h: "c",
  cpp: "cpp",
  hpp: "cpp",
  cc: "cpp",
  json: "json",
  toml: "toml",
  yaml: "yaml",
  yml: "yaml",
  md: "markdown",
  html: "html",
  css: "css",
  sh: "bash",
  ps1: "powershell",
  sql: "sql",
  gbnf: "ebnf",
};

export function inferCodeLanguage(filename: string): string {
  const ext = getExtension(filename);
  return ext ? EXT_TO_LANG[ext] ?? "" : "";
}

/** 添付ファイルをコードブロック付きでプロンプト本文へ結合する */
export function composePromptWithAttachments(
  prompt: string,
  attachments: AttachedFile[],
): string {
  const trimmed = prompt.trim();
  if (attachments.length === 0) return trimmed;

  const blocks = attachments.map((file) => {
    if (file.kind === "video") {
      return `### Attached Video: ${file.name}\n${file.content}`;
    }
    if (file.kind === "binary") {
      return `### Attached File: ${file.name}\n${file.content}`;
    }
    const lang = inferCodeLanguage(file.name);
    // 本文内の最長バッククォート連続数より1つ多いフェンスで安全に囲み、Markdown脱出を防止
    let maxRun = 2;
    const matches = file.content.match(/`+/g);
    if (matches) {
      for (const m of matches) {
        if (m.length > maxRun) maxRun = m.length;
      }
    }
    const fence = "`".repeat(maxRun + 1);
    return `### Attached File: ${file.name}\n${fence}${lang}\n${file.content}\n${fence}`;
  });

  if (!trimmed) {
    return blocks.join("\n\n");
  }
  return `${blocks.join("\n\n")}\n\n${trimmed}`;
}
