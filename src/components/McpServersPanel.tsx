import { Plug, Plus, RefreshCw, Trash2 } from "lucide-react";
import { useState } from "react";
import { tr } from "../lib/i18n";
import { tauriApi } from "../lib/tauri";
import type { LanguageMode, McpServerConfig, McpToolInfo } from "../types/llm";
import { useChatStore, type ChatStoreToast } from "../store/chatStore";
import { reinsertRemoved } from "../lib/undo";
import { ToggleSwitch } from "./ToggleSwitch";

interface McpServersPanelProps {
  lang: LanguageMode;
  servers: McpServerConfig[];
  /** 保存に成功したら true。失敗の通知は呼び出し側が行う。 */
  onSaveServers: (next: McpServerConfig[]) => Promise<boolean>;
  onToast: ChatStoreToast;
}

export function McpServersPanel({
  lang,
  servers,
  onSaveServers,
  onToast,
}: McpServersPanelProps) {
  const [name, setName] = useState("");
  const [command, setCommand] = useState("");
  const [argsText, setArgsText] = useState("");
  const [discoveringId, setDiscoveringId] = useState<string | null>(null);
  const [discoveredTools, setDiscoveredTools] = useState<Record<string, McpToolInfo[]>>({});

  const handleAdd = async () => {
    const cleanName = name.trim();
    const cleanCmd = command.trim();
    if (!cleanName || !cleanCmd) return;
    const args = argsText
      .split(/\s+/)
      .map((s) => s.trim())
      .filter(Boolean);
    const next: McpServerConfig[] = [
      ...servers,
      {
        id: `mcp-${Date.now().toString(36)}`,
        name: cleanName,
        command: cleanCmd,
        args,
        env: {},
        enabled: true,
      },
    ];
    if (!(await onSaveServers(next))) return;
    setName("");
    setCommand("");
    setArgsText("");
    onToast(
      tr(lang, `MCP サーバー「${cleanName}」を追加しました`, `Added MCP server "${cleanName}"`),
      "success",
    );
  };

  const handleRemove = async (srv: McpServerConfig) => {
    const index = servers.findIndex((s) => s.id === srv.id);
    if (!(await onSaveServers(servers.filter((s) => s.id !== srv.id)))) return;
    onToast(
      tr(lang, `「${srv.name}」を削除しました`, `Removed "${srv.name}"`),
      "info",
      {
        action: {
          label: tr(lang, "元に戻す", "Undo"),
          // Put back only this server, into the list as it is now.
          run: () => {
            const current = useChatStore.getState().config?.mcpServers ?? [];
            const next = reinsertRemoved(current, srv, index);
            if (next) void onSaveServers(next);
          },
        },
      },
    );
  };

  const handleDiscover = async (srv: McpServerConfig) => {
    setDiscoveringId(srv.id);
    try {
      const tools = await tauriApi.mcpListTools(srv.id);
      setDiscoveredTools((prev) => ({ ...prev, [srv.id]: tools }));
      onToast(
        tr(
          lang,
          `${srv.name}: ${tools.length} 個のツールを検出しました`,
          `${srv.name}: discovered ${tools.length} tools`,
        ),
        "success",
      );
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      if (message.includes("[USER_DENIED]")) {
        // The user said no in the approval window that guards the first launch.
        onToast(tr(lang, `${srv.name} は起動しませんでした`, `${srv.name} was not started`), "info");
        return;
      }
      onToast(
        `${tr(lang, "ツールを取得できませんでした", "Couldn't list tools")}: ${message}`,
        "error",
      );
    } finally {
      setDiscoveringId(null);
    }
  };

  const inputStyle = {
    backgroundColor: "var(--bg-input)",
    borderColor: "var(--border-subtle)",
    color: "var(--text-primary)",
  };

  return (
    <div
      className="overflow-hidden rounded-lg border"
      style={{
        backgroundColor: "var(--bg-surface)",
        borderColor: "var(--border-subtle)",
      }}
    >
      <div
        className="flex items-center justify-between border-b px-4 py-2.5 text-xs font-medium"
        style={{ borderColor: "var(--border-subtle)" }}
      >
        <span className="flex items-center gap-1.5">
          <Plug className="h-3.5 w-3.5" />
          {tr(
            lang,
            "MCP 外部ツールサーバー（stdio JSON-RPC 2.0）",
            "MCP tool servers (stdio JSON-RPC 2.0)",
          )}
        </span>
        <span
          className="text-[10.5px]"
          style={{ color: "var(--text-muted)" }}
        >
          {servers.length} {tr(lang, "件", "configured")}
        </span>
      </div>

      <div className="space-y-3 p-4 text-xs">
        <p className="text-[11px]" style={{ color: "var(--text-secondary)" }}>
          {tr(
            lang,
            "MCP の stdio サーバー（Obsidian・GitHub・Postgres・Filesystem など）を追加できます。ツールの実行は、コマンド実行権限の設定に従います。",
            "Add MCP stdio servers (Obsidian, GitHub, Postgres, Filesystem, and more). Tool calls follow your command permission setting.",
          )}
        </p>

        <div className="grid grid-cols-1 gap-2 sm:grid-cols-3">
          <input
            type="text"
            value={name}
            onChange={(e) => setName(e.target.value)}
            placeholder={tr(lang, "サーバー名 (例: github)", "Name (e.g. github)")}
            className="rounded-md border px-2.5 py-1.5 text-xs outline-none focus:border-[var(--accent)]"
            style={inputStyle}
          />
          <input
            type="text"
            value={command}
            onChange={(e) => setCommand(e.target.value)}
            placeholder={tr(lang, "コマンド (例: npx / uvx)", "Command (e.g. npx / uvx)")}
            className="rounded-md border px-2.5 py-1.5 font-mono text-xs outline-none focus:border-[var(--accent)]"
            style={inputStyle}
          />
          <div className="flex gap-1.5">
            <input
              type="text"
              value={argsText}
              onChange={(e) => setArgsText(e.target.value)}
              placeholder={tr(lang, "引数 (スペース区切り)", "Args (space-separated)")}
              className="min-w-0 flex-1 rounded-md border px-2.5 py-1.5 font-mono text-xs outline-none focus:border-[var(--accent)]"
              style={inputStyle}
            />
            <button
              type="button"
              onClick={() => void handleAdd()}
              disabled={!name.trim() || !command.trim()}
              className="inline-flex shrink-0 items-center gap-1 rounded-md px-2.5 py-1.5 text-xs font-medium disabled:opacity-40"
              style={{
                backgroundColor: "var(--accent)",
                color: "var(--accent-fg)",
              }}
            >
              <Plus className="h-3.5 w-3.5" />
              {tr(lang, "追加", "Add")}
            </button>
          </div>
        </div>

        {servers.length > 0 && (
          <div className="space-y-2">
            {servers.map((srv) => {
              const tools = discoveredTools[srv.id];
              return (
                <div
                  key={srv.id}
                  className="space-y-2 rounded-md border p-2.5"
                  style={{
                    backgroundColor: "var(--bg-input)",
                    borderColor: "var(--border-subtle)",
                  }}
                >
                  <div className="flex items-center justify-between gap-2">
                    <div className="min-w-0">
                      <div className="font-medium">{srv.name}</div>
                      <div
                        className="truncate font-mono text-[10.5px]"
                        style={{ color: "var(--text-muted)" }}
                      >
                        {srv.command} {srv.args.join(" ")}
                      </div>
                    </div>
                    <div className="flex items-center gap-2">
                      <button
                        type="button"
                        disabled={!srv.enabled || discoveringId === srv.id}
                        onClick={() => void handleDiscover(srv)}
                        className="inline-flex items-center gap-1 rounded border px-2 py-1 text-[10.5px] disabled:opacity-40"
                        style={{ borderColor: "var(--border-subtle)" }}
                      >
                        <RefreshCw
                          className={`h-3 w-3 ${discoveringId === srv.id ? "animate-spin" : ""}`}
                        />
                        {tr(lang, "ツール確認", "List tools")}
                      </button>
                      <ToggleSwitch
                        checked={srv.enabled}
                        onChange={(v) =>
                          void onSaveServers(
                            servers.map((s) =>
                              s.id === srv.id ? { ...s, enabled: v } : s,
                            ),
                          )
                        }
                        ariaLabel={srv.name}
                      />
                      <button
                        type="button"
                        onClick={() => void handleRemove(srv)}
                        className="rounded p-1 text-zinc-400 hover:text-[var(--danger)]"
                        aria-label={tr(lang, `${srv.name} を削除`, `Remove ${srv.name}`)}
                      >
                        <Trash2 className="h-3.5 w-3.5" />
                      </button>
                    </div>
                  </div>
                  {tools && tools.length > 0 && (
                    <div className="flex flex-wrap gap-1 pt-1">
                      {tools.map((t) => (
                        <span
                          key={t.name}
                          className="rounded border px-1.5 py-0.5 font-mono text-[10px]"
                          style={{
                            borderColor: "var(--border-subtle)",
                            color: "var(--text-secondary)",
                          }}
                          title={t.description}
                        >
                          {t.name}
                        </span>
                      ))}
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        )}
      </div>
    </div>
  );
}
