import { Plus, X } from "lucide-react";
import { useEffect, useState } from "react";
import { resolveLanguage, tr } from "../../lib/i18n";
import { tauriApi } from "../../lib/tauri";
import { useChatStore } from "../../store/chatStore";
import {
  DEFAULT_AUTO_ROUTER_CONFIG,
  type RouterTestResult,
} from "../../types/llm";
import { McpServersPanel } from "../McpServersPanel";
import { ToggleSwitch } from "../ToggleSwitch";
import {
  Disclosure,
  GroupSheet,
  RadioRow,
  HAIRLINE_STYLE as hairline,
  INPUT_CLS as inputCls,
  INPUT_STYLE as inputStyle,
  PERMISSION_ROWS,
  SECONDARY_BTN_CLS as secondaryBtnCls,
  type SettingsTabProps,
} from "./shared";

export function AgentTab({ onSavedPulse }: SettingsTabProps) {
  const config = useChatStore((s) => s.config);
  const updatePermissionLevel = useChatStore((s) => s.updatePermissionLevel);
  const updateAutoReviewConfig = useChatStore((s) => s.updateAutoReviewConfig);
  const setAgentMode = useChatStore((s) => s.setAgentMode);
  const setWebSearchEnabled = useChatStore((s) => s.setWebSearchEnabled);
  const updateRagConfig = useChatStore((s) => s.updateRagConfig);
  const setRouterConfig = useChatStore((s) => s.setRouterConfig);
  const testRouterConnection = useChatStore((s) => s.testRouterConnection);
  const showToast = useChatStore((s) => s.showToast);

  const routerCfg = config?.router ?? DEFAULT_AUTO_ROUTER_CONFIG;
  const currentLang = resolveLanguage(config?.ui.language);
  const defaultRouterSample = { ja: "RustでVecの合計を求める関数を書いて", en: "Write a Rust function to sum a Vec<i32>" };

  const [routerUrlDraft, setRouterUrlDraft] = useState(routerCfg.apiUrl);
  const [routerModelDraft, setRouterModelDraft] = useState(routerCfg.model);
  const [routerTimeoutDraft, setRouterTimeoutDraft] = useState(
    String(routerCfg.timeoutMs),
  );
  const [routerDryDraft, setRouterDryDraft] = useState(
    String(routerCfg.codeDryMultiplier),
  );
  const [routerSamplePrompt, setRouterSamplePrompt] = useState(
    tr(currentLang, defaultRouterSample.ja, defaultRouterSample.en),
  );
  const [routerTesting, setRouterTesting] = useState(false);
  const [routerTestResult, setRouterTestResult] =
    useState<RouterTestResult | null>(null);
  const [routerErr, setRouterErr] = useState<string | null>(null);

  const [autoReviewPromptDraft, setAutoReviewPromptDraft] = useState(
    config?.autoReviewCustomPrompt ?? "",
  );
  const [newPrefixInput, setNewPrefixInput] = useState("");
  // 「すべて許可」は確認なしでコマンドを実行させるため、2 回押したときだけ切り替える
  const [confirmAllowAll, setConfirmAllowAll] = useState(false);

  useEffect(() => {
    setRouterSamplePrompt((prev) => {
      if (prev === defaultRouterSample.ja || prev === defaultRouterSample.en) {
        return currentLang === "en"
          ? defaultRouterSample.en
          : defaultRouterSample.ja;
      }
      return prev;
    });
  }, [currentLang]);

  useEffect(() => {
    if (!config) return;
    setAutoReviewPromptDraft(config.autoReviewCustomPrompt ?? "");
    const rc = config.router ?? DEFAULT_AUTO_ROUTER_CONFIG;
    setRouterUrlDraft(rc.apiUrl);
    setRouterModelDraft(rc.model);
    setRouterTimeoutDraft(String(rc.timeoutMs));
    setRouterDryDraft(String(rc.codeDryMultiplier));
  }, [config]);

  if (!config) return null;
  const lang = resolveLanguage(config.ui.language);
  const extraPrefixes = config.autoReviewExtraReadonlyPrefixes ?? [];

  const patchRouter = async (patch: Partial<typeof routerCfg>) => {
    setRouterErr(null);
    const next = { ...routerCfg, ...patch };
    if (await setRouterConfig(next)) onSavedPulse();
  };

  const commitRouterTextFields = async () => {
    const timeoutMs = Number.parseInt(routerTimeoutDraft.trim(), 10);
    const codeDryMultiplier = Number.parseFloat(routerDryDraft.trim());
    if (!Number.isFinite(timeoutMs) || timeoutMs < 200 || timeoutMs > 10000) {
      setRouterErr(
        tr(
          lang,
          "タイムアウトは 200〜10000 ms で指定してください",
          "Timeout must be between 200 and 10000 ms",
        ),
      );
      return;
    }
    if (
      !Number.isFinite(codeDryMultiplier) ||
      codeDryMultiplier < 0 ||
      codeDryMultiplier > 5
    ) {
      setRouterErr(
        tr(
          lang,
          "DRY multiplier は 0.0〜5.0 で指定してください",
          "DRY multiplier must be between 0.0 and 5.0",
        ),
      );
      return;
    }
    await patchRouter({
      apiUrl: routerUrlDraft.trim(),
      model: routerModelDraft.trim() || DEFAULT_AUTO_ROUTER_CONFIG.model,
      timeoutMs,
      codeDryMultiplier,
    });
  };

  const handleTestRouter = async () => {
    setRouterTesting(true);
    setRouterTestResult(null);
    try {
      await commitRouterTextFields();
      const latest = useChatStore.getState().config?.router ?? routerCfg;
      const res = await testRouterConnection(latest, routerSamplePrompt);
      setRouterTestResult(res);
    } catch (err) {
      setRouterTestResult({
        ok: false,
        route: "fallback",
        latencyMs: 0,
        rawOutput: null,
        error: err instanceof Error ? err.message : String(err),
      });
    } finally {
      setRouterTesting(false);
    }
  };

  const handleAddPrefix = async () => {
    const candidate = newPrefixInput.trim().toLowerCase();
    if (!candidate) return;
    const cur = config.autoReviewExtraReadonlyPrefixes ?? [];
    const next = cur.includes(candidate) ? cur : [...cur, candidate];
    if (await updateAutoReviewConfig(autoReviewPromptDraft, next)) {
      setNewPrefixInput("");
      onSavedPulse();
    }
  };

  const handleRemovePrefix = async (prefix: string) => {
    const cur = config.autoReviewExtraReadonlyPrefixes ?? [];
    const ok = await updateAutoReviewConfig(
      autoReviewPromptDraft,
      cur.filter((p) => p !== prefix),
    );
    if (ok) onSavedPulse();
  };

  const handleCommitAutoReviewPrompt = async () => {
    if (
      autoReviewPromptDraft.trim() ===
      (config.autoReviewCustomPrompt ?? "").trim()
    ) {
      return;
    }
    const ok = await updateAutoReviewConfig(
      autoReviewPromptDraft,
      config.autoReviewExtraReadonlyPrefixes ?? [],
    );
    if (ok) onSavedPulse();
  };

  return (
  <>
    <GroupSheet label={tr(lang, "ツール連携", "Tools & integrations")}>
      <div className="flex items-center justify-between gap-4 px-4 py-3">
        <div>
          <p className="text-xs font-medium">
            {tr(lang, "自律エージェント", "Agent mode")}
          </p>
          <p
            className="mt-0.5 text-[11px]"
            style={{ color: "var(--text-secondary)" }}
          >
            {tr(
              lang,
              "ファイル読込・検索・編集・コマンド実行ツールを使います",
              "Enable workspace file read, search, edit, and command tools",
            )}
          </p>
        </div>
        <ToggleSwitch
          checked={config.agentMode}
          onChange={(v) => {
            void setAgentMode(v).then((ok) => ok && onSavedPulse());
          }}
          ariaLabel={tr(lang, "自律エージェント", "Agent mode")}
        />
      </div>
      <div
        className="flex items-center justify-between gap-4 px-4 py-3"
        style={hairline}
      >
        <div>
          <p className="text-xs font-medium">
            {tr(lang, "ローカル RAG", "Local RAG")}
          </p>
          <p
            className="mt-0.5 text-[11px]"
            style={{ color: "var(--text-secondary)" }}
          >
            {tr(
              lang,
              "登録ドキュメントから関連抜粋を自動で参照します",
              "Automatically retrieve relevant snippets from indexed documents",
            )}
          </p>
        </div>
        <ToggleSwitch
          checked={config.rag.enabled}
          onChange={(v) => {
            void updateRagConfig({ ...config.rag, enabled: v }).then((ok) => ok && onSavedPulse());
          }}
          ariaLabel={tr(lang, "ローカルRAG", "Local RAG")}
        />
      </div>
      <div
        className="flex items-center justify-between gap-4 px-4 py-3"
        style={hairline}
      >
        <div>
          <p className="text-xs font-medium">
            {tr(lang, "Web 検索", "Web search")}
          </p>
          <p
            className="mt-0.5 text-[11px]"
            style={{ color: "var(--text-secondary)" }}
          >
            {tr(
              lang,
              "最新情報が必要なときに DuckDuckGo 検索結果を付与します",
              "Inject DuckDuckGo search snippets when fresh web info is needed",
            )}
          </p>
        </div>
        <ToggleSwitch
          checked={config.webSearchEnabled}
          onChange={(v) => {
            void setWebSearchEnabled(v).then((ok) => ok && onSavedPulse());
          }}
          ariaLabel={tr(lang, "Web検索", "Web search")}
        />
      </div>
    </GroupSheet>

    <GroupSheet
      label={tr(lang, "コマンド実行権限", "Command execution policy")}
    >
      <div
        role="radiogroup"
        aria-label={tr(lang, "コマンド実行権限", "Command permissions")}
      >
      {PERMISSION_ROWS.map((row) => {
        const selected =
          (config.permissionLevel ?? "off") === row.level;
        return (
          <RadioRow
            key={row.level}
            selected={selected}
            onSelect={() => {
              if (row.level === "allow_all" && !selected && !confirmAllowAll) {
                setConfirmAllowAll(true);
                return;
              }
              setConfirmAllowAll(false);
              void updatePermissionLevel(row.level).then((ok) => ok && onSavedPulse());
            }}
            onBlur={() => {
              if (row.level === "allow_all") setConfirmAllowAll(false);
            }}
            title={lang === "en" ? row.titleEn : row.title}
            description={
              row.level === "allow_all" && confirmAllowAll ? (
                <span className="font-medium" style={{ color: "var(--status-error)" }}>
                  {tr(
                    lang,
                    "もう一度押すと、確認なしですべてのコマンドを実行します",
                    "Click again to run every command without asking",
                  )}
                </span>
              ) : (
                <span style={{ color: "var(--text-secondary)" }}>
                  {lang === "en" ? row.descEn : row.desc}
                </span>
              )
            }
          />
        );
      })}
      </div>
    </GroupSheet>

    {(config.permissionLevel ?? "off") === "auto_review" && (
      <GroupSheet
        label={tr(lang, "自動レビュー設定", "Auto-Review configuration")}
      >
        <div className="space-y-2 p-4">
          <div className="flex items-center justify-between">
            <label className="text-xs font-medium">
              {tr(lang, "カスタム指針", "Custom guidelines")}
            </label>
            <span
              className="font-mono text-[10.5px]"
              style={{ color: "var(--text-muted)" }}
            >
              {autoReviewPromptDraft.length} / 2000
            </span>
          </div>
          <textarea
            rows={3}
            value={autoReviewPromptDraft}
            onChange={(e) => setAutoReviewPromptDraft(e.target.value)}
            onBlur={() => void handleCommitAutoReviewPrompt()}
            placeholder={tr(
              lang,
              "自動レビュー時に適用する追加指示を入力…",
              "Additional review instructions for Auto-Review…",
            )}
            className={inputCls}
            style={inputStyle}
          />
        </div>

        <div className="space-y-2.5 p-4" style={hairline}>
          <p className="text-xs font-medium">
            {tr(
              lang,
              "追加の読み取り専用コマンド",
              "Extra read-only command prefixes",
            )}
          </p>
          <div className="flex gap-2">
            <input
              type="text"
              value={newPrefixInput}
              onChange={(e) => setNewPrefixInput(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") {
                  e.preventDefault();
                  void handleAddPrefix();
                }
              }}
              placeholder={tr(lang, "例: fd, wc, tree, jq", "e.g. fd, wc, tree, jq")}
              className={`${inputCls} flex-1 font-mono`}
              style={inputStyle}
            />
            <button
              type="button"
              onClick={() => void handleAddPrefix()}
              disabled={!newPrefixInput.trim()}
              className={secondaryBtnCls}
              style={{ borderColor: "var(--border-subtle)" }}
            >
              <Plus className="h-3.5 w-3.5" />
              {tr(lang, "追加", "Add")}
            </button>
          </div>
          {extraPrefixes.length > 0 && (
            <div className="flex flex-wrap gap-1.5">
              {extraPrefixes.map((prefix) => (
                <span
                  key={prefix}
                  className="inline-flex items-center gap-1 rounded-md border px-2 py-0.5 font-mono text-[11px]"
                  style={{
                    borderColor: "var(--border-strong)",
                    backgroundColor: "var(--bg-input)",
                  }}
                >
                  {prefix}
                  <button
                    type="button"
                    onClick={() => void handleRemovePrefix(prefix)}
                    className="opacity-60 hover:text-[var(--danger)] hover:opacity-100"
                    aria-label={tr(
                      lang,
                      `${prefix} を削除`,
                      `Remove ${prefix}`,
                    )}
                  >
                    <X className="h-3 w-3" />
                  </button>
                </span>
              ))}
            </div>
          )}
        </div>
      </GroupSheet>
    )}

    <McpServersPanel
      lang={lang}
      servers={config.mcpServers ?? []}
      onSaveServers={async (next) => {
        try {
          const updated = await tauriApi.updateMcpServers(next);
          useChatStore.setState({ config: updated });
          onSavedPulse();
          return true;
        } catch (err) {
          useChatStore
            .getState()
            .showError("MCP サーバーを保存できませんでした", "Couldn't save MCP servers", err);
          return false;
        }
      }}
      onToast={showToast}
    />

    <GroupSheet
      label={tr(
        lang,
        "自動振り分け（Auto-Router・126M 意図分類モデル）",
        "Auto routing (Auto-Router, 126M intent model)",
      )}
    >
      <div className="flex items-center justify-between gap-4 px-4 py-3">
        <div>
          <p className="text-xs font-medium">
            {tr(lang, "Auto-Router を有効化", "Enable Auto-Router")}
          </p>
          <p
            className="mt-0.5 text-[11px]"
            style={{ color: "var(--text-secondary)" }}
          >
            {tr(
              lang,
              "入力に応じて DRY・RAG・Agent をターン単位で自動切替します",
              "Automatically tune DRY, RAG, and Agent mode per turn",
            )}
          </p>
        </div>
        <ToggleSwitch
          checked={routerCfg.enabled}
          onChange={(v) => void patchRouter({ enabled: v })}
          ariaLabel={tr(lang, "Auto-Routerを有効化", "Enable Auto-Router")}
        />
      </div>

      <div className="px-4 py-3" style={hairline}>
        <Disclosure
          summary={tr(lang, "詳細設定", "Advanced")}
          hint={tr(lang, "接続先・タイムアウト・振り分け後の調整", "Endpoint, timeout, tuning after routing")}
        >
          <div className="space-y-3 p-4" style={hairline}>
            <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
              <div>
                <label className="mb-1 block text-xs font-medium">
                  {tr(lang, "ルーター URL", "Router URL")}
                </label>
                <input
                  type="text"
                  value={routerUrlDraft}
                  onChange={(e) => setRouterUrlDraft(e.target.value)}
                  onBlur={() => void commitRouterTextFields()}
                  placeholder="http://127.0.0.1:1236"
                  className={`${inputCls} font-mono`}
                  style={inputStyle}
                />
              </div>
              <div>
                <label className="mb-1 block text-xs font-medium">
                  {tr(lang, "ルーターモデル", "Router model")}
                </label>
                <input
                  type="text"
                  value={routerModelDraft}
                  onChange={(e) => setRouterModelDraft(e.target.value)}
                  onBlur={() => void commitRouterTextFields()}
                  placeholder="noahs-ark-router-126m"
                  className={`${inputCls} font-mono`}
                  style={inputStyle}
                />
              </div>
            </div>

            <div className="grid grid-cols-2 gap-3">
              <div>
                <label className="mb-1 block text-xs font-medium">
                  {tr(lang, "タイムアウト (ms)", "Timeout (ms)")}
                </label>
                <input
                  type="number"
                  min={200}
                  max={10000}
                  step={100}
                  value={routerTimeoutDraft}
                  onChange={(e) => setRouterTimeoutDraft(e.target.value)}
                  onBlur={() => void commitRouterTextFields()}
                  className={`${inputCls} font-mono tabular-nums`}
                  style={inputStyle}
                />
              </div>
              <div>
                <label className="mb-1 block text-xs font-medium">
                  {tr(lang, "code 判定時 DRY", "DRY multiplier on code")}
                </label>
                <input
                  type="number"
                  min={0}
                  max={5}
                  step={0.1}
                  value={routerDryDraft}
                  onChange={(e) => setRouterDryDraft(e.target.value)}
                  onBlur={() => void commitRouterTextFields()}
                  className={`${inputCls} font-mono tabular-nums`}
                  style={inputStyle}
                />
              </div>
            </div>
            {routerErr && (
              <p className="text-xs text-[var(--danger)]">{routerErr}</p>
            )}
          </div>

          <div
            className="flex items-center justify-between gap-4 px-4 py-2.5"
            style={hairline}
          >
            <span className="text-xs">
              {tr(
                lang,
                "rag 判定時にローカル RAG を自動実行",
                "Auto-enable local RAG when routed to rag",
              )}
            </span>
            <ToggleSwitch
              checked={routerCfg.autoEnableRag}
              onChange={(v) => void patchRouter({ autoEnableRag: v })}
              ariaLabel={tr(lang, "rag判定時の自動RAG", "Auto-RAG on rag route")}
            />
          </div>
          <div
            className="flex items-center justify-between gap-4 px-4 py-2.5"
            style={hairline}
          >
            <span className="text-xs">
              {tr(
                lang,
                "agent 判定時に Agent を自動有効化",
                "Auto-enable agent mode when routed to agent",
              )}
            </span>
            <ToggleSwitch
              checked={routerCfg.autoEnableAgent}
              onChange={(v) => void patchRouter({ autoEnableAgent: v })}
              ariaLabel={tr(lang, "agent判定時の自動Agent", "Auto-agent on agent route")}
            />
          </div>

          <div className="space-y-2 p-4" style={hairline}>
            <div className="flex gap-2">
              <input
                type="text"
                value={routerSamplePrompt}
                onChange={(e) => setRouterSamplePrompt(e.target.value)}
                placeholder={tr(lang, "分類テスト入力", "Sample prompt to classify")}
                className={`${inputCls} flex-1`}
                style={inputStyle}
              />
              <button
                type="button"
                onClick={() => void handleTestRouter()}
                disabled={routerTesting}
                className={secondaryBtnCls}
                style={{ borderColor: "var(--border-subtle)" }}
              >
                {routerTesting
                  ? tr(lang, "分類中…", "Routing…")
                  : tr(lang, "分類テスト", "Test route")}
              </button>
            </div>
            {routerTestResult && (
              <p
                className={`font-mono text-xs tabular-nums ${
                  routerTestResult.ok
                    ? "text-[var(--success)]"
                    : "text-[var(--danger)]"
                }`}
              >
                {routerTestResult.ok
                  ? `route=${routerTestResult.route} · ${routerTestResult.latencyMs}ms`
                  : `${tr(lang, "フォールバック", "Fallback")}: ${routerTestResult.error ?? "error"} (${routerTestResult.latencyMs}ms)`}
              </p>
            )}
          </div>
        </Disclosure>
      </div>
    </GroupSheet>
  </>
  );
}
