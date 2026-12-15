import { describe, expect, test } from "bun:test";
import {
  MAX_ATTACHMENTS_PER_MESSAGE,
  MAX_SINGLE_FILE_BYTES,
  composePromptWithAttachments,
  formatBytes,
  inferCodeLanguage,
  isExtractableDocumentFile,
  isSupportedVideoFile,
  validateAttachmentCandidate,
  validateImageCandidate,
} from "../src/lib/attachments";

describe("attachments utilities", () => {
  test("infers code language from extensions", () => {
    expect(inferCodeLanguage("main.rs")).toBe("rust");
    expect(inferCodeLanguage("App.tsx")).toBe("tsx");
    expect(inferCodeLanguage("grammar.gbnf")).toBe("ebnf");
    expect(inferCodeLanguage("README")).toBe("");
  });

  test("enforces 15-item count and 5GB size limits", () => {
    const oneGb = 1024 * 1024 * 1024;
    expect(MAX_ATTACHMENTS_PER_MESSAGE).toBe(15);
    expect(MAX_SINGLE_FILE_BYTES).toBe(5 * oneGb);

    expect(validateAttachmentCandidate("movie.mp4", 4 * oneGb, 0, 0)).toBeNull();
    expect(
      validateAttachmentCandidate("huge.bin", 6 * oneGb, 0, 0),
    ).toContain("5GB");
    expect(
      validateAttachmentCandidate("part2.bin", 2 * oneGb, 4 * oneGb, 1),
    ).toContain("5GB");
    expect(
      validateAttachmentCandidate("sixteenth.txt", 100, 0, 15),
    ).toContain("15");
  });

  test("detects video extensions and formats byte sizes cleanly", () => {
    expect(isSupportedVideoFile({ name: "clip.mp4", type: "" })).toBe(true);
    expect(isSupportedVideoFile({ name: "raw.mkv", type: "" })).toBe(true);
    expect(isSupportedVideoFile({ name: "doc.md", type: "text/markdown" })).toBe(
      false,
    );
    expect(formatBytes(2 * 1024 * 1024 * 1024)).toBe("2.00 GB");
    expect(formatBytes(15 * 1024 * 1024)).toBe("15.0 MB");
  });

  test("composes prompt with safe fenced blocks even when file contains backticks", () => {
    const prompt = composePromptWithAttachments("レビューして", [
      {
        id: "1",
        name: "note.md",
        size: 32,
        content: "```ts\nconst x = 1;\n```",
      },
    ]);
    expect(prompt).toContain("````markdown");
    expect(prompt).toContain("レビューして");
  });

  test("validates vision image MIME, 5GB size, and 15-item limit", () => {
    const oneGb = 1024 * 1024 * 1024;
    expect(
      validateImageCandidate("screen.png", "image/png", 1024, 14, 0),
    ).toBeNull();
    expect(
      validateImageCandidate("bad.svg", "image/svg+xml", 1024, 0, 0),
    ).toContain("非対応");
    expect(
      validateImageCandidate("huge.png", "image/png", 6 * oneGb, 0, 0),
    ).toContain("5GB");
    expect(
      validateImageCandidate("sixteenth.png", "image/png", 1024, 15, 0),
    ).toContain("15");
  });

  test("detects PDF and DOCX files for direct Rust text extraction", () => {
    expect(isExtractableDocumentFile({ name: "report.pdf", type: "" })).toBe(true);
    expect(isExtractableDocumentFile({ name: "spec.DOCX", type: "" })).toBe(true);
    expect(
      isExtractableDocumentFile({ name: "blob", type: "application/pdf" }),
    ).toBe(true);
    expect(isExtractableDocumentFile({ name: "notes.txt", type: "text/plain" })).toBe(false);
  });
});
