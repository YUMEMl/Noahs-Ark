import { Check, Download, RefreshCw, ShieldCheck } from "lucide-react";
import { useEffect, useState } from "react";
import { APP_VERSION, resolveLanguage, tr } from "../../lib/i18n";
import { tauriApi } from "../../lib/tauri";
import { useChatStore } from "../../store/chatStore";
import type {
  AccentMode,
  AppUpdateInfo,
  AppUpdateProgressEvent,
  FontSizeMode,
} from "../../types/llm";
import { ToggleSwitch } from "../ToggleSwitch";
import {
  ACCENT_OPTIONS,
  GroupSheet,
  HAIRLINE_STYLE as hairline,
  SECONDARY_BTN_CLS as secondaryBtnCls,
  THEME_OPTIONS,
  type SettingsTabProps,
} from "./shared";

function formatUpdateBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "";
  if (bytes >= 1024 * 1024) {
    return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  }
  return `${Math.round(bytes / 1024)} KB`;
}

function updatePhaseLabel(lang: "ja" | "en", phase: string): string {
  switch (phase) {
    case "checking":
      return tr(lang, "最新リリースを確認中...", "Checking latest release...");
    case "downloading":
      return tr(lang, "更新ファイルをダウンロード中...", "Downloading update...");
    case "verifying":
      return tr(lang, "SHA-256 ハッシュを検証中...", "Verifying SHA-256 checksum...");
    case "backing_up":
      return tr(
        lang,
        "設定と会話データを安全にバックアップ中...",
        "Backing up settings and database...",
      );
    case "installing":
      return tr(lang, "更新ファイルを展開中...", "Preparing update...");
    case "restarting":
      return tr(lang, "再起動して更新を適用しています...", "Restarting to apply update...");
    default:
      return tr(lang, "更新処理中...", "Updating...");
  }
}

export function GeneralTab({ onSavedPulse }: SettingsTabProps) {
  const config = useChatStore((s) => s.config);
  const updateUiPreferences = useChatStore((s) => s.updateUiPreferences);
  const setOfflineMode = useChatStore((s) => s.setOfflineMode);

  const [checkingUpdate, setCheckingUpdate] = useState(false);
  const [installingUpdate, setInstallingUpdate] = useState(false);
  const [updateInfo, setUpdateInfo] = useState<AppUpdateInfo | null>(null);
  const [updateProgress, setUpdateProgress] =
    useState<AppUpdateProgressEvent | null>(null);
  const [updateError, setUpdateError] = useState<string | null>(null);

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    tauriApi
      .onAppUpdateProgress((ev) => {
        if (!disposed) {
          setUpdateProgress(ev);
          if (ev.error) setUpdateError(ev.error);
        }
      })
      .then((fn) => {
        if (disposed) {
          fn();
        } else {
          unlisten = fn;
        }
      })
      .catch(() => undefined);
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  const ui = config?.ui;
  if (!config || !ui) return null;

  const lang = resolveLanguage(ui.language);
  const activeAccent: AccentMode =
    ui.accent === "indigo" || !ui.accent ? "blue" : ui.accent;

  const patchUi = async (patch: Partial<typeof ui>) => {
    await updateUiPreferences({ ...ui, languageConfigured: true, ...patch });
    onSavedPulse();
  };

  const handleCheckUpdate = async () => {
    setCheckingUpdate(true);
    setUpdateError(null);
    setUpdateProgress(null);
    try {
      const info = await tauriApi.checkAppUpdate();
      setUpdateInfo(info);
    } catch (err) {
      setUpdateError(err instanceof Error ? err.message : String(err));
    } finally {
      setCheckingUpdate(false);
    }
  };

  const handleInstallUpdate = async () => {
    setInstallingUpdate(true);
    setUpdateError(null);
    try {
      await tauriApi.installAppUpdate();
    } catch (err) {
      setUpdateError(err instanceof Error ? err.message : String(err));
      setInstallingUpdate(false);
    }
  };

  return (
  <>
    <GroupSheet label={tr(lang, "言語・動作", "Language & Behavior")}>
      <div className="flex items-center justify-between gap-4 px-4 py-3">
        <div>
          <p className="text-xs font-medium">
            {tr(lang, "表示言語", "Display Language")}
          </p>
          <p
            className="mt-0.5 text-[11px]"
            style={{ color: "var(--text-secondary)" }}
          >
            {tr(
              lang,
              "インターフェースの表示言語を切り替えます",
              "Switch the interface language (Japanese / English)",
            )}
          </p>
        </div>
        <div className="flex gap-1.5">
          {(
            [
              { id: "ja", label: "日本語" },
              { id: "en", label: "English" },
            ] as const
          ).map((opt) => {
            const active = lang === opt.id;
            return (
              <button
                key={opt.id}
                type="button"
                onClick={() => void patchUi({ language: opt.id })}
                className="rounded-md border px-3 py-1 text-xs transition-colors duration-100"
                style={{
                  backgroundColor: active
                    ? "var(--nav-active-bg)"
                    : "transparent",
                  borderColor: active
                    ? "var(--accent)"
                    : "var(--border-subtle)",
                }}
              >
                {opt.label}
              </button>
            );
          })}
        </div>
      </div>
      <div
        className="flex items-center justify-between gap-4 px-4 py-3"
        style={hairline}
      >
        <div>
          <p className="text-xs font-medium">
            {tr(lang, "応答完了時に通知", "Notify on completion")}
          </p>
          <p
            className="mt-0.5 text-[11px]"
            style={{ color: "var(--text-secondary)" }}
          >
            {tr(
              lang,
              "バックグラウンド中に生成が終わると通知します",
              "Send a desktop notification when generation finishes in the background",
            )}
          </p>
        </div>
        <ToggleSwitch
          checked={Boolean(ui.notifyOnComplete)}
          onChange={(v) => void patchUi({ notifyOnComplete: v })}
          ariaLabel={tr(lang, "応答完了時に通知", "Notify on completion")}
        />
      </div>
      <div
        className="flex items-center justify-between gap-4 px-4 py-3"
        style={hairline}
      >
        <div>
          <p className="text-xs font-medium">
            {tr(lang, "Enter キーで送信", "Send on Enter")}
          </p>
          <p
            className="mt-0.5 text-[11px]"
            style={{ color: "var(--text-secondary)" }}
          >
            {tr(
              lang,
              "オフにすると Ctrl+Enter で送信、Enter で改行します",
              "When off, use Ctrl+Enter to send and Enter for a new line",
            )}
          </p>
        </div>
        <ToggleSwitch
          checked={ui.sendOnEnter !== false}
          onChange={(v) => void patchUi({ sendOnEnter: v })}
          ariaLabel={tr(lang, "Enterキーで送信", "Send on Enter")}
        />
      </div>
      <div
        className="flex items-center justify-between gap-4 px-4 py-3"
        style={hairline}
      >
        <div>
          <p className="text-xs font-medium">
            {tr(lang, "自動コンテキスト圧縮", "Auto-Compact Context")}
          </p>
          <p
            className="mt-0.5 text-[11px]"
            style={{ color: "var(--text-secondary)" }}
          >
            {tr(
              lang,
              "推定トークンが上限の 78% を超えると、古い会話を自動要約して続行します",
              "Automatically summarize earlier turns when context usage exceeds 78%",
            )}
          </p>
        </div>
        <ToggleSwitch
          checked={Boolean(ui.autoCompact)}
          onChange={(v) => void patchUi({ autoCompact: v })}
          ariaLabel={tr(
            lang,
            "自動コンテキスト圧縮",
            "Auto-Compact Context",
          )}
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
              "閉じるボタンでシステムトレイへ常駐",
              "Minimize to System Tray on Close",
            )}
          </p>
          <p
            className="mt-0.5 text-[11px]"
            style={{ color: "var(--text-secondary)" }}
          >
            {tr(
              lang,
              "Alt+Shift+Space で OS のどこからでも Quick Ask を即座に呼び出せます",
              "Keep running in tray and summon Quick Ask anytime with Alt+Shift+Space",
            )}
          </p>
        </div>
        <ToggleSwitch
          checked={Boolean(ui.minimizeToTray)}
          onChange={(v) => void patchUi({ minimizeToTray: v })}
          ariaLabel={tr(
            lang,
            "システムトレイへ常駐",
            "Minimize to System Tray",
          )}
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
              "完全オフラインロック（Airplane Mode）",
              "Offline Lock (Airplane Mode)",
            )}
          </p>
          <p
            className="mt-0.5 text-[11px]"
            style={{ color: "var(--text-secondary)" }}
          >
            {tr(
              lang,
              "クラウド API・Web 検索・Model Hub 通信を Rust 層で一括遮断し、ローカル実行のみ許可します",
              "Fail-closed lock in Rust: blocks cloud APIs, Web Search, and Hub downloads to guarantee local-only execution",
            )}
          </p>
        </div>
        <ToggleSwitch
          checked={Boolean(config.offlineMode)}
          onChange={(v) => {
            void setOfflineMode(v).then(() => onSavedPulse());
          }}
          ariaLabel={tr(
            lang,
            "完全オフラインロック",
            "Offline Lock (Airplane Mode)",
          )}
        />
      </div>
    </GroupSheet>

    <GroupSheet label={tr(lang, "テーマ・外観", "Theme & Appearance")}>
      <div className="grid grid-cols-3 gap-2.5 p-3.5">
        {THEME_OPTIONS.map((t) => {
          const active = (ui.theme ?? "dark") === t.id;
          return (
            <button
              key={t.id}
              type="button"
              onClick={() => void patchUi({ theme: t.id })}
              className="flex flex-col overflow-hidden rounded-md border p-2 text-left transition-colors duration-100"
              style={{
                backgroundColor: active
                  ? "var(--nav-active-bg)"
                  : "transparent",
                borderColor: active
                  ? "var(--accent)"
                  : "var(--border-subtle)",
              }}
            >
              <div
                className="mb-2 flex h-11 w-full overflow-hidden rounded-[4px] border"
                style={{
                  backgroundColor: t.bg,
                  borderColor: t.line,
                }}
              >
                <div
                  className="flex w-5 flex-col gap-1 border-r p-1"
                  style={{
                    backgroundColor: t.side,
                    borderColor: t.line,
                  }}
                >
                  <span
                    className="h-1 w-2.5 rounded-[2px]"
                    style={{ backgroundColor: "var(--accent)" }}
                  />
                  <span
                    className="h-1 w-3 rounded-[2px] opacity-40"
                    style={{ backgroundColor: t.line }}
                  />
                </div>
                <div className="flex flex-1 flex-col justify-between p-1.5">
                  <div className="flex justify-end">
                    <span
                      className="h-1.5 w-7 rounded-[2px]"
                      style={{ backgroundColor: t.bubble }}
                    />
                  </div>
                  <span
                    className="block h-1 w-10 rounded-[2px]"
                    style={{ backgroundColor: t.line }}
                  />
                </div>
              </div>
              <div className="flex items-center justify-between px-0.5">
                <span className="text-xs font-medium">{t.label}</span>
                {active && (
                  <Check
                    className="h-3.5 w-3.5"
                    style={{ color: "var(--accent)" }}
                  />
                )}
              </div>
            </button>
          );
        })}
      </div>

      <div
        className="flex flex-wrap items-center justify-between gap-3 px-4 py-3"
        style={hairline}
      >
        <span className="text-xs font-medium">
          {tr(lang, "アクセント", "Accent Color")}
        </span>
        <div className="flex flex-wrap gap-1.5">
          {ACCENT_OPTIONS.map((opt) => {
            const active = activeAccent === opt.id;
            return (
              <button
                key={opt.id}
                type="button"
                onClick={() => void patchUi({ accent: opt.id })}
                className="flex items-center gap-1.5 rounded-md border px-2.5 py-1 text-xs transition-colors duration-100"
                style={{
                  backgroundColor: active
                    ? "var(--nav-active-bg)"
                    : "transparent",
                  borderColor: active
                    ? "var(--accent)"
                    : "var(--border-subtle)",
                }}
              >
                <span
                  className="h-2.5 w-2.5 rounded-full"
                  style={{ backgroundColor: opt.color }}
                />
                {lang === "en" ? opt.labelEn : opt.label}
              </button>
            );
          })}
        </div>
      </div>

      <div
        className="flex flex-wrap items-center justify-between gap-3 px-4 py-3"
        style={hairline}
      >
        <span className="text-xs font-medium">
          {tr(lang, "本文サイズ", "Text Size")}
        </span>
        <div className="flex gap-1.5">
          {(
            [
              { id: "sm", label: tr(lang, "小", "Small") },
              { id: "md", label: tr(lang, "標準", "Medium") },
              { id: "lg", label: tr(lang, "大", "Large") },
            ] as const
          ).map((opt) => {
            const active = (ui.fontSize ?? "md") === opt.id;
            return (
              <button
                key={opt.id}
                type="button"
                onClick={() =>
                  void patchUi({ fontSize: opt.id as FontSizeMode })
                }
                className="rounded-md border px-3.5 py-1 text-xs transition-colors duration-100"
                style={{
                  backgroundColor: active
                    ? "var(--nav-active-bg)"
                    : "transparent",
                  borderColor: active
                    ? "var(--accent)"
                    : "var(--border-subtle)",
                }}
              >
                {opt.label}
              </button>
            );
          })}
        </div>
      </div>
    </GroupSheet>

    <GroupSheet label={tr(lang, "表示", "Display")}>
      <div className="flex items-center justify-between gap-4 px-4 py-3">
        <div>
          <p className="text-xs font-medium">
            {tr(lang, "下部ステータスバー", "Bottom Status Bar")}
          </p>
          <p
            className="mt-0.5 text-[11px]"
            style={{ color: "var(--text-secondary)" }}
          >
            {tr(
              lang,
              "接続・モデル・VRAM を画面最下部に常時表示します",
              "Always show connection, model, context, and VRAM at the bottom",
            )}
          </p>
        </div>
        <ToggleSwitch
          checked={ui.showStatusBar === true}
          onChange={(v) => void patchUi({ showStatusBar: v })}
          ariaLabel={tr(lang, "下部ステータスバーを表示", "Show bottom status bar")}
        />
      </div>
      <div
        className="flex items-center justify-between gap-4 px-4 py-3"
        style={hairline}
      >
        <div>
          <p className="text-xs font-medium">
            {tr(lang, "コード行番号", "Code Line Numbers")}
          </p>
          <p
            className="mt-0.5 text-[11px]"
            style={{ color: "var(--text-secondary)" }}
          >
            {tr(
              lang,
              "コードブロック左端に行番号を表示します",
              "Display line numbers on the left gutter of code blocks",
            )}
          </p>
        </div>
        <ToggleSwitch
          checked={ui.showCodeLineNumbers !== false}
          onChange={(v) => void patchUi({ showCodeLineNumbers: v })}
          ariaLabel={tr(lang, "コード行番号を表示", "Show code line numbers")}
        />
      </div>
      <div
        className="flex items-center justify-between gap-4 px-4 py-3"
        style={hairline}
      >
        <div>
          <p className="text-xs font-medium">
            {tr(lang, "思考ブロックを自動で閉じる", "Auto-Collapse Thinking")}
          </p>
          <p
            className="mt-0.5 text-[11px]"
            style={{ color: "var(--text-secondary)" }}
          >
            {tr(
              lang,
              "回答完了後に思考プロセスを折りたたみます",
              "Collapse thinking blocks automatically after generation finishes",
            )}
          </p>
        </div>
        <ToggleSwitch
          checked={ui.autoCollapseThink !== false}
          onChange={(v) => void patchUi({ autoCollapseThink: v })}
          ariaLabel={tr(lang, "思考ブロックを自動で閉じる", "Auto-collapse thinking blocks")}
        />
      </div>
    </GroupSheet>

    <GroupSheet label={tr(lang, "アプリ情報", "About")}>
      <div className="flex items-center justify-between gap-4 px-4 py-3 text-xs">
        <span style={{ color: "var(--text-secondary)" }}>
          {tr(lang, "アプリケーション", "Application")}
        </span>
        <span className="font-medium">Noah&apos;s Ark</span>
      </div>
      <div className="px-4 py-3 text-xs" style={hairline}>
        <div className="flex flex-wrap items-center justify-between gap-3">
          <span style={{ color: "var(--text-secondary)" }}>
            {tr(lang, "バージョン", "Version")}
          </span>
          <div className="flex items-center gap-2.5">
            <span className="font-mono tabular-nums">
              v{updateInfo?.currentVersion || APP_VERSION}
            </span>
            <button
              type="button"
              onClick={() => void handleCheckUpdate()}
              disabled={checkingUpdate || installingUpdate || config.offlineMode}
              className={secondaryBtnCls}
              style={{
                borderColor: "var(--border-subtle)",
                color: "var(--text-primary)",
              }}
              title={
                config.offlineMode
                  ? tr(
                      lang,
                      "完全オフラインロック有効中は更新確認できません",
                      "Disable Offline Lock to check for updates",
                    )
                  : undefined
              }
            >
              <RefreshCw
                className={`h-3 w-3 ${checkingUpdate ? "animate-spin" : ""}`}
              />
              {checkingUpdate
                ? tr(lang, "確認中...", "Checking...")
                : tr(lang, "更新を確認", "Check for updates")}
            </button>
          </div>
        </div>

        {updateInfo && !updateInfo.updateAvailable && !installingUpdate && (
          <div
            className="mt-2.5 flex items-center gap-1.5 text-[11px]"
            style={{ color: "var(--text-secondary)" }}
          >
            <Check
              className="h-3.5 w-3.5 shrink-0"
              style={{ color: "var(--accent)" }}
            />
            <span>
              {tr(
                lang,
                `最新バージョンです（v${updateInfo.latestVersion}）`,
                `You're up to date (v${updateInfo.latestVersion})`,
              )}
            </span>
          </div>
        )}

        {updateInfo?.updateAvailable && (
          <div
            className="mt-2.5 space-y-2 rounded-xl border p-3"
            style={{
              backgroundColor: "var(--bg-muted)",
              borderColor: "var(--border-subtle)",
            }}
          >
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="flex items-center gap-2">
                <span className="font-mono text-xs font-semibold">
                  v{updateInfo.latestVersion}
                </span>
                <span
                  className="text-[11px]"
                  style={{ color: "var(--text-secondary)" }}
                >
                  {tr(lang, "が利用可能です", "is available")}
                  {updateInfo.assetSizeBytes > 0
                    ? ` · ${formatUpdateBytes(updateInfo.assetSizeBytes)}`
                    : ""}
                </span>
              </div>
              <button
                type="button"
                onClick={() => void handleInstallUpdate()}
                disabled={
                  installingUpdate ||
                  !updateInfo.assetUrl ||
                  !updateInfo.assetSha256
                }
                className="inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium transition-opacity disabled:opacity-45"
                style={{
                  backgroundColor: "var(--accent)",
                  color: "var(--accent-fg)",
                }}
              >
                <Download className="h-3.5 w-3.5" />
                {installingUpdate
                  ? tr(lang, "更新中...", "Updating...")
                  : tr(lang, "更新して再起動", "Update & Restart")}
              </button>
            </div>
            <div
              className="flex items-center gap-1.5 text-[10.5px]"
              style={{ color: "var(--text-secondary)" }}
            >
              <ShieldCheck className="h-3.5 w-3.5 shrink-0" />
              <span>
                {updateInfo.signatureVerified
                  ? tr(
                      lang,
                      "Ed25519 電子署名＋SHA-256 検証済。設定と会話 DB を自動バックアップ後に再起動します。",
                      "Ed25519 signature + SHA-256 verified. Settings and database are backed up automatically before restart.",
                    )
                  : tr(
                      lang,
                      "SHA-256 検証と設定・会話 DB の自動バックアップ後に再起動するため、設定は初期化されません。",
                      "Verified with SHA-256 and automatic settings/database backup before restart so your settings are preserved.",
                    )}
              </span>
            </div>
            {(!updateInfo.assetUrl || !updateInfo.assetSha256) && (
              <p className="text-[10.5px] text-amber-500">
                {tr(
                  lang,
                  "このリリースには自動検証用ファイルまたは SHA256SUMS.txt が見つかりませんでした。GitHub Releases から手動更新してください。",
                  "Verified installer asset or SHA256SUMS.txt was not found for this release. Please update manually from GitHub Releases.",
                )}
              </p>
            )}
          </div>
        )}

        {installingUpdate && updateProgress && (
          <div className="mt-2.5 space-y-1.5">
            <div
              className="flex items-center justify-between text-[11px]"
              style={{ color: "var(--text-secondary)" }}
            >
              <span>{updatePhaseLabel(lang, updateProgress.phase)}</span>
              {updateProgress.phase === "downloading" && (
                <span className="font-mono tabular-nums">
                  {Math.round(updateProgress.percent)}%
                </span>
              )}
            </div>
            <div
              className="h-1.5 w-full overflow-hidden rounded-full"
              style={{ backgroundColor: "var(--slider-track)" }}
            >
              <div
                className="h-full rounded-full transition-all duration-150"
                style={{
                  width: `${Math.min(100, Math.max(8, updateProgress.percent))}%`,
                  backgroundColor: "var(--accent)",
                }}
              />
            </div>
          </div>
        )}

        {updateError && (
          <p className="mt-2 text-[11px] text-rose-500">{updateError}</p>
        )}
      </div>
      <div
        className="flex items-center justify-between gap-4 px-4 py-3 text-xs"
        style={hairline}
      >
        <span style={{ color: "var(--text-secondary)" }}>
          Bundle ID
        </span>
        <span
          className="font-mono text-[11px]"
          style={{ color: "var(--text-secondary)" }}
        >
          io.github.yumeml.noahs-ark
        </span>
      </div>
      <div
        className="flex items-center justify-between gap-4 px-4 py-3 text-xs"
        style={hairline}
      >
        <span style={{ color: "var(--text-secondary)" }}>
          {tr(lang, "ライセンス", "License")}
        </span>
        <span className="font-mono">MIT License</span>
      </div>
      <div
        className="flex items-center justify-between gap-4 px-4 py-3 text-xs"
        style={hairline}
      >
        <span style={{ color: "var(--text-secondary)" }}>
          {tr(lang, "リポジトリ", "Repository")}
        </span>
        <button
          type="button"
          onClick={() =>
            void tauriApi
              .openExternalUrl("https://github.com/YUMEMl/Noahs-Ark")
              .catch(() => {})
          }
          className="font-mono text-[11px] underline decoration-current/40 underline-offset-2 transition hover:opacity-80"
          style={{ color: "var(--text-secondary)" }}
        >
          github.com/YUMEMl/Noahs-Ark
        </button>
      </div>
    </GroupSheet>
  </>
  );
}
