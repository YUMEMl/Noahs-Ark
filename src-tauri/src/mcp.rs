//! ネイティブ MCP (Model Context Protocol) JSON-RPC 2.0 `stdio` クライアント
//!
//! 外部 Node/Python ランタイムを本体へ同梱せず、`claude_desktop_config.json` 互換の
//! 任意の MCP サーバーコマンドへ接続し、`initialize` → `tools/list` → `tools/call` を実行する。
//! 実行時には Noah's Ark の PermissionLevel ポリシー（Off 拒否 / AllowAll または明示許可）と
//! タイムアウト・出力サイズ上限を厳格適用する。

use crate::config::{McpServerConfig, PermissionLevel};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::process::Stdio;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

const MCP_PROTOCOL_VERSION: &str = "2024-11-05";
const MCP_CALL_TIMEOUT_SECS: u64 = 25;
const MCP_MAX_OUTPUT_CHARS: usize = 12_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpToolInfo {
    pub server_id: String,
    pub server_name: String,
    pub name: String,
    pub description: String,
    pub input_schema: Value,
}

const BLOCKED_MCP_ENV_KEYS: &[&str] = &[
    "PATH",
    "PATHEXT",
    "COMSPEC",
    "LD_PRELOAD",
    "LD_LIBRARY_PATH",
    "LD_AUDIT",
    "DYLD_INSERT_LIBRARIES",
    "DYLD_LIBRARY_PATH",
    "DYLD_FRAMEWORK_PATH",
    "NODE_OPTIONS",
    "PYTHONSTARTUP",
    "PYTHONPATH",
    "PYTHONHOME",
    "RUBYOPT",
    "PERL5OPT",
    "BASH_ENV",
    "ENV",
    "PROMPT_COMMAND",
    "IFS",
    "ZDOTDIR",
    "RUSTC_WRAPPER",
    "CARGO_BUILD_RUSTC_WRAPPER",
];

pub fn validate_mcp_env(env: &std::collections::HashMap<String, String>) -> Result<(), String> {
    if env.len() > 64 {
        return Err("[SECURITY_BLOCKED] MCP server env exceeds 64 entries.".to_string());
    }
    for (k, v) in env {
        let key = k.trim();
        if key.is_empty()
            || key.contains('=')
            || key.chars().any(|c| c.is_control() || c == '\0')
        {
            return Err(format!("[SECURITY_BLOCKED] Invalid MCP env key '{}'.", key));
        }
        let upper = key.to_ascii_uppercase();
        if BLOCKED_MCP_ENV_KEYS.contains(&upper.as_str()) {
            return Err(format!(
                "[SECURITY_BLOCKED] Dangerous loader/shell env var '{}' is prohibited in MCP config.",
                key
            ));
        }
        if v.contains('\0') {
            return Err(format!(
                "[SECURITY_BLOCKED] MCP env value for '{}' contains NUL byte.",
                key
            ));
        }
    }
    Ok(())
}

fn validate_mcp_server_config(cfg: &McpServerConfig) -> Result<(), String> {
    if !cfg.enabled {
        return Err(format!("MCP server '{}' is disabled.", cfg.name));
    }
    let cmd = cfg.command.trim();
    if cmd.is_empty() || cmd.chars().any(|c| c.is_control()) {
        return Err("MCP server command is empty or contains control characters.".to_string());
    }
    for arg in &cfg.args {
        if arg.chars().any(|c| c == '\0' || c == '\r' || c == '\n') {
            return Err("MCP server args contain forbidden control characters.".to_string());
        }
    }
    validate_mcp_env(&cfg.env)?;
    Ok(())
}

async fn send_jsonrpc_line(
    stdin: &mut tokio::process::ChildStdin,
    payload: &Value,
) -> Result<(), String> {
    let mut line = serde_json::to_string(payload)
        .map_err(|e| format!("Failed to serialize MCP JSON-RPC payload: {}", e))?;
    line.push('\n');
    stdin
        .write_all(line.as_bytes())
        .await
        .map_err(|e| format!("Failed writing to MCP server stdin: {}", e))?;
    stdin
        .flush()
        .await
        .map_err(|e| format!("Failed flushing MCP server stdin: {}", e))?;
    Ok(())
}

async fn read_jsonrpc_response(
    reader: &mut BufReader<tokio::process::ChildStdout>,
    expected_id: u64,
) -> Result<Value, String> {
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(MCP_CALL_TIMEOUT_SECS);
    let mut line = String::new();
    loop {
        line.clear();
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            return Err(format!(
                "MCP server timed out after {}s waiting for response id={}",
                MCP_CALL_TIMEOUT_SECS, expected_id
            ));
        }
        let n = tokio::time::timeout(remaining, reader.read_line(&mut line))
            .await
            .map_err(|_| "MCP server timed out while reading response.".to_string())?
            .map_err(|e| format!("Failed reading MCP server stdout: {}", e))?;
        if n == 0 {
            return Err("MCP server exited unexpectedly before responding.".to_string());
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
            // ログ等の非 JSON 行は安全にスキップ
            continue;
        };
        if val.get("id").and_then(|v| v.as_u64()) == Some(expected_id) {
            if let Some(err) = val.get("error") {
                return Err(format!("MCP error: {}", err));
            }
            return Ok(val.get("result").cloned().unwrap_or(Value::Null));
        }
    }
}

async fn run_mcp_stdio_session<F, Fut>(cfg: &McpServerConfig, op: F) -> Result<Value, String>
where
    F: FnOnce(tokio::process::ChildStdin, BufReader<tokio::process::ChildStdout>) -> Fut,
    Fut: std::future::Future<Output = Result<Value, String>>,
{
    validate_mcp_server_config(cfg)?;
    let mut cmd = Command::new(cfg.command.trim());
    cmd.args(&cfg.args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    for (k, v) in &cfg.env {
        if !k.trim().is_empty() {
            cmd.env(k.trim(), v);
        }
    }
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to spawn MCP server '{}': {}", cfg.name, e))?;

    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| "Failed to capture MCP server stdin".to_string())?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "Failed to capture MCP server stdout".to_string())?;
    let mut reader = BufReader::new(stdout);

    // 1. JSON-RPC initialize handshake
    let init_req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": MCP_PROTOCOL_VERSION,
            "capabilities": {},
            "clientInfo": {
                "name": "Noahs-Ark",
                "version": env!("CARGO_PKG_VERSION")
            }
        }
    });
    send_jsonrpc_line(&mut stdin, &init_req).await?;
    let _ = read_jsonrpc_response(&mut reader, 1).await?;

    // 2. notifications/initialized
    let notif = json!({
        "jsonrpc": "2.0",
        "method": "notifications/initialized"
    });
    send_jsonrpc_line(&mut stdin, &notif).await?;

    let res = op(stdin, reader).await;
    let _ = child.kill().await;
    res
}

/// MCP サーバーから公開ツール一覧 (`tools/list`) を取得する（PermissionLevel::Off ではプロセス起動自体を拒否）
pub async fn list_mcp_server_tools(
    cfg: &McpServerConfig,
    permission: PermissionLevel,
) -> Result<Vec<McpToolInfo>, String> {
    if permission == PermissionLevel::Off {
        return Err(
            "[PERMISSION_DENIED] MCP server inspection is disabled while command permission is 'Off'."
                .to_string(),
        );
    }
    let result = run_mcp_stdio_session(cfg, |mut stdin, mut reader| async move {
        let req = json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/list",
            "params": {}
        });
        send_jsonrpc_line(&mut stdin, &req).await?;
        read_jsonrpc_response(&mut reader, 2).await
    })
    .await?;

    let tools = result
        .get("tools")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    Ok(tools
        .into_iter()
        .filter_map(|t| {
            let name = t.get("name")?.as_str()?.trim().to_string();
            if name.is_empty() {
                return None;
            }
            Some(McpToolInfo {
                server_id: cfg.id.clone(),
                server_name: cfg.name.clone(),
                name,
                description: t
                    .get("description")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                input_schema: t
                    .get("inputSchema")
                    .cloned()
                    .unwrap_or_else(|| json!({"type": "object", "properties": {}})),
            })
        })
        .collect())
}

/// 権限ポリシーを強制した上で MCP ツール (`tools/call`) を安全に実行する
pub async fn call_mcp_server_tool(
    cfg: &McpServerConfig,
    tool_name: &str,
    arguments: Value,
    permission: PermissionLevel,
) -> Result<String, String> {
    if permission == PermissionLevel::Off {
        return Err(
            "[PERMISSION_DENIED] MCP tool execution is disabled while command permission is 'Off'."
                .to_string(),
        );
    }
    let clean_tool = tool_name.trim().to_string();
    if clean_tool.is_empty() {
        return Err("MCP tool name must not be empty.".to_string());
    }
    let result = run_mcp_stdio_session(cfg, move |mut stdin, mut reader| async move {
        let req = json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": clean_tool,
                "arguments": arguments
            }
        });
        send_jsonrpc_line(&mut stdin, &req).await?;
        read_jsonrpc_response(&mut reader, 3).await
    })
    .await?;

    let is_error = result
        .get("isError")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let mut chunks = Vec::new();
    if let Some(arr) = result.get("content").and_then(|v| v.as_array()) {
        for item in arr {
            if let Some(text) = item.get("text").and_then(|v| v.as_str()) {
                chunks.push(text.to_string());
            } else {
                chunks.push(item.to_string());
            }
        }
    } else {
        chunks.push(result.to_string());
    }
    let joined = chunks.join("\n");
    let clipped: String = joined.chars().take(MCP_MAX_OUTPUT_CHARS).collect();
    if is_error {
        Err(format!("[MCP_TOOL_ERROR] {}", clipped))
    } else {
        Ok(clipped)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn mcp_stdio_e2e_initialize_list_and_call_with_permission_guard() {
        // 外部依存なしで動く超軽量モック MCP サーバー（Windows PowerShell / POSIX sh）
        #[cfg(windows)]
        let (cmd, args) = (
            "powershell".to_string(),
            vec![
                "-NoProfile".to_string(),
                "-NonInteractive".to_string(),
                "-Command".to_string(),
                concat!(
                    "while ($line = [Console]::In.ReadLine()) { ",
                    "if ($line -match '\"method\":\"initialize\"') { [Console]::Out.WriteLine('{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"protocolVersion\":\"2024-11-05\",\"capabilities\":{\"tools\":{}}}}') } ",
                    "elseif ($line -match '\"method\":\"tools/list\"') { [Console]::Out.WriteLine('{\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{\"tools\":[{\"name\":\"echo_note\",\"description\":\"Echo test tool\",\"inputSchema\":{\"type\":\"object\"}}]}}') } ",
                    "elseif ($line -match '\"method\":\"tools/call\"') { [Console]::Out.WriteLine('{\"jsonrpc\":\"2.0\",\"id\":3,\"result\":{\"content\":[{\"type\":\"text\",\"text\":\"MCP_OK_HELLO\"}]}}') } ",
                    "[Console]::Out.Flush() }"
                ).to_string(),
            ],
        );

        #[cfg(not(windows))]
        let (cmd, args) = (
            "sh".to_string(),
            vec![
                "-c".to_string(),
                concat!(
                    "while IFS= read -r line; do ",
                    "case \"$line\" in ",
                    "*initialize*) echo '{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"protocolVersion\":\"2024-11-05\",\"capabilities\":{\"tools\":{}}}}' ;; ",
                    "*tools/list*) echo '{\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{\"tools\":[{\"name\":\"echo_note\",\"description\":\"Echo test tool\",\"inputSchema\":{\"type\":\"object\"}}]}}' ;; ",
                    "*tools/call*) echo '{\"jsonrpc\":\"2.0\",\"id\":3,\"result\":{\"content\":[{\"type\":\"text\",\"text\":\"MCP_OK_HELLO\"}]}}' ;; ",
                    "esac; done"
                ).to_string(),
            ],
        );

        let cfg = McpServerConfig {
            id: "mock-mcp".to_string(),
            name: "Mock MCP".to_string(),
            command: cmd,
            args,
            env: std::collections::HashMap::new(),
            enabled: true,
        };

        // PermissionLevel::Off は tools/list も tools/call も必ず拒否される
        assert!(list_mcp_server_tools(&cfg, PermissionLevel::Off)
            .await
            .is_err());

        let tools = list_mcp_server_tools(&cfg, PermissionLevel::AutoReview)
            .await
            .unwrap();
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0].name, "echo_note");

        // PermissionLevel::Off は必ず拒否される
        assert!(call_mcp_server_tool(&cfg, "echo_note", json!({}), PermissionLevel::Off)
            .await
            .is_err());

        // AutoReview / AllowAll では正常に実行され結果を返す
        let out = call_mcp_server_tool(&cfg, "echo_note", json!({"q": "hi"}), PermissionLevel::AutoReview)
            .await
            .unwrap();
        assert_eq!(out, "MCP_OK_HELLO");
    }
}
