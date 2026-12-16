mod fs_ops;
mod security;
#[cfg(test)]
mod tests;
mod web;

pub use fs_ops::{
    build_unified_diff, list_workspace_files, load_workspace_instruction_file,
    read_workspace_file, revert_workspace_checkpoint, search_workspace_text,
    write_workspace_file, write_workspace_file_with_checkpoint, WriteFileOutcome,
};
pub(crate) use security::{is_symlink_or_junction, neutralize_xml_delimiter, sanitize_xml_attr};
pub use security::resolve_safe_workspace_path;
pub use web::{format_web_results_for_prompt, parse_ddg_html, search_web_ddg, WebSearchHit};

use crate::config::{FileCheckpoint, PermissionLevel};
use crate::shell::{
    classify_command_risk_with_extra, execute_command_with_policy_and_extra, CommandRisk,
};

/// エージェントツール呼び出し1件を実行する（ワークスペース境界＋権限レベルを厳格適用）
pub async fn dispatch_agent_tool(
    client: &reqwest::Client,
    workspace_dir: &str,
    permission: PermissionLevel,
    web_search_enabled: bool,
    tool_name: &str,
    args: &serde_json::Value,
) -> Result<String, String> {
    dispatch_agent_tool_with_extra(
        client,
        workspace_dir,
        permission,
        web_search_enabled,
        &[],
        tool_name,
        args,
    )
    .await
}

/// ツール実行結果（`write_file` 時はチェックポイント＋Diff を付随）
#[derive(Debug, Clone)]
pub struct ToolDispatchOutput {
    pub result: String,
    pub checkpoint: Option<FileCheckpoint>,
}

/// AutoReview の追加読み取り専用プレフィックスを考慮してエージェントツール呼び出しを実行する
pub async fn dispatch_agent_tool_with_extra(
    client: &reqwest::Client,
    workspace_dir: &str,
    permission: PermissionLevel,
    web_search_enabled: bool,
    extra_readonly_prefixes: &[String],
    tool_name: &str,
    args: &serde_json::Value,
) -> Result<String, String> {
    dispatch_agent_tool_detailed(
        client,
        workspace_dir,
        permission,
        web_search_enabled,
        extra_readonly_prefixes,
        tool_name,
        args,
    )
    .await
    .map(|out| out.result)
}

/// チェックポイント・Diff 情報付きでエージェントツール呼び出しを実行する
pub async fn dispatch_agent_tool_detailed(
    client: &reqwest::Client,
    workspace_dir: &str,
    permission: PermissionLevel,
    web_search_enabled: bool,
    extra_readonly_prefixes: &[String],
    tool_name: &str,
    args: &serde_json::Value,
) -> Result<ToolDispatchOutput, String> {
    dispatch_agent_tool_detailed_with_approval(
        client,
        workspace_dir,
        permission,
        web_search_enabled,
        extra_readonly_prefixes,
        tool_name,
        args,
        false,
    )
    .await
}

/// ユーザー対話承認フラグ付きでエージェントツール呼び出しを実行する
#[allow(clippy::too_many_arguments)]
pub async fn dispatch_agent_tool_detailed_with_approval(
    client: &reqwest::Client,
    workspace_dir: &str,
    permission: PermissionLevel,
    web_search_enabled: bool,
    extra_readonly_prefixes: &[String],
    tool_name: &str,
    args: &serde_json::Value,
    command_approved_by_user: bool,
) -> Result<ToolDispatchOutput, String> {
    if tool_name == "write_file" {
        let path = args
            .get("path")
            .and_then(|v| v.as_str())
            .ok_or_else(|| "Missing 'path' argument".to_string())?
            .to_string();
        let content = args
            .get("content")
            .and_then(|v| v.as_str())
            .ok_or_else(|| "Missing 'content' argument".to_string())?
            .to_string();
        let ws = workspace_dir.to_string();
        let outcome = tokio::task::spawn_blocking(move || {
            write_workspace_file_with_checkpoint(&ws, &path, &content, permission)
        })
        .await
        .map_err(|e| format!("Task join error: {}", e))??;
        return Ok(ToolDispatchOutput {
            result: outcome.summary,
            checkpoint: Some(outcome.checkpoint),
        });
    }

    let text = match tool_name {
        "list_files" => {
            let subdir = args
                .get("subdir")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            let ws = workspace_dir.to_string();
            let files = tokio::task::spawn_blocking(move || {
                if subdir.is_empty() {
                    list_workspace_files(&ws)
                } else {
                    let target = resolve_safe_workspace_path(&ws, &subdir, false)?;
                    let target_str = target
                        .to_str()
                        .ok_or_else(|| "[INVALID_PATH] Non-UTF8 workspace path.".to_string())?;
                    list_workspace_files(target_str)
                }
            })
            .await
            .map_err(|e| format!("Task join error: {}", e))??;
            if files.is_empty() {
                Ok("(empty directory)".to_string())
            } else {
                Ok(files.join("\n"))
            }
        }
        "read_file" => {
            let path = args
                .get("path")
                .and_then(|v| v.as_str())
                .ok_or_else(|| "Missing 'path' argument".to_string())?
                .to_string();
            let ws = workspace_dir.to_string();
            tokio::task::spawn_blocking(move || read_workspace_file(&ws, &path))
                .await
                .map_err(|e| format!("Task join error: {}", e))?
        }
        "search_files" => {
            let query = args
                .get("query")
                .and_then(|v| v.as_str())
                .ok_or_else(|| "Missing 'query' argument".to_string())?
                .to_string();
            let ws = workspace_dir.to_string();
            tokio::task::spawn_blocking(move || search_workspace_text(&ws, &query))
                .await
                .map_err(|e| format!("Task join error: {}", e))?
        }
        "write_file" => {
            let path = args
                .get("path")
                .and_then(|v| v.as_str())
                .ok_or_else(|| "Missing 'path' argument".to_string())?
                .to_string();
            let content = args
                .get("content")
                .and_then(|v| v.as_str())
                .ok_or_else(|| "Missing 'content' argument".to_string())?
                .to_string();
            let ws = workspace_dir.to_string();
            tokio::task::spawn_blocking(move || {
                write_workspace_file(&ws, &path, &content, permission)
            })
            .await
            .map_err(|e| format!("Task join error: {}", e))?
        }
        "run_command" => {
            let command = args
                .get("command")
                .and_then(|v| v.as_str())
                .ok_or_else(|| "[INVALID_ARGUMENT] Missing 'command' argument.".to_string())?;
            let risk = classify_command_risk_with_extra(command, extra_readonly_prefixes);
            // Agent auto-execution permits AllowAll, AutoReview+SafeReadOnly, or explicit interactive user approval (except Off)
            let allowed = !matches!(permission, PermissionLevel::Off)
                && (matches!(permission, PermissionLevel::AllowAll)
                    || (matches!(permission, PermissionLevel::AutoReview)
                        && risk == CommandRisk::SafeReadOnly)
                    || command_approved_by_user);
            if !allowed {
                return Err(format!(
                    "[PERMISSION_DENIED] Command auto-execution blocked (policy={:?}, risk={:?}). Use list_files, read_file, or search_files for workspace inspection instead of shell commands. If a shell command is still required, use a single simple read-only command (no pipes, redirections, or cmd /c) or propose it in a fenced code block for user approval.",
                    permission, risk
                ));
            }
            let validated_cwd = if workspace_dir.trim().is_empty() {
                None
            } else {
                Some(resolve_safe_workspace_path(workspace_dir, "", false)?)
            };
            let cwd_str = validated_cwd.as_ref().and_then(|p| p.to_str());
            let approved_flag = matches!(permission, PermissionLevel::AllowAll) || command_approved_by_user;
            let res = execute_command_with_policy_and_extra(
                permission,
                command,
                approved_flag,
                cwd_str,
                extra_readonly_prefixes,
            )
            .await?;
            Ok(format!(
                "exit_code: {}\nstdout:\n{}\nstderr:\n{}",
                res.exit_code, res.stdout, res.stderr
            ))
        }
        "web_search" => {
            if !web_search_enabled {
                return Err(
                    "[PERMISSION_DENIED] Web search is disabled. Ask the user to enable the Web toggle."
                        .to_string(),
                );
            }
            let query = args
                .get("query")
                .and_then(|v| v.as_str())
                .ok_or_else(|| "[INVALID_ARGUMENT] Missing 'query' argument.".to_string())?;
            let hits = search_web_ddg(client, query, 5).await?;
            if hits.is_empty() {
                Ok("No web results found.".to_string())
            } else {
                Ok(format_web_results_for_prompt(&hits))
            }
        }
        other => Err(format!("[UNKNOWN_TOOL] Unknown tool '{}'.", other)),
    }?;
    Ok(ToolDispatchOutput {
        result: text,
        checkpoint: None,
    })
}

/// `update_plan` ツール引数を安全な `TaskProgress` へ検証・変換する（最大 12 ステップ）
pub fn parse_update_plan_args(
    args: &serde_json::Value,
) -> Result<crate::config::TaskProgress, String> {
    parse_update_plan_args_localized(args, "ja")
}

pub fn parse_update_plan_args_localized(
    args: &serde_json::Value,
    language: &str,
) -> Result<crate::config::TaskProgress, String> {
    use crate::config::{PlanStep, PlanStepStatus, TaskProgress};
    let is_en = language.trim().eq_ignore_ascii_case("en");

    let focus_raw = args
        .get("focus")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    let focus: String = focus_raw.chars().take(160).collect();

    let arr = args
        .get("steps")
        .and_then(|v| v.as_array())
        .ok_or_else(|| "Missing 'steps' array argument".to_string())?;

    let mut steps = Vec::with_capacity(arr.len().min(12));
    for item in arr.iter().take(12) {
        let title_raw = item
            .get("title")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        if title_raw.is_empty() {
            continue;
        }
        let title: String = title_raw.chars().take(120).collect();
        let status_str = item
            .get("status")
            .and_then(|v| v.as_str())
            .unwrap_or("pending")
            .trim()
            .to_lowercase();
        let status = match status_str.as_str() {
            "done" | "completed" => PlanStepStatus::Done,
            "in_progress" | "running" | "active" => PlanStepStatus::InProgress,
            "failed" | "error" => PlanStepStatus::Failed,
            "skipped" => PlanStepStatus::Skipped,
            _ => PlanStepStatus::Pending,
        };
        steps.push(PlanStep { title, status });
    }

    if steps.is_empty() {
        return Err("At least one non-empty step is required".to_string());
    }

    let resolved_focus = if !focus.is_empty() {
        focus
    } else {
        steps
            .iter()
            .find(|s| s.status == PlanStepStatus::InProgress)
            .map(|s| s.title.clone())
            .unwrap_or_else(|| {
                let done_cnt = steps
                    .iter()
                    .filter(|s| s.status == PlanStepStatus::Done)
                    .count();
                if is_en {
                    format!("Progress {}/{}", done_cnt, steps.len())
                } else {
                    format!("進捗 {}/{}", done_cnt, steps.len())
                }
            })
    };

    Ok(TaskProgress {
        focus: resolved_focus,
        steps,
        auto_generated: false,
    })
}

/// 実効 `n_ctx` と現在までのプロンプト文字数に応じ、Agent ツール返却文字列を UTF-8 境界安全に制限して
/// HTTP 400 コンテキスト超過エラーを防止する。
pub fn cap_tool_output_for_context(
    raw: &str,
    effective_ctx_tokens: u32,
    used_prompt_chars: usize,
) -> String {
    let ctx = effective_ctx_tokens.clamp(512, 2_097_152) as usize;
    // 生成トークンおよび ChatML/ツール定義オーバーヘッド用に 25%（最低 512 tok）を予約
    let reserved = (ctx / 4).max(512);
    let max_prompt_tokens = ctx.saturating_sub(reserved).max(256);
    // 日本語・記号混在コードでも超過しない保守的な概算 (2 chars ≒ 1 token)
    let est_used_tokens = used_prompt_chars / 2;
    let avail_tokens = max_prompt_tokens.saturating_sub(est_used_tokens).max(200);
    // 1 回のツール出力がコンテキストを独占しないよう上限を設定
    let max_chars = (avail_tokens * 2).min(ctx * 3 / 2).clamp(400, 24_000);

    let mut chars = raw.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_none() {
        raw.to_string()
    } else {
        format!(
            "{}\n... [TRUNCATED_TO_FIT_CONTEXT: clipped to {} chars to fit n_ctx={}]",
            head, max_chars, ctx
        )
    }
}

/// ツール名と引数から人間がすぐ理解できる短い作業ステップ要約ラベルを生成する
pub fn summarize_tool_activity(tool_name: &str, args: &serde_json::Value) -> String {
    summarize_tool_activity_localized(tool_name, args, "ja")
}

pub fn summarize_tool_activity_localized(
    tool_name: &str,
    args: &serde_json::Value,
    language: &str,
) -> String {
    let is_en = language.trim().eq_ignore_ascii_case("en");
    let clip = |s: &str, max: usize| -> String {
        let trimmed = s.trim();
        let short: String = trimmed.chars().take(max).collect();
        if trimmed.chars().count() > max {
            format!("{}...", short)
        } else {
            short
        }
    };
    match tool_name {
        "list_files" => {
            if is_en {
                "List workspace files".to_string()
            } else {
                "ワークスペースのファイル一覧を取得".to_string()
            }
        }
        "read_file" => {
            let p = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
            if p.is_empty() {
                if is_en {
                    "Read file".to_string()
                } else {
                    "ファイルを読込".to_string()
                }
            } else if is_en {
                format!("Read file: {}", clip(p, 48))
            } else {
                format!("ファイル読込: {}", clip(p, 48))
            }
        }
        "search_files" => {
            let q = args.get("query").and_then(|v| v.as_str()).unwrap_or("");
            if is_en {
                format!("Search code: {}", clip(q, 40))
            } else {
                format!("コード検索: {}", clip(q, 40))
            }
        }
        "write_file" => {
            let p = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
            if is_en {
                format!("Edit file: {}", clip(p, 48))
            } else {
                format!("ファイル編集: {}", clip(p, 48))
            }
        }
        "run_command" => {
            let c = args.get("command").and_then(|v| v.as_str()).unwrap_or("");
            if is_en {
                format!("Run command: {}", clip(c, 48))
            } else {
                format!("コマンド実行: {}", clip(c, 48))
            }
        }
        "web_search" => {
            let q = args.get("query").and_then(|v| v.as_str()).unwrap_or("");
            if is_en {
                format!("Web search: {}", clip(q, 42))
            } else {
                format!("Web 検索: {}", clip(q, 42))
            }
        }
        other => {
            if is_en {
                format!("Run tool: {}", clip(other, 32))
            } else {
                format!("ツール実行: {}", clip(other, 32))
            }
        }
    }
}

/// OpenAI 互換 Tool Calling 用スキーマ定義一覧を返す
pub fn build_openai_tool_schemas(
    has_workspace: bool,
    permission: PermissionLevel,
    web_search_enabled: bool,
) -> Vec<serde_json::Value> {
    let mut tools = vec![serde_json::json!({
        "type": "function",
        "function": {
            "name": "update_plan",
            "description": "Update the live task checklist and current activity summary shown to the user.",
            "parameters": {
                "type": "object",
                "properties": {
                    "focus": {
                        "type": "string",
                        "description": "Concise summary of what you are currently working on."
                    },
                    "steps": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "title": { "type": "string" },
                                "status": {
                                    "type": "string",
                                    "enum": ["pending", "in_progress", "done", "failed", "skipped"]
                                }
                            },
                            "required": ["title", "status"]
                        }
                    }
                },
                "required": ["steps"]
            }
        }
    })];
    if has_workspace {
        tools.push(serde_json::json!({
            "type": "function",
            "function": {
                "name": "list_files",
                "description": "List all files inside the active project workspace directory. Prefer this tool over run_command for listing files.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "subdir": {
                            "type": "string",
                            "description": "Optional relative subdirectory inside workspace (omit or pass empty string for workspace root)."
                        }
                    }
                }
            }
        }));
        tools.push(serde_json::json!({
            "type": "function",
            "function": {
                "name": "read_file",
                "description": "Read a text/code file inside the active project workspace (relative path).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Relative path inside workspace" }
                    },
                    "required": ["path"]
                }
            }
        }));
        tools.push(serde_json::json!({
            "type": "function",
            "function": {
                "name": "search_files",
                "description": "Search text across files in the active project workspace.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "query": { "type": "string", "description": "Substring to search for" }
                    },
                    "required": ["query"]
                }
            }
        }));
        if matches!(
            permission,
            PermissionLevel::AutoReview | PermissionLevel::AllowAll
        ) {
            tools.push(serde_json::json!({
                "type": "function",
                "function": {
                    "name": "write_file",
                    "description": "Create or overwrite a file inside the active project workspace.",
                    "parameters": {
                        "type": "object",
                        "properties": {
                            "path": { "type": "string" },
                            "content": { "type": "string" }
                        },
                        "required": ["path", "content"]
                    }
                }
            }));
        }
    }

    if matches!(
        permission,
        PermissionLevel::Ask | PermissionLevel::AutoReview | PermissionLevel::AllowAll
    ) {
        #[cfg(windows)]
        let run_cmd_desc = "Execute a Windows PowerShell 5.1 command (use PowerShell cmdlets such as Get-ChildItem, Test-Path, Get-ItemProperty; do NOT use Linux flags like 'ls -la' or 'grep'). Commands requiring approval will prompt the user interactively.";
        #[cfg(not(windows))]
        let run_cmd_desc = "Execute a POSIX sh command. Commands requiring approval will prompt the user interactively.";

        tools.push(serde_json::json!({
            "type": "function",
            "function": {
                "name": "run_command",
                "description": run_cmd_desc,
                "parameters": {
                    "type": "object",
                    "properties": {
                        "command": { "type": "string" }
                    },
                    "required": ["command"]
                }
            }
        }));
    }

    if web_search_enabled {
        tools.push(serde_json::json!({
            "type": "function",
            "function": {
                "name": "web_search",
                "description": "Search the public web for up-to-date information.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "query": { "type": "string" }
                    },
                    "required": ["query"]
                }
            }
        }));
    }

    tools
}
