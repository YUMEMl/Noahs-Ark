import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { Check, Copy, FolderOpen, Play, Square, Terminal } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { resolveLanguage, tr } from "../../lib/i18n";
import {
  buildClaudeCodeBridgeSnippets,
  buildExternalToolLaunchSnippets,
  maskServerLogLine,
  withSyncedModelPath,
} from "../../lib/settingsUtils";
import { tauriApi } from "../../lib/tauri";
import { useChatStore } from "../../store/chatStore";
import type { ServerLaunchConfig, SpeculativeMode } from "../../types/llm";
import { ToggleSwitch } from "../ToggleSwitch";
import { SegmentedControl } from "../ui/SegmentedControl";
import { SelectMenu } from "../ui/SelectMenu";
import {
  DEFAULT_SERVER_CONFIG,
  Disclosure,
  GroupSheet,
  HAIRLINE_STYLE as hairline,
  INPUT_CLS as inputCls,
  INPUT_STYLE as inputStyle,
  SECONDARY_BTN_CLS as secondaryBtnCls,
  type SettingsTabProps,
} from "./shared";

export function LocalServerSection({
  onSavedPulse,
  defaultAdvancedOpen = false,
}: SettingsTabProps & {
  /** 「詳細設定」を最初から開いておく（テストや、詳細設定へ直接案内するとき用） */
  defaultAdvancedOpen?: boolean;
}) {
  const config = useChatStore((s) => s.config);
  const serverStatus = useChatStore((s) => s.serverStatus);
  const threeTierPreset = useChatStore((s) => s.threeTierPreset);
  const updateUiPreferences = useChatStore((s) => s.updateUiPreferences);
  const refreshServerStatus = useChatStore((s) => s.refreshServerStatus);
  const updateServerConfig = useChatStore((s) => s.updateServerConfig);
  const startLocalServer = useChatStore((s) => s.startLocalServer);
  const stopLocalServer = useChatStore((s) => s.stopLocalServer);
  const setApiUrl = useChatStore((s) => s.setApiUrl);
  const applyThreeTierPresetAndStart = useChatStore(
    (s) => s.applyThreeTierPresetAndStart,
  );
  const clearServerLogs = useChatStore((s) => s.clearServerLogs);
  const showToast = useChatStore((s) => s.showToast);

  const [serverDraft, setServerDraft] = useState<ServerLaunchConfig>(
    config?.server ?? DEFAULT_SERVER_CONFIG,
  );
  const [portInput, setPortInput] = useState(
    String((config?.server ?? DEFAULT_SERVER_CONFIG).port),
  );
  const [ctxInput, setCtxInput] = useState(
    String((config?.server ?? DEFAULT_SERVER_CONFIG).ctxSize),
  );
  const [routerPortInput, setRouterPortInput] = useState(
    String((config?.server ?? DEFAULT_SERVER_CONFIG).routerPort ?? 1236),
  );
  const [serverBusy, setServerBusy] = useState(false);
  const [serverErr, setServerErr] = useState<string | null>(null);
  // 保存済みの設定が、動いているサーバーにまだ効いていないか（ポート・-c・モデルなど）
  const [restartPending, setRestartPending] = useState(false);
  const savedServerKey = JSON.stringify(config?.server ?? null);
  useEffect(() => {
    if (!serverStatus.running || serverStatus.mainExternal) {
      setRestartPending(false);
      return;
    }
    let cancelled = false;
    tauriApi
      .getServerRestartPending()
      .then((pending) => {
        if (!cancelled) setRestartPending(pending);
      })
      .catch(() => {
        // 判定できないときは表示しない（誤って再起動を促さない）
        if (!cancelled) setRestartPending(false);
      });
    return () => {
      cancelled = true;
    };
  }, [
    savedServerKey,
    serverStatus.running,
    serverStatus.mainExternal,
    serverStatus.pid,
    serverStatus.routerPid,
  ]);
  const [bridgeCopied, setBridgeCopied] = useState<string | null>(null);

  useEffect(() => {
    if (!config) return;
    setServerDraft(config.server);
    setPortInput(String(config.server.port));
    setCtxInput(String(config.server.ctxSize));
    setRouterPortInput(String(config.server.routerPort ?? 1236));
  }, [config]);

  useEffect(() => {
    void refreshServerStatus();
  }, [refreshServerStatus]);

  const maskServerLogs = config?.ui.maskServerLogs ?? false;
  const displayedLogs = useMemo(() => {
    const raw = serverStatus.logs ?? [];
    return maskServerLogs ? raw.map(maskServerLogLine) : raw;
  }, [serverStatus.logs, maskServerLogs]);

  if (!config) return null;
  const ui = config.ui;
  const lang = resolveLanguage(ui.language);

  const patchUi = async (patch: Partial<typeof ui>) => {
    if (await updateUiPreferences({ ...ui, ...patch })) onSavedPulse();
  };

  const handlePickServerFile = async (
    field:
      | "binaryPath"
      | "modelPath"
      | "mmprojPath"
      | "routerModelPath"
      | "specDraftModelPath",
    kind: "exe" | "gguf",
  ) => {
    try {
      const selected = await openDialog({
        multiple: false,
        filters:
          kind === "exe"
            ? [{ name: "Executable", extensions: ["exe"] }]
            : [{ name: "GGUF Model", extensions: ["gguf"] }],
      });
      if (typeof selected === "string" && selected) {
        const next =
          field === "modelPath"
            ? withSyncedModelPath(serverDraft, selected)
            : { ...serverDraft, [field]: selected };
        setServerDraft(next);
        void updateServerConfig(next).then((ok) => ok && onSavedPulse());
      }
    } catch (err) {
      setServerErr(err instanceof Error ? err.message : String(err));
    }
  };

  const handleServerStart = async () => {
    setServerBusy(true);
    setServerErr(null);
    try {
      await updateServerConfig(serverDraft);
      const st = await startLocalServer(serverDraft);
      if (st.url && st.url !== config.apiUrl) {
        await setApiUrl(st.url);
      }
      showToast(
        tr(lang, "ローカルサーバーを起動しました", "Local server started"),
      );
    } catch (err) {
      setServerErr(err instanceof Error ? err.message : String(err));
    } finally {
      setServerBusy(false);
    }
  };

  const handleServerRestart = async () => {
    setServerBusy(true);
    setServerErr(null);
    try {
      await stopLocalServer();
      const st = await startLocalServer(serverDraft);
      if (st.url && st.url !== config.apiUrl) {
        await setApiUrl(st.url);
      }
      showToast(
        tr(lang, "ローカルサーバーを再起動しました", "Local server restarted"),
      );
    } catch (err) {
      setServerErr(err instanceof Error ? err.message : String(err));
    } finally {
      setServerBusy(false);
    }
  };

  const handleServerStop = async () => {
    setServerBusy(true);
    setServerErr(null);
    try {
      await stopLocalServer();
      showToast(
        tr(lang, "ローカルサーバーを停止しました", "Local server stopped"),
        "info",
      );
    } catch (err) {
      setServerErr(err instanceof Error ? err.message : String(err));
    } finally {
      setServerBusy(false);
    }
  };

  return (
    <>
  <GroupSheet
    label={tr(
      lang,
      "ローカルサーバー (llama-server)",
      "Local server (llama-server)",
    )}
    action={
      <div className="flex items-center gap-1.5">
        {threeTierPreset && (
          <button
            type="button"
            onClick={() => {
              setServerErr(null);
              setServerBusy(true);
              void applyThreeTierPresetAndStart()
                .then((ok) => {
                  if (ok) onSavedPulse();
                })
                .catch((err) =>
                  setServerErr(
                    err instanceof Error ? err.message : String(err),
                  ),
                )
                .finally(() => setServerBusy(false));
            }}
            disabled={serverBusy}
            className={secondaryBtnCls}
            style={{ borderColor: "var(--border-subtle)" }}
          >
            {tr(lang, "3-Tier 自動構成", "Auto-configure 3-Tier")}
          </button>
        )}
        {serverStatus.running || serverStatus.phase === "starting" ? (
          <button
            type="button"
            onClick={() => void handleServerStop()}
            disabled={serverBusy}
            className="inline-flex items-center gap-1 rounded-md border border-[var(--danger-border)] px-2.5 py-1 text-xs font-medium text-[var(--danger)] hover:bg-[var(--danger-soft)]"
          >
            <Square className="h-3 w-3 fill-current" />
            {tr(lang, "停止", "Stop")}
          </button>
        ) : (
          <button
            type="button"
            onClick={() => void handleServerStart()}
            disabled={serverBusy}
            className="inline-flex items-center gap-1 rounded-md px-2.5 py-1 text-xs font-medium"
            style={{
              backgroundColor: "var(--accent)",
              color: "var(--accent-fg)",
            }}
          >
            <Play className="h-3 w-3 fill-current" />
            {tr(lang, "起動", "Start")}
          </button>
        )}
      </div>
    }
  >
    <div className="flex flex-wrap items-center justify-between gap-2 px-4 py-2.5 text-xs">
      <div className="flex flex-wrap items-center gap-3">
        <span className="flex items-center gap-2">
          <span
            className={`h-2 w-2 rounded-full ${
              serverStatus.phase === "starting"
                ? "bg-[var(--warning)]"
                : serverStatus.running
                  ? "bg-[var(--success)]"
                  : "bg-zinc-500"
            }`}
          />
          {tr(lang, "主力", "Main")}:{" "}
          {serverStatus.phase === "starting"
            ? tr(lang, "起動中…", "Starting…")
            : serverStatus.running
              ? serverStatus.mainExternal
                ? tr(lang, "外部稼働中", "External")
                : `${tr(lang, "稼働中", "Running")} · PID ${serverStatus.pid ?? "?"}`
              : tr(lang, "停止中", "Stopped")}
        </span>
        {(serverDraft.launchRouter || serverStatus.routerRunning) && (
          <span
            className="flex items-center gap-1.5 text-[11px]"
            style={{ color: "var(--text-secondary)" }}
          >
            <span
              className={`h-1.5 w-1.5 rounded-full ${
                serverStatus.routerRunning
                  ? "bg-[var(--success)]"
                  : "bg-zinc-500"
              }`}
            />
            126M:{" "}
            {serverStatus.routerRunning
              ? serverStatus.routerExternal
                ? tr(lang, "外部", "External")
                : `PID ${serverStatus.routerPid ?? "?"}`
              : tr(lang, "停止", "Stopped")}
          </span>
        )}
      </div>
      <span
        className="font-mono text-[11px]"
        style={{ color: "var(--text-secondary)" }}
      >
        {serverStatus.url ??
          `http://${serverDraft.host}:${serverDraft.port}`}
      </span>
    </div>

    {restartPending && (
      <div
        role="status"
        className="flex flex-wrap items-center justify-between gap-2 px-4 py-2 text-[11px]"
        style={{ ...hairline, backgroundColor: "var(--bg-muted)" }}
      >
        <span className="text-[var(--warning)]">
          {tr(
            lang,
            "変更はまだ反映されていません。サーバーを再起動すると反映されます",
            "Changes aren't applied yet. Restart the server to apply them",
          )}
        </span>
        <button
          type="button"
          disabled={serverBusy}
          onClick={() => void handleServerRestart()}
          className="rounded-md border px-2.5 py-1 text-[11px] font-medium transition-colors duration-100 hover:bg-black/[0.04] disabled:opacity-50 dark:hover:bg-white/[0.06]"
          style={{ borderColor: "var(--border-strong)" }}
        >
          {serverBusy
            ? tr(lang, "再起動中…", "Restarting…")
            : tr(lang, "再起動", "Restart")}
        </button>
      </div>
    )}

    {/* 自動起動・自動終了ライフサイクル設定 */}
    <div
      className="flex items-center justify-between gap-4 px-4 py-3"
      style={hairline}
    >
      <div>
        <p className="text-xs font-medium">
          {tr(lang, "アプリ起動時に自動起動", "Auto-start on launch")}
        </p>
        <p
          className="mt-0.5 text-[11px]"
          style={{ color: "var(--text-secondary)" }}
        >
          {tr(
            lang,
            ".exe を開くだけでローカルサーバーをバックグラウンド起動します",
            "Launch local llama-server automatically in the background when opening the app",
          )}
        </p>
      </div>
      <ToggleSwitch
        checked={Boolean(serverDraft.autoStart)}
        onChange={(v) => {
          const next = { ...serverDraft, autoStart: v };
          setServerDraft(next);
          void updateServerConfig(next).then((ok) => ok && onSavedPulse());
        }}
        ariaLabel={tr(lang, "アプリ起動時に自動起動", "Auto-start on launch")}
      />
    </div>
    <div
      className="flex items-center justify-between gap-4 px-4 py-3"
      style={hairline}
    >
      <div>
        <p className="text-xs font-medium">
          {tr(
            lang,
            "アプリ終了時に VRAM を自動解放",
            "Release VRAM automatically on exit",
          )}
        </p>
        <p
          className="mt-0.5 text-[11px]"
          style={{ color: "var(--text-secondary)" }}
        >
          {tr(
            lang,
            "このアプリから起動したサーバーのみ終了時に自動停止します",
            "Stops managed child llama-server processes on app close (external servers are untouched)",
          )}
        </p>
      </div>
      <ToggleSwitch
        checked={serverDraft.autoStopOnExit !== false}
        onChange={(v) => {
          const next = { ...serverDraft, autoStopOnExit: v };
          setServerDraft(next);
          void updateServerConfig(next).then((ok) => ok && onSavedPulse());
        }}
        ariaLabel={tr(
          lang,
          "アプリ終了時にVRAMを自動解放",
          "Release VRAM on exit",
        )}
      />
    </div>

    <div className="space-y-3 p-4" style={hairline}>
      <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
        <div>
          <label className="mb-1 block text-[11px] font-medium">
            {tr(lang, "llama-server パス", "llama-server binary path")}
          </label>
          <div className="flex gap-1.5">
            <input
              type="text"
              value={serverDraft.binaryPath}
              onChange={(e) =>
                setServerDraft((s) => ({
                  ...s,
                  binaryPath: e.target.value,
                }))
              }
              onBlur={() => {
                void updateServerConfig(serverDraft).then((ok) => ok && onSavedPulse());
              }}
              placeholder="llama-server.exe"
              className={`${inputCls} flex-1 font-mono`}
              style={inputStyle}
            />
            <button
              type="button"
              onClick={() =>
                void handlePickServerFile("binaryPath", "exe")
              }
              className={secondaryBtnCls}
              style={{ borderColor: "var(--border-subtle)" }}
              aria-label={tr(
                lang,
                "llama-server を選択",
                "Browse llama-server binary",
              )}
            >
              <FolderOpen className="h-3.5 w-3.5" />
            </button>
          </div>
        </div>
        <div>
          <label className="mb-1 block text-[11px] font-medium">
            {tr(lang, "主力 GGUF モデルパス", "Main GGUF model path")}
          </label>
          <div className="flex gap-1.5">
            <input
              type="text"
              value={serverDraft.modelPath}
              onChange={(e) =>
                setServerDraft((s) => ({
                  ...s,
                  modelPath: e.target.value,
                }))
              }
              onBlur={() => {
                const next =
                  serverDraft.modelPath.trim() !==
                  (config.server.modelPath ?? "").trim()
                    ? withSyncedModelPath(
                        { ...serverDraft, modelPath: config.server.modelPath },
                        serverDraft.modelPath,
                      )
                    : serverDraft;
                setServerDraft(next);
                void updateServerConfig(next).then((ok) => ok && onSavedPulse());
              }}
              placeholder="model.gguf"
              className={`${inputCls} flex-1 font-mono`}
              style={inputStyle}
            />
            <button
              type="button"
              onClick={() =>
                void handlePickServerFile("modelPath", "gguf")
              }
              className={secondaryBtnCls}
              style={{ borderColor: "var(--border-subtle)" }}
              aria-label={tr(
                lang,
                "主力 GGUF を選択",
                "Browse main GGUF model",
              )}
            >
              <FolderOpen className="h-3.5 w-3.5" />
            </button>
          </div>
        </div>
      </div>
      {/* アイドル時 VRAM 自動解放 (--sleep-idle-seconds) */}
      <div
        className="flex items-center justify-between gap-4 border-t pt-3"
        style={hairline}
      >
        <div>
          <p className="text-xs font-medium">
            {tr(
              lang,
              "アイドル時 VRAM 自動解放 (--sleep-idle-seconds)",
              "Idle VRAM auto-unload (--sleep-idle-seconds)",
            )}
          </p>
          <p
            className="mt-0.5 text-[11px]"
            style={{ color: "var(--text-secondary)" }}
          >
            {tr(
              lang,
              "一定時間操作がないとモデルの VRAM を自動解放し、次の送信で自動復帰します（Ollama keep_alive 相当）",
              "Frees GPU VRAM after a period of inactivity and reloads the model on your next message",
            )}
          </p>
        </div>
        <div className="w-36 shrink-0">
          <SelectMenu
            value={String(serverDraft.sleepIdleSeconds ?? 0)}
            onChange={(val) => {
              const sec = Math.max(0, Math.min(86400, Number(val) || 0));
              const next = { ...serverDraft, sleepIdleSeconds: sec };
              setServerDraft(next);
              void updateServerConfig(next).then((ok) => ok && onSavedPulse());
            }}
            className="w-full font-mono"
            options={[
              { value: "0", label: tr(lang, "オフ（常時保持）", "Off (always loaded)") },
              { value: "300", label: tr(lang, "5 分", "5 min") },
              { value: "900", label: tr(lang, "15 分", "15 min") },
              { value: "1800", label: tr(lang, "30 分", "30 min") },
            ]}
            ariaLabel={tr(
              lang,
              "アイドル時 VRAM 自動解放",
              "Idle VRAM auto-unload timeout",
            )}
          />
        </div>
      </div>

      {/* Vision (mmproj) */}
      <div
        className="space-y-2.5 border-t pt-3"
        style={hairline}
      >
        <div className="flex items-center justify-between gap-4">
          <div>
            <p className="text-xs font-medium">
              {tr(lang, "Vision (mmproj) をロード", "Load Vision (mmproj)")}
            </p>
            <p
              className="mt-0.5 text-[11px]"
              style={{ color: "var(--text-secondary)" }}
            >
              {tr(
                lang,
                "画像入力対応モデル向けに mmproj GGUF を追加します",
                "Attach a multimodal mmproj GGUF for image inputs",
              )}
            </p>
          </div>
          <ToggleSwitch
            checked={Boolean(serverDraft.withVision)}
            onChange={(v) => {
              const next = { ...serverDraft, withVision: v };
              setServerDraft(next);
              void updateServerConfig(next).then((ok) => ok && onSavedPulse());
            }}
            ariaLabel={tr(lang, "Vision mmproj をロード", "Load Vision mmproj")}
          />
        </div>
        {serverDraft.withVision && (
          <div className="flex gap-1.5">
            <input
              type="text"
              value={serverDraft.mmprojPath ?? ""}
              onChange={(e) =>
                setServerDraft((s) => ({
                  ...s,
                  mmprojPath: e.target.value,
                }))
              }
              onBlur={() => {
                void updateServerConfig(serverDraft).then((ok) => ok && onSavedPulse());
              }}
              placeholder="mmproj-*.gguf"
              className={`${inputCls} flex-1 font-mono`}
              style={inputStyle}
            />
            <button
              type="button"
              onClick={() =>
                void handlePickServerFile("mmprojPath", "gguf")
              }
              className={secondaryBtnCls}
              style={{ borderColor: "var(--border-subtle)" }}
              aria-label={tr(
                lang,
                "mmproj GGUF を選択",
                "Browse mmproj GGUF",
              )}
            >
              <FolderOpen className="h-3.5 w-3.5" />
            </button>
          </div>
        )}
      </div>

      {/* 126M ルーター同時起動 */}
      <div
        className="space-y-2.5 border-t pt-3"
        style={hairline}
      >
        <div className="flex items-center justify-between gap-4">
          <div>
            <p className="text-xs font-medium">
              {tr(
                lang,
                "自動振り分け用モデル（126M）も起動",
                "Also start the routing model (126M)",
              )}
            </p>
            <p
              className="mt-0.5 text-[11px]"
              style={{ color: "var(--text-secondary)" }}
            >
              {tr(
                lang,
                "自動振り分け（Auto-Router）用の小さなモデルを、メインと一緒に起動・停止します",
                "Starts and stops the small Auto-Router model together with the main model",
              )}
            </p>
          </div>
          <ToggleSwitch
            checked={Boolean(serverDraft.launchRouter)}
            onChange={(v) => {
              const next = { ...serverDraft, launchRouter: v };
              setServerDraft(next);
              void updateServerConfig(next).then((ok) => ok && onSavedPulse());
            }}
            ariaLabel={tr(
              lang,
              "自動振り分け用モデル（126M）も起動",
              "Also start the routing model (126M)",
            )}
          />
        </div>
        {serverDraft.launchRouter && (
          <div className="space-y-2.5">
            <div>
              <label className="mb-1 block text-[11px] font-medium">
                {tr(lang, "ルーター GGUF パス", "Router GGUF path")}
              </label>
              <div className="flex gap-1.5">
                <input
                  type="text"
                  value={serverDraft.routerModelPath ?? ""}
                  onChange={(e) =>
                    setServerDraft((s) => ({
                      ...s,
                      routerModelPath: e.target.value,
                    }))
                  }
                  onBlur={() => {
                    void updateServerConfig(serverDraft).then((ok) => ok && onSavedPulse());
                  }}
                  placeholder="Noahs-Ark-Router-126M-F16.gguf"
                  className={`${inputCls} flex-1 font-mono`}
                  style={inputStyle}
                />
                <button
                  type="button"
                  onClick={() =>
                    void handlePickServerFile(
                      "routerModelPath",
                      "gguf",
                    )
                  }
                  className={secondaryBtnCls}
                  style={{ borderColor: "var(--border-subtle)" }}
                  aria-label={tr(
                    lang,
                    "ルーター GGUF を選択",
                    "Browse router GGUF",
                  )}
                >
                  <FolderOpen className="h-3.5 w-3.5" />
                </button>
              </div>
            </div>
            <div className="grid grid-cols-2 gap-3">
              <div>
                <label className="mb-1 block text-[11px] font-medium">
                  {tr(lang, "ルーター Port", "Router port")}
                </label>
                <input
                  type="number"
                  min={1}
                  max={65535}
                  value={routerPortInput}
                  onChange={(e) => {
                    const raw = e.target.value;
                    setRouterPortInput(raw);
                    const parsed = Number.parseInt(raw, 10);
                    if (Number.isFinite(parsed) && parsed >= 1 && parsed <= 65535) {
                      setServerDraft((s) => ({ ...s, routerPort: parsed }));
                    }
                  }}
                  onBlur={() => {
                    const parsed = Number.parseInt(routerPortInput.trim(), 10);
                    const valid =
                      Number.isFinite(parsed) && parsed >= 1 && parsed <= 65535
                        ? parsed
                        : serverDraft.routerPort || 1236;
                    const next = { ...serverDraft, routerPort: valid };
                    setRouterPortInput(String(valid));
                    setServerDraft(next);
                    void updateServerConfig(next).then((ok) => ok && onSavedPulse());
                  }}
                  className={`${inputCls} font-mono`}
                  style={inputStyle}
                />
              </div>
              <div>
                <label className="mb-1 block text-[11px] font-medium">
                  {tr(lang, "ルーター Alias", "Router alias")}
                </label>
                <input
                  type="text"
                  value={serverDraft.routerAlias ?? "noahs-ark-router-126m"}
                  onChange={(e) =>
                    setServerDraft((s) => ({
                      ...s,
                      routerAlias: e.target.value,
                    }))
                  }
                  onBlur={() => {
                    void updateServerConfig(serverDraft).then((ok) => ok && onSavedPulse());
                  }}
                  className={`${inputCls} font-mono`}
                  style={inputStyle}
                />
              </div>
            </div>
            <div className="flex items-center justify-between gap-4 pt-1">
              <div>
                <p className="text-xs font-medium">
                  {tr(
                    lang,
                    "ルーターを CPU 専用で実行（VRAM 0 MiB）",
                    "Run Router on CPU only (0 MiB VRAM)",
                  )}
                </p>
                <p
                  className="mt-0.5 text-[11px]"
                  style={{ color: "var(--text-secondary)" }}
                >
                  {tr(
                    lang,
                    "Vision 併用時や VRAM を温存したい場合に有効にします",
                    "Enable when pairing Vision or preserving maximum GPU VRAM",
                  )}
                </p>
              </div>
              <ToggleSwitch
                checked={Boolean(serverDraft.routerCpuOnly)}
                onChange={(v) => {
                  const next = { ...serverDraft, routerCpuOnly: v };
                  setServerDraft(next);
                  void updateServerConfig(next).then((ok) => ok && onSavedPulse());
                }}
                ariaLabel={tr(
                  lang,
                  "ルーターをCPU専用で実行",
                  "Run router on CPU only",
                )}
              />
            </div>
          </div>
        )}
      </div>

      <div className="border-t pt-3" style={hairline}>
        <Disclosure
          defaultOpen={defaultAdvancedOpen}
          summary={tr(lang, "詳細設定", "Advanced")}
          hint={tr(
            lang,
            "ポート・コンテキスト長・KV キャッシュ・投機デコード・ルーターモード",
            "Port, context length, KV cache, speculative decoding, router mode",
          )}
        >
          <div className="grid grid-cols-2 gap-3 sm:grid-cols-4">
            <div>
              <label className="mb-1 block text-[11px] font-medium">
                {tr(lang, "ポート", "Port")}
              </label>
              <input
                type="number"
                min={1}
                max={65535}
                value={portInput}
                onChange={(e) => {
                  const raw = e.target.value;
                  setPortInput(raw);
                  const parsed = Number.parseInt(raw, 10);
                  if (Number.isFinite(parsed) && parsed >= 1 && parsed <= 65535) {
                    setServerDraft((s) => ({ ...s, port: parsed }));
                  }
                }}
                onBlur={() => {
                  const parsed = Number.parseInt(portInput.trim(), 10);
                  const valid =
                    Number.isFinite(parsed) && parsed >= 1 && parsed <= 65535
                      ? parsed
                      : serverDraft.port || 1235;
                  const next = { ...serverDraft, port: valid };
                  setPortInput(String(valid));
                  setServerDraft(next);
                  void updateServerConfig(next).then((ok) => ok && onSavedPulse());
                }}
                className={`${inputCls} font-mono`}
                style={inputStyle}
              />
            </div>
            <div>
              <label className="mb-1 block text-[11px] font-medium">
                {tr(lang, "コンテキスト長 (-c)", "Context length (-c)")}
              </label>
              <input
                type="number"
                min={256}
                step={1024}
                value={ctxInput}
                onChange={(e) => {
                  const raw = e.target.value;
                  setCtxInput(raw);
                  const parsed = Number.parseInt(raw, 10);
                  if (Number.isFinite(parsed) && parsed >= 256 && parsed <= 2097152) {
                    setServerDraft((s) => ({ ...s, ctxSize: parsed }));
                  }
                }}
                onBlur={() => {
                  const parsed = Number.parseInt(ctxInput.trim(), 10);
                  const valid =
                    Number.isFinite(parsed) && parsed >= 256
                      ? Math.min(2097152, parsed)
                      : serverDraft.ctxSize || 32768;
                  const next = { ...serverDraft, ctxSize: valid };
                  setCtxInput(String(valid));
                  setServerDraft(next);
                  void updateServerConfig(next).then((ok) => ok && onSavedPulse());
                }}
                className={`${inputCls} font-mono`}
                style={inputStyle}
              />
              <div className="mt-1.5">
                <SegmentedControl
                  size="sm"
                  mono
                  value={serverDraft.ctxSize}
                  ariaLabel={tr(lang, "コンテキスト長のプリセット", "Context length presets")}
                  onChange={(value) => {
                    const next = { ...serverDraft, ctxSize: value };
                    setCtxInput(String(value));
                    setServerDraft(next);
                    void updateServerConfig(next).then((ok) => ok && onSavedPulse());
                  }}
                  options={[
                    { label: "32K", value: 32768 },
                    { label: "64K", value: 65536 },
                    { label: "128K", value: 131072 },
                    { label: "256K", value: 262144 },
                  ]}
                />
              </div>
            </div>
            <div>
              <label className="mb-1 block text-[11px] font-medium">
                {tr(lang, "KV キャッシュ", "KV cache")}
              </label>
              <SelectMenu
                value={serverDraft.kvCacheType}
                onChange={(val) => {
                  const next = {
                    ...serverDraft,
                    kvCacheType: val,
                  };
                  setServerDraft(next);
                  void updateServerConfig(next).then((ok) => ok && onSavedPulse());
                }}
                className="w-full font-mono"
                options={[
                  { value: "f16", label: "f16" },
                  { value: "q8_0", label: "q8_0" },
                  { value: "q4_0", label: "q4_0" },
                ]}
                ariaLabel="KV cache quantization"
              />
            </div>
            <div>
              <label className="mb-1 block text-[11px] font-medium">
                {tr(lang, "モデル Alias", "Model alias")}
              </label>
              <input
                type="text"
                value={serverDraft.modelAlias ?? ""}
                onChange={(e) =>
                  setServerDraft((s) => ({
                    ...s,
                    modelAlias: e.target.value,
                  }))
                }
                onBlur={() => {
                  void updateServerConfig(serverDraft).then((ok) => ok && onSavedPulse());
                }}
                placeholder="noahs-ark-9b"
                className={`${inputCls} font-mono`}
                style={inputStyle}
              />
            </div>
          </div>

          <div
            className="flex items-center justify-between gap-4 border-t pt-3"
            style={hairline}
          >
            <div>
              <p className="text-xs font-medium">Flash attention (-fa)</p>
              <p
                className="mt-0.5 text-[11px]"
                style={{ color: "var(--text-secondary)" }}
              >
                {tr(
                  lang,
                  "対応 GPU で長い文脈の処理を速くし、VRAM も節約します（再起動で反映）",
                  "Speeds up long contexts and saves VRAM on supported GPUs (applies on restart)",
                )}
              </p>
            </div>
            <ToggleSwitch
              checked={serverDraft.flashAttn}
              onChange={(v) => {
                const next = { ...serverDraft, flashAttn: v };
                setServerDraft(next);
                void updateServerConfig(next).then((ok) => ok && onSavedPulse());
              }}
              ariaLabel="Flash attention"
            />
          </div>

          {/* 生成高速化（投機デコード --spec-type / -md ＋ --cache-reuse） */}
          <div
            className="space-y-3 border-t pt-3"
            style={hairline}
          >
            <div className="flex flex-wrap items-start justify-between gap-3">
              <div className="min-w-0 flex-1">
                <p className="text-xs font-medium">
                  {tr(
                    lang,
                    "生成高速化・投機デコード (--spec-type / -md)",
                    "Speculative decoding (--spec-type / -md)",
                  )}
                </p>
                <p
                  className="mt-0.5 text-[11px]"
                  style={{ color: "var(--text-secondary)" }}
                >
                  {tr(
                    lang,
                    "N-gram は VRAM +0 MiB でコード編集・要約を高速化します。DFlash / ドラフト (-md) は対応 GGUF と併用して通常生成も加速します（再起動で反映）",
                    "N-gram speeds up code editing and summaries with +0 MiB VRAM. DFlash / Draft (-md) accelerates general generation using a compatible draft GGUF (restart to apply)",
                  )}
                </p>
              </div>
              <div className="w-60 shrink-0">
                <SelectMenu
                  value={serverDraft.specMode || "off"}
                  onChange={(val) => {
                    const mode = val as SpeculativeMode;
                    const next = { ...serverDraft, specMode: mode };
                    setServerDraft(next);
                    void updateServerConfig(next).then((ok) => ok && onSavedPulse());
                  }}
                  className="w-full"
                  options={[
                    {
                      value: "off",
                      label: tr(lang, "オフ（標準）", "Off (standard)"),
                    },
                    {
                      value: "ngram",
                      label: tr(
                        lang,
                        "N-gram 高速編集 (+0 MiB VRAM)",
                        "N-gram fast edit (+0 MiB VRAM)",
                      ),
                    },
                    {
                      value: "dflash",
                      label: tr(
                        lang,
                        "DFlash ドラフト (-md · Block Diffusion)",
                        "DFlash draft (-md · block diffusion)",
                      ),
                    },
                    {
                      value: "dflash_ngram",
                      label: tr(
                        lang,
                        "DFlash + N-gram 併用 (-md)",
                        "DFlash + N-gram stacked (-md)",
                      ),
                    },
                    {
                      value: "draft",
                      label: tr(
                        lang,
                        "標準ドラフト (-md · draft-simple)",
                        "Standard draft (-md · draft-simple)",
                      ),
                    },
                  ]}
                  ariaLabel={tr(
                    lang,
                    "投機デコード方式",
                    "Speculative decoding mode",
                  )}
                />
              </div>
            </div>

            {(serverDraft.specMode === "dflash" ||
              serverDraft.specMode === "dflash_ngram" ||
              serverDraft.specMode === "draft") && (
              <div className="space-y-2 rounded-xl border p-2.5" style={hairline}>
                {serverDraft.routerMode && (
                  <p
                    className="text-[11px]"
                    style={{ color: "var(--warning, #f59e0b)" }}
                  >
                    {tr(
                      lang,
                      "公式ルーターモード (--models-dir) 有効時は単一モデル用 -md が無効になります（N-gram モードのみ利用可能）",
                      "Single-model -md draft is disabled while Official Router Mode (--models-dir) is active (use N-gram mode instead)",
                    )}
                  </p>
                )}
                <div className="grid grid-cols-1 gap-2 sm:grid-cols-[1fr_11rem]">
                  <div>
                    <label className="mb-1 block text-[11px] font-medium">
                      {tr(
                        lang,
                        "ドラフトモデル GGUF (-md)",
                        "Draft model GGUF (-md)",
                      )}
                    </label>
                    <div className="flex gap-1.5">
                      <input
                        type="text"
                        value={serverDraft.specDraftModelPath ?? ""}
                        onChange={(e) =>
                          setServerDraft((s) => ({
                            ...s,
                            specDraftModelPath: e.target.value,
                          }))
                        }
                        onBlur={() => {
                          void updateServerConfig(serverDraft).then((ok) => ok && onSavedPulse());
                        }}
                        placeholder={
                          serverDraft.specMode === "draft"
                            ? "draft-model.gguf"
                            : "Qwen3.5-9B-DFlash.gguf"
                        }
                        className={`${inputCls} flex-1 font-mono`}
                        style={inputStyle}
                      />
                      <button
                        type="button"
                        onClick={() =>
                          void handlePickServerFile("specDraftModelPath", "gguf")
                        }
                        className={secondaryBtnCls}
                        style={{ borderColor: "var(--border-subtle)" }}
                        aria-label={tr(
                          lang,
                          "ドラフトモデル GGUF を選択",
                          "Browse draft model GGUF",
                        )}
                      >
                        <FolderOpen className="h-3.5 w-3.5" />
                      </button>
                    </div>
                  </div>
                  <div>
                    <label className="mb-1 block text-[11px] font-medium">
                      {tr(
                        lang,
                        "最大ドラフト長 (--spec-draft-n-max)",
                        "Max draft (--spec-draft-n-max)",
                      )}
                    </label>
                    <SelectMenu
                      value={String(serverDraft.specDraftNMax ?? 0)}
                      onChange={(val) => {
                        const nMax = Math.max(0, Math.min(32, Number(val) || 0));
                        const next = { ...serverDraft, specDraftNMax: nMax };
                        setServerDraft(next);
                        void updateServerConfig(next).then((ok) => ok && onSavedPulse());
                      }}
                      className="w-full font-mono"
                      options={[
                        {
                          value: "0",
                          label: tr(
                            lang,
                            "自動 (DFlash: 8)",
                            "Auto (DFlash: 8)",
                          ),
                        },
                        { value: "4", label: "4" },
                        { value: "8", label: "8" },
                        { value: "12", label: "12" },
                        { value: "15", label: "15" },
                      ]}
                      ariaLabel={tr(
                        lang,
                        "最大ドラフトトークン数",
                        "Maximum draft tokens",
                      )}
                    />
                  </div>
                </div>
                <p
                  className="text-[11px]"
                  style={{ color: "var(--text-secondary)" }}
                >
                  {tr(
                    lang,
                    "DFlash / ドラフトは追加 VRAM を使用します。11–12 GB GPU では Q4_K_M / IQ4_XS と 32K 以下のコンテキストを推奨します",
                    "Draft models require extra VRAM. On 11-12 GB GPUs, Q4_K_M / IQ4_XS with <=32K context is recommended",
                  )}
                </p>
              </div>
            )}

            <div className="flex items-center justify-between gap-4 pt-1">
              <div>
                <p className="text-xs font-medium">
                  {tr(
                    lang,
                    "KV キャッシュシフト再利用 (--cache-reuse)",
                    "KV cache shift reuse (--cache-reuse)",
                  )}
                </p>
                <p
                  className="mt-0.5 text-[11px]"
                  style={{ color: "var(--text-secondary)" }}
                >
                  {tr(
                    lang,
                    "システムプロンプト変更や履歴圧縮後の再評価を短縮します（標準 Transformer 向け。Qwen3.5 等のハイブリッド構造では自動無効化）",
                    "Reuses shifted KV chunks after prompt edits (standard Transformer models only; turned off automatically for hybrid models like Qwen3.5)",
                  )}
                </p>
              </div>
              <div className="w-36 shrink-0">
                <SelectMenu
                  value={String(serverDraft.cacheReuse ?? 0)}
                  onChange={(val) => {
                    const chunk = Math.max(0, Math.min(65536, Number(val) || 0));
                    const next = { ...serverDraft, cacheReuse: chunk };
                    setServerDraft(next);
                    void updateServerConfig(next).then((ok) => ok && onSavedPulse());
                  }}
                  className="w-full font-mono"
                  options={[
                    { value: "0", label: tr(lang, "オフ", "Off") },
                    { value: "256", label: tr(lang, "256 tok（推奨）", "256 tok (recommended)") },
                    { value: "512", label: "512 tok" },
                    { value: "1024", label: "1024 tok" },
                  ]}
                  ariaLabel={tr(
                    lang,
                    "KV キャッシュ再利用チャンク長",
                    "KV cache reuse chunk size",
                  )}
                />
              </div>
            </div>
          </div>

          {/* llama-server 公式ルーターモード (--models-dir) */}
          <div
            className="space-y-2.5 border-t pt-3"
            style={hairline}
          >
            <div className="flex items-center justify-between gap-4">
              <div>
                <p className="text-xs font-medium">
                  {tr(
                    lang,
                    "llama-server 公式ルーターモード（--models-dir 自動切替）",
                    "llama-server official router mode (--models-dir auto-switching)",
                  )}
                </p>
                <p
                  className="mt-0.5 text-[11px]"
                  style={{ color: "var(--text-secondary)" }}
                >
                  {tr(
                    lang,
                    "フォルダ内の複数 GGUF を単一 GPU のまま LRU で自動ロード・アンロードします",
                    "On-demand LRU multi-GGUF switching on a single GPU without external proxies",
                  )}
                </p>
              </div>
              <ToggleSwitch
                checked={Boolean(serverDraft.routerMode)}
                onChange={(v) => {
                  const next = { ...serverDraft, routerMode: v };
                  setServerDraft(next);
                  void updateServerConfig(next).then((ok) => ok && onSavedPulse());
                }}
                ariaLabel={tr(
                  lang,
                  "公式ルーターモード",
                  "Official router mode",
                )}
              />
            </div>
            {serverDraft.routerMode && (
              <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-3">
                <div className="sm:col-span-2">
                  <label className="mb-1 block text-[11px] font-medium">
                    {tr(lang, "モデルフォルダ (--models-dir)", "Models folder (--models-dir)")}
                  </label>
                  <input
                    type="text"
                    value={serverDraft.modelsDir ?? ""}
                    onChange={(e) =>
                      setServerDraft((s) => ({ ...s, modelsDir: e.target.value }))
                    }
                    onBlur={() => {
                      void updateServerConfig(serverDraft).then((ok) => ok && onSavedPulse());
                    }}
                    placeholder="C:\models"
                    className={`${inputCls} font-mono`}
                    style={inputStyle}
                  />
                </div>
                <div>
                  <label className="mb-1 block text-[11px] font-medium">
                    {tr(lang, "同時ロード上限 (--models-max)", "Max loaded (--models-max)")}
                  </label>
                  <input
                    type="number"
                    min={1}
                    max={16}
                    value={serverDraft.modelsMax ?? 1}
                    onChange={(e) => {
                      const val = Math.max(1, Math.min(16, Number(e.target.value) || 1));
                      const next = { ...serverDraft, modelsMax: val };
                      setServerDraft(next);
                      void updateServerConfig(next).then((ok) => ok && onSavedPulse());
                    }}
                    className={`${inputCls} font-mono`}
                    style={inputStyle}
                  />
                </div>
              </div>
            )}
          </div>
        </Disclosure>
      </div>

      {(serverErr || serverStatus.lastError) && (
        <p className="text-xs text-[var(--danger)]">
          {serverErr ?? serverStatus.lastError}
        </p>
      )}
    </div>

    <div className="px-4 py-2.5" style={hairline}>
    <Disclosure
      summary={tr(lang, "サーバーログ", "Server logs")}
      hint={
        displayedLogs.length > 0
          ? tr(lang, `${displayedLogs.length} 行`, `${displayedLogs.length} lines`)
          : undefined
      }
    >
    <div className="flex items-center justify-between gap-4">
      <span className="text-xs">
        {tr(
          lang,
          "ログ内のリクエスト内容をマスク",
          "Mask request contents in server logs",
        )}
      </span>
      <div className="flex items-center gap-2.5">
        <ToggleSwitch
          checked={maskServerLogs}
          onChange={(v) => void patchUi({ maskServerLogs: v })}
          ariaLabel={tr(
            lang,
            "ログ内のリクエスト内容をマスク",
            "Mask request contents in server logs",
          )}
        />
        <button
          type="button"
          onClick={clearServerLogs}
          className={secondaryBtnCls}
          style={{ borderColor: "var(--border-subtle)" }}
        >
          {tr(lang, "クリア", "Clear")}
        </button>
      </div>
    </div>
    <div>
      <div
        className="h-52 overflow-y-auto rounded-lg border p-3 font-mono text-[11px] leading-relaxed"
        style={{
          backgroundColor: "var(--bg-app)",
          borderColor: "var(--border-subtle)",
          color: "var(--text-secondary)",
        }}
      >
        {displayedLogs.length === 0 ? (
          <div
            className="flex h-full items-center justify-center gap-1.5"
            style={{ color: "var(--text-muted)" }}
          >
            <Terminal className="h-3.5 w-3.5" />
            <span>
              {tr(lang, "ログ出力はありません", "No server logs yet")}
            </span>
          </div>
        ) : (
          displayedLogs.map((line, idx) => (
            <div key={idx} className="whitespace-pre-wrap break-all">
              {line}
            </div>
          ))
        )}
      </div>
    </div>
    </Disclosure>
    </div>
  </GroupSheet>

  {/* Claude Code / External Agent Bridge (llama-server native Anthropic /v1/messages) */}
  {(() => {
    const activeBridgeModel =
      (serverDraft.modelAlias ?? "").trim() ||
      config.defaultModel ||
      "noahs-ark-9b";
    const {
      baseUrl: bridgeBaseUrl,
      powershell: psSnippet,
      bash: shSnippet,
    } = buildClaudeCodeBridgeSnippets({
      serverUrl: serverStatus.url,
      host: serverDraft.host,
      port: serverDraft.port,
      model: activeBridgeModel,
    });
    const launchSnippets = buildExternalToolLaunchSnippets({
      serverUrl: serverStatus.url,
      host: serverDraft.host,
      port: serverDraft.port,
      model: activeBridgeModel,
    });
    const copySnippet = (kind: string, textToCopy: string) => {
      void navigator.clipboard
        ?.writeText(textToCopy)
        .then(() => {
          setBridgeCopied(kind);
          showToast(
            tr(
              lang,
              "外部ツール接続コマンドをコピーしました",
              "Copied external tool command",
            ),
          );
          setTimeout(() => setBridgeCopied(null), 1800);
        })
        .catch(() => {});
    };
    return (
      <GroupSheet
        label={tr(
          lang,
          "外部ツールから使う（Claude Code など）",
          "Use from other tools (Claude Code and more)",
        )}
      >
        <div className="p-4 text-xs">
        <Disclosure
          summary={tr(lang, "接続コマンドを表示", "Show connection commands")}
          hint={`${bridgeBaseUrl}/v1`}
        >
          <p
            className="text-[11px] leading-relaxed"
            style={{ color: "var(--text-secondary)" }}
          >
            {tr(
              lang,
              "llama-server は Anthropic Messages API (/v1/messages) に対応しているので、アプリが起動したローカルサーバーに Claude Code や Aider から接続できます。",
              "llama-server supports Anthropic's Messages API (/v1/messages), so Claude Code or Aider can connect to the local server this app started.",
            )}
          </p>
          <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
            <div
              className="rounded-md border p-2.5"
              style={{
                backgroundColor: "var(--bg-input)",
                borderColor: "var(--border-subtle)",
              }}
            >
              <div className="mb-1.5 flex items-center justify-between">
                <span className="font-mono text-[10.5px] font-medium">
                  PowerShell (Windows)
                </span>
                <button
                  type="button"
                  onClick={() => copySnippet("ps", psSnippet)}
                  className="inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-[10.5px] transition hover:bg-black/10 dark:hover:bg-white/10"
                  style={{ color: "var(--text-secondary)" }}
                >
                  {bridgeCopied === "ps" ? (
                    <Check className="h-3 w-3 text-[var(--success)]" />
                  ) : (
                    <Copy className="h-3 w-3" />
                  )}
                  {bridgeCopied === "ps"
                    ? tr(lang, "コピー済", "Copied")
                    : tr(lang, "コピー", "Copy")}
                </button>
              </div>
              <pre
                className="overflow-x-auto font-mono text-[10.5px] leading-relaxed"
                style={{ color: "var(--text-primary)" }}
              >
                {psSnippet}
              </pre>
            </div>
            <div
              className="rounded-md border p-2.5"
              style={{
                backgroundColor: "var(--bg-input)",
                borderColor: "var(--border-subtle)",
              }}
            >
              <div className="mb-1.5 flex items-center justify-between">
                <span className="font-mono text-[10.5px] font-medium">
                  Bash / Zsh
                </span>
                <button
                  type="button"
                  onClick={() => copySnippet("sh", shSnippet)}
                  className="inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-[10.5px] transition hover:bg-black/10 dark:hover:bg-white/10"
                  style={{ color: "var(--text-secondary)" }}
                >
                  {bridgeCopied === "sh" ? (
                    <Check className="h-3 w-3 text-[var(--success)]" />
                  ) : (
                    <Copy className="h-3 w-3" />
                  )}
                  {bridgeCopied === "sh"
                    ? tr(lang, "コピー済", "Copied")
                    : tr(lang, "コピー", "Copy")}
                </button>
              </div>
              <pre
                className="overflow-x-auto font-mono text-[10.5px] leading-relaxed"
                style={{ color: "var(--text-primary)" }}
              >
                {shSnippet}
              </pre>
            </div>
          </div>
          <div className="space-y-1.5 pt-1">
            <p className="text-[11px] font-medium">
              {tr(
                lang,
                "CLI 1 コマンド起動（noahs-ark-cli launch）",
                "One-command CLI launcher (noahs-ark-cli launch)",
              )}
            </p>
            <div className="grid grid-cols-1 gap-1.5 sm:grid-cols-2">
              {(
                [
                  { id: "launch-claude", label: "Claude Code", cmd: launchSnippets.claudeCli },
                  { id: "launch-opencode", label: "OpenCode", cmd: launchSnippets.opencodeCli },
                  { id: "launch-codex", label: "Codex CLI", cmd: launchSnippets.codexCli },
                  { id: "launch-cline", label: "Cline", cmd: launchSnippets.clineCli },
                ] as const
              ).map((item) => (
                <button
                  key={item.id}
                  type="button"
                  onClick={() => copySnippet(item.id, item.cmd)}
                  className="flex items-center justify-between gap-2 rounded-md border px-2.5 py-1.5 text-left font-mono text-[10.5px] transition hover:bg-black/5 dark:hover:bg-white/[0.05]"
                  style={{
                    backgroundColor: "var(--bg-input)",
                    borderColor: "var(--border-subtle)",
                  }}
                  title={item.cmd}
                >
                  <span className="truncate">
                    <span className="font-sans font-medium" style={{ color: "var(--text-primary)" }}>
                      {item.label}
                    </span>
                    <span className="ml-1.5" style={{ color: "var(--text-muted)" }}>
                      launch {item.id.replace("launch-", "")}
                    </span>
                  </span>
                  {bridgeCopied === item.id ? (
                    <Check className="h-3 w-3 shrink-0 text-[var(--success)]" />
                  ) : (
                    <Copy className="h-3 w-3 shrink-0" style={{ color: "var(--text-muted)" }} />
                  )}
                </button>
              ))}
            </div>
          </div>
          <p
            className="text-[10.5px]"
            style={{ color: "var(--text-muted)" }}
          >
            {tr(
              lang,
              "OpenAI 互換ツール向けベース URL: " +
                `${bridgeBaseUrl}/v1（アプリを閉じたあとも使うときは、上の「アプリ終了時に VRAM を自動解放」をオフにしてください）`,
              `OpenAI-compatible base URL: ${bridgeBaseUrl}/v1 (to keep using it after closing the app, turn off "Release VRAM automatically on exit" above).`,
            )}
          </p>
        </Disclosure>
        </div>
      </GroupSheet>
    );
  })()}
    </>
  );
}
