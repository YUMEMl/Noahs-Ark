import { Eye, EyeOff, Plus, Trash2 } from "lucide-react";
import { useEffect, useState } from "react";
import { resolveLanguage, tr } from "../../lib/i18n";
import { PROVIDER_QUICK_PRESETS } from "../../lib/providerPresets";
import { tauriApi } from "../../lib/tauri";
import { useChatStore } from "../../store/chatStore";
import { reinsertRemoved } from "../../lib/undo";
import type {
  ConnectionCheckResult,
  DiscoveredServer,
} from "../../types/llm";
import {
  GroupSheet,
  HAIRLINE_STYLE as hairline,
  INPUT_CLS as inputCls,
  INPUT_STYLE as inputStyle,
  isMaskedKey,
  SECONDARY_BTN_CLS as secondaryBtnCls,
  type SettingsTabProps,
} from "./shared";

export function ConnectionTab({ onSavedPulse }: SettingsTabProps) {
  const config = useChatStore((s) => s.config);
  const currentSession = useChatStore((s) => s.currentSession);
  const models = useChatStore((s) => s.models);
  const setApiUrl = useChatStore((s) => s.setApiUrl);
  const setApiKey = useChatStore((s) => s.setApiKey);
  const setModel = useChatStore((s) => s.setModel);
  const applyProfile = useChatStore((s) => s.applyProfile);
  const updateProfiles = useChatStore((s) => s.updateProfiles);
  const checkConnection = useChatStore((s) => s.checkConnection);

  const [urlDraft, setUrlDraft] = useState(config?.apiUrl ?? "");
  const [apiKeyDraft, setApiKeyDraft] = useState(config?.apiKey ?? "");
  const [showKey, setShowKey] = useState(false);
  const [modelDraft, setModelDraft] = useState(
    currentSession?.model || config?.defaultModel || "",
  );
  const [newProfileName, setNewProfileName] = useState("");
  const [checkResult, setCheckResult] = useState<ConnectionCheckResult | null>(
    null,
  );
  const [checking, setChecking] = useState(false);
  const [discovering, setDiscovering] = useState(false);
  const [discovered, setDiscovered] = useState<DiscoveredServer[] | null>(null);

  useEffect(() => {
    if (!config) return;
    setUrlDraft(config.apiUrl);
    setApiKeyDraft(config.apiKey ?? "");
    setModelDraft(currentSession?.model || config.defaultModel || "");
  }, [config, currentSession?.model]);

  if (!config) return null;
  const lang = resolveLanguage(config.ui.language);

  const handleTestConnection = async () => {
    setChecking(true);
    try {
      const res = await checkConnection(urlDraft, apiKeyDraft);
      setCheckResult(res);
      if (res.ok && res.models.length > 0 && !modelDraft.trim()) {
        setModelDraft(res.models[0]);
        await setModel(res.models[0]);
      }
    } catch (err) {
      setCheckResult({
        ok: false,
        latencyMs: 0,
        modelCount: 0,
        models: [],
        error: err instanceof Error ? err.message : String(err),
      });
    } finally {
      setChecking(false);
    }
  };

  const handleDiscover = async () => {
    setDiscovering(true);
    try {
      const found = await tauriApi.discoverLocalServers();
      setDiscovered(found);
    } finally {
      setDiscovering(false);
    }
  };

  const handleAddProfile = async () => {
    const name = newProfileName.trim();
    const apiUrl = urlDraft.trim();
    if (!name || !apiUrl) return;
    const ok = await updateProfiles([
      ...config.profiles,
      {
        id: `prof-${Date.now()}`,
        name,
        apiUrl,
        apiKey: apiKeyDraft.trim(),
        defaultModel: modelDraft.trim(),
      },
    ]);
    if (!ok) return;
    setNewProfileName("");
    onSavedPulse();
  };

  return (
    <>
  <GroupSheet
    label={tr(lang, "接続先エンドポイント", "API endpoint")}
    action={
      <button
        type="button"
        onClick={() => void handleDiscover()}
        disabled={discovering}
        className={secondaryBtnCls}
        style={{ borderColor: "var(--border-subtle)" }}
      >
        {discovering
          ? tr(lang, "検出中…", "Scanning…")
          : tr(lang, "ローカル自動検出", "Auto-discover local")}
      </button>
    }
  >
    <div className="space-y-3.5 p-4">
      <div>
        <label className="mb-1 block text-xs font-medium">
          API URL
        </label>
        <div className="flex gap-2">
          <input
            type="text"
            value={urlDraft}
            onChange={(e) => setUrlDraft(e.target.value)}
            onBlur={() => {
              if (urlDraft.trim() && urlDraft.trim() !== config.apiUrl) {
                void setApiUrl(urlDraft.trim()).then((ok) => ok && onSavedPulse());
              }
            }}
            placeholder="http://127.0.0.1:1235"
            className={`${inputCls} flex-1 font-mono`}
            style={inputStyle}
          />
          <button
            type="button"
            onClick={() => void handleTestConnection()}
            disabled={checking}
            className={secondaryBtnCls}
            style={{ borderColor: "var(--border-subtle)" }}
          >
            {checking
              ? tr(lang, "確認中…", "Testing…")
              : tr(lang, "接続テスト", "Test")}
          </button>
        </div>
        {/* 1-Click Local / Cloud Provider Presets */}
        <div className="mt-2 flex flex-wrap items-center gap-1">
          {PROVIDER_QUICK_PRESETS.map((preset) => {
            const active =
              urlDraft.trim().replace(/\/+$/, "") ===
              preset.apiUrl.replace(/\/+$/, "");
            return (
              <button
                key={preset.id}
                type="button"
                onClick={async () => {
                  setUrlDraft(preset.apiUrl);
                  let ok = await setApiUrl(preset.apiUrl);
                  if (ok && preset.defaultModel) {
                    setModelDraft(preset.defaultModel);
                    ok = await setModel(preset.defaultModel);
                  }
                  if (ok) onSavedPulse();
                }}
                className="rounded-md border px-2 py-0.5 text-[10.5px] transition-colors duration-75 hover:bg-black/[0.04] dark:hover:bg-white/[0.06]"
                style={{
                  backgroundColor: active
                    ? "var(--nav-accent-bg)"
                    : "var(--bg-input)",
                  borderColor: active
                    ? "var(--accent-border)"
                    : "var(--border-subtle)",
                  color: active
                    ? "var(--nav-accent-text)"
                    : "var(--text-secondary)",
                }}
                title={preset.apiUrl}
              >
                {preset.label}
              </button>
            );
          })}
        </div>
        {discovered && (
          <div
            className="mt-2 divide-y rounded-md border text-xs"
            style={{
              backgroundColor: "var(--bg-input)",
              borderColor: "var(--border-subtle)",
            }}
          >
            {discovered.length === 0 ? (
              <p
                className="px-3 py-2 text-[11px]"
                style={{ color: "var(--text-secondary)" }}
              >
                {tr(
                  lang,
                  "稼働中のローカルサーバーは見つかりませんでした",
                  "No running local server detected",
                )}
              </p>
            ) : (
              discovered.map((srv) => (
                <button
                  key={srv.apiUrl}
                  type="button"
                  onClick={async () => {
                    setUrlDraft(srv.apiUrl);
                    let ok = await setApiUrl(srv.apiUrl);
                    if (ok && srv.models[0]) {
                      setModelDraft(srv.models[0]);
                      ok = await setModel(srv.models[0]);
                    }
                    if (ok) onSavedPulse();
                  }}
                  className="flex w-full items-center justify-between px-3 py-2 text-left hover:bg-black/[0.04] dark:hover:bg-white/[0.04]"
                  style={hairline}
                >
                  <span className="truncate font-mono text-[11.5px]">
                    {srv.label} · {srv.apiUrl}
                  </span>
                  <span className="font-mono text-[11px] text-[var(--success)]">
                    {srv.latencyMs}ms
                  </span>
                </button>
              ))
            )}
          </div>
        )}
        {checkResult && (
          <p
            className={`mt-2 font-mono text-xs ${
              checkResult.ok ? "text-[var(--success)]" : "text-[var(--danger)]"
            }`}
          >
            {checkResult.ok
              ? `${tr(lang, "接続OK", "Connected")} · ${checkResult.latencyMs}ms · ${checkResult.modelCount} ${tr(lang, "モデル", "models")}${
                  checkResult.serverCtxSize
                    ? ` · ${checkResult.serverCtxSize.toLocaleString()} ctx`
                    : ""
                }`
              : `${tr(lang, "接続失敗", "Connection failed")}: ${checkResult.error}`}
          </p>
        )}
      </div>

      <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
        <div>
          <label className="mb-1 block text-xs font-medium">
            {tr(lang, "API キー（外部 API 用）", "API key (external APIs)")}
          </label>
          <div className="flex gap-1.5">
            <input
              type={showKey ? "text" : "password"}
              value={isMaskedKey(apiKeyDraft) ? "" : apiKeyDraft}
              onChange={(e) => setApiKeyDraft(e.target.value)}
              onBlur={() => {
                if (apiKeyDraft !== config.apiKey) {
                  void setApiKey(apiKeyDraft).then((ok) => ok && onSavedPulse());
                }
              }}
              placeholder={
                isMaskedKey(apiKeyDraft)
                  ? tr(lang, "保存済み", "Saved")
                  : tr(lang, "ローカル時は空欄", "Leave empty for local")
              }
              className={`${inputCls} flex-1 font-mono`}
              style={inputStyle}
            />
            {isMaskedKey(apiKeyDraft) && (
              <button
                type="button"
                onClick={() => {
                  setApiKeyDraft("");
                  void setApiKey("").then((ok) => ok && onSavedPulse());
                }}
                className="shrink-0 rounded-md border border-[var(--danger-border)] px-2 text-[11px] text-[var(--danger)]"
              >
                {tr(lang, "削除", "Clear")}
              </button>
            )}
            <button
              type="button"
              onClick={() => setShowKey((s) => !s)}
              className="rounded-md border px-2"
              style={{
                borderColor: "var(--border-subtle)",
                color: "var(--text-muted)",
              }}
              aria-label={tr(lang, "APIキー表示切替", "Toggle API key visibility")}
            >
              {showKey ? (
                <EyeOff className="h-3.5 w-3.5" />
              ) : (
                <Eye className="h-3.5 w-3.5" />
              )}
            </button>
          </div>
        </div>
        <div>
          <label className="mb-1 block text-xs font-medium">
            {tr(lang, "デフォルトモデル", "Default model")}
          </label>
          <input
            type="text"
            value={modelDraft}
            onChange={(e) => setModelDraft(e.target.value)}
            onBlur={() => {
              if (modelDraft.trim()) {
                void setModel(modelDraft.trim()).then((ok) => ok && onSavedPulse());
              }
            }}
            list="detected-models-list"
            placeholder={tr(lang, "サーバー既定", "Server default")}
            className={`${inputCls} font-mono`}
            style={inputStyle}
          />
          <datalist id="detected-models-list">
            {models.map((m) => (
              <option key={m} value={m} />
            ))}
          </datalist>
        </div>
      </div>
    </div>
  </GroupSheet>

  <GroupSheet label={tr(lang, "接続プロファイル", "Connection profiles")}>
    <div className="flex gap-2 p-3.5">
      <input
        type="text"
        value={newProfileName}
        onChange={(e) => setNewProfileName(e.target.value)}
        placeholder={tr(lang, "プロファイル名…", "Profile name…")}
        className={`${inputCls} flex-1`}
        style={inputStyle}
      />
      <button
        type="button"
        onClick={() => void handleAddProfile()}
        disabled={!newProfileName.trim() || !urlDraft.trim()}
        className={secondaryBtnCls}
        style={{ borderColor: "var(--border-subtle)" }}
      >
        <Plus className="h-3.5 w-3.5" />
        {tr(lang, "登録", "Save")}
      </button>
    </div>
    {config.profiles.map((prof) => {
      const selected =
        config.apiUrl.trim().replace(/\/+$/, "") ===
        prof.apiUrl.trim().replace(/\/+$/, "");
      return (
        <div
          key={prof.id}
          className="flex items-center justify-between gap-2 px-3 py-2"
          style={hairline}
        >
          <button
            type="button"
            onClick={() => {
              void applyProfile(prof).then((ok) => ok && onSavedPulse());
            }}
            className="flex min-w-0 flex-1 items-center gap-2.5 rounded-md px-2 py-1 text-left hover:bg-black/[0.04] dark:hover:bg-white/[0.04]"
          >
            <span
              className="h-1.5 w-1.5 shrink-0 rounded-full"
              style={{
                backgroundColor: selected
                  ? "var(--accent)"
                  : "transparent",
              }}
            />
            <div className="min-w-0 flex-1">
              <span className="truncate text-xs font-medium">
                {prof.name}
              </span>
              <p
                className="truncate font-mono text-[11px]"
                style={{ color: "var(--text-secondary)" }}
              >
                {prof.apiUrl}
                {prof.defaultModel ? ` · ${prof.defaultModel}` : ""}
              </p>
            </div>
          </button>
          <button
            type="button"
            onClick={async () => {
              const index = config.profiles.findIndex((p) => p.id === prof.id);
              const ok = await updateProfiles(
                config.profiles.filter((p) => p.id !== prof.id),
              );
              if (!ok) return;
              useChatStore.getState().showToast(
                tr(lang, `「${prof.name}」を削除しました`, `Deleted "${prof.name}"`),
                "info",
                {
                  action: {
                    label: tr(lang, "元に戻す", "Undo"),
                    // Put back only this profile, into the list as it is now.
                    run: () => {
                      const current = useChatStore.getState().config?.profiles ?? [];
                      const next = reinsertRemoved(current, prof, index);
                      if (next) void updateProfiles(next);
                    },
                  },
                },
              );
            }}
            className="rounded p-1.5 hover:text-[var(--danger)]"
            style={{ color: "var(--text-muted)" }}
            aria-label={tr(
              lang,
              `${prof.name} を削除`,
              `Delete ${prof.name}`,
            )}
          >
            <Trash2 className="h-3.5 w-3.5" />
          </button>
        </div>
      );
    })}
  </GroupSheet>

    </>
  );
}
