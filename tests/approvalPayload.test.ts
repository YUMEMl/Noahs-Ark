import { describe, expect, test } from "bun:test";
import { parseApprovalPayload } from "../src/lib/approvalPayload";

const base = {
  nonce: "a".repeat(64),
  theme: "light",
  lang: "ja",
  kind: "command",
  heading: "このコマンドを実行しますか？",
  code: "bun test src/lib/endpoint.test.ts",
  message: null,
  facts: [{ label: "作業フォルダ", value: "C:\\work" }],
  warning: null,
  okLabel: "許可して実行",
  cancelLabel: "拒否",
  tone: "calm",
  defaultOk: true,
};

describe("approval window payload", () => {
  test("a well-formed request is accepted as is", () => {
    const p = parseApprovalPayload(base);
    expect(p).not.toBeNull();
    expect(p?.code).toBe(base.code);
    expect(p?.facts).toEqual(base.facts);
    expect(p?.caution).toBe(false);
    expect(p?.defaultOk).toBe(true);
  });

  test("a high-risk request never starts with allow focused", () => {
    const p = parseApprovalPayload({ ...base, tone: "caution", defaultOk: true });
    expect(p?.caution).toBe(true);
    expect(p?.defaultOk).toBe(false);
  });

  test("missing or malformed requests cannot be shown", () => {
    expect(parseApprovalPayload(undefined)).toBeNull();
    expect(parseApprovalPayload({ ...base, nonce: "short" })).toBeNull();
    expect(parseApprovalPayload({ ...base, kind: "other" })).toBeNull();
    expect(parseApprovalPayload({ ...base, tone: "loud" })).toBeNull();
    expect(parseApprovalPayload({ ...base, code: 42 })).toBeNull();
    expect(parseApprovalPayload({ ...base, facts: [{ label: "x" }] })).toBeNull();
  });

  test("unknown themes fall back to dark", () => {
    expect(parseApprovalPayload({ ...base, theme: "sepia" })?.theme).toBe("dark");
  });
});
