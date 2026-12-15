use crate::config::{validate_and_normalize_api_url, ModelParams, PermissionLevel};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

/// v2-3 学習時（85% 主系 `SYS_ROUTER_V2`・Held-out 96.7% [58/60] 達成）と完全同一のルーター用システムプロンプト
pub const ROUTER_SYSTEM_PROMPT: &str = concat!(
    r#"あなたはllm-desktopの意図ルーターです。入力を次の4クラスに分類し、{"route":"chat"|"code"|"rag"|"agent"}のJSONのみを1行で出力してください。"#,
    "\n- chat: 一般会話、挨拶、知識質問、言い換え、文章作成、アイデア相談",
    "\n- code: コード実装、バグ修正、SQL/正規表現/コマンド文例の作成、設計・リファクタ相談",
    "\n- rag: 保存済みPDF、議事録、仕様書、マニュアル、社内Wiki、Obsidian等の手元文書の検索・参照・引用",
    "\n- agent: コマンド実行、テスト/ビルド実行、ファイル作成・編集・削除、Git操作、Web検索・外部取得、予定登録等の実アクション"
);

/// ルーターへ渡すユーザー入力の最大文字数（UTF-8 文字境界安全に切詰め）
pub const ROUTER_INPUT_MAX_CHARS: usize = 512;

/// ルータータイムアウト許容範囲 (ms)
pub const ROUTER_TIMEOUT_MIN_MS: u64 = 200;
pub const ROUTER_TIMEOUT_MAX_MS: u64 = 10_000;

/// ルーター応答 JSON の最大許容バイト数（異常応答による OOM 防止）
const MAX_ROUTER_RESPONSE_BYTES: usize = 64 * 1024;

fn default_router_api_url() -> String {
    "http://127.0.0.1:1236".to_string()
}

fn default_router_model() -> String {
    "noahs-ark-router-126m".to_string()
}

fn default_router_timeout_ms() -> u64 {
    1500
}

fn default_router_code_dry_multiplier() -> f32 {
    0.8
}

fn default_true() -> bool {
    true
}

/// Auto-Router 設定（後方互換のため AppConfig へ #[serde(default)] で追加）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AutoRouterConfig {
    /// オプトイン（初期値 false）
    #[serde(default)]
    pub enabled: bool,
    /// ルーターサーバー URL（既定 http://127.0.0.1:1236）
    #[serde(default = "default_router_api_url")]
    pub api_url: String,
    /// ルーターモデルエイリアス（既定 noahs-ark-router-126m）
    #[serde(default = "default_router_model")]
    pub model: String,
    /// 分類タイムアウト ms（200..=10000、既定 1500）
    #[serde(default = "default_router_timeout_ms")]
    pub timeout_ms: u64,
    /// `code` 判定時に当該ターンのみ適用する DRY multiplier（既定 0.8）
    #[serde(default = "default_router_code_dry_multiplier")]
    pub code_dry_multiplier: f32,
    /// `rag` 判定時にチャンク存在時のみ当該ターンで RAG を自動適用するか（既定 true）
    #[serde(default = "default_true")]
    pub auto_enable_rag: bool,
    /// `agent` 判定時に Workspace 紐付け済みなら当該ターンで Agent を自動適用するか（既定 true）
    #[serde(default = "default_true")]
    pub auto_enable_agent: bool,
}

impl Default for AutoRouterConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            api_url: default_router_api_url(),
            model: default_router_model(),
            timeout_ms: default_router_timeout_ms(),
            code_dry_multiplier: default_router_code_dry_multiplier(),
            auto_enable_rag: true,
            auto_enable_agent: true,
        }
    }
}

impl AutoRouterConfig {
    /// 設定値を検証し、正規化済みコピーを返す
    pub fn validate_and_normalize(&self) -> Result<Self, String> {
        let normalized_url = validate_and_normalize_api_url(&self.api_url)?;
        if !(ROUTER_TIMEOUT_MIN_MS..=ROUTER_TIMEOUT_MAX_MS).contains(&self.timeout_ms) {
            return Err(format!(
                "router.timeoutMs must be in {}..={}",
                ROUTER_TIMEOUT_MIN_MS, ROUTER_TIMEOUT_MAX_MS
            ));
        }
        if !self.code_dry_multiplier.is_finite() || !(0.0..=5.0).contains(&self.code_dry_multiplier)
        {
            return Err("router.codeDryMultiplier must be in 0.0..=5.0".to_string());
        }
        let model = self.model.trim().to_string();
        if model.len() > 256 {
            return Err("router.model is too long (max 256 chars)".to_string());
        }
        Ok(Self {
            enabled: self.enabled,
            api_url: normalized_url,
            model,
            timeout_ms: self.timeout_ms,
            code_dry_multiplier: self.code_dry_multiplier,
            auto_enable_rag: self.auto_enable_rag,
            auto_enable_agent: self.auto_enable_agent,
        })
    }
}

/// 意図ルーター 4 クラス + 安全フォールバック
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RouteClass {
    Chat,
    Code,
    Rag,
    Agent,
    Fallback,
}

impl RouteClass {
    pub fn as_str(&self) -> &'static str {
        match self {
            RouteClass::Chat => "chat",
            RouteClass::Code => "code",
            RouteClass::Rag => "rag",
            RouteClass::Agent => "agent",
            RouteClass::Fallback => "fallback",
        }
    }
}

/// 意図分類の内部結果（失敗時もエラー終了せず Fallback へ安全着地）
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RouteOutcome {
    Classified {
        route: RouteClass,
        latency_ms: u64,
        raw_output: String,
    },
    Fallback {
        reason: String,
        latency_ms: u64,
        raw_output: Option<String>,
    },
}

/// アシスタント応答へ紐づけて UI 表示・SQLite 永続化するルーティング判定記録
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RouteDecision {
    pub route: RouteClass,
    pub latency_ms: u64,
    #[serde(default)]
    pub applied_overrides: Vec<String>,
    #[serde(default)]
    pub fallback_reason: Option<String>,
}

/// 設定画面「ルーター疎通＆分類テスト」IPC の結果
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RouterTestResult {
    pub ok: bool,
    pub route: RouteClass,
    pub latency_ms: u64,
    pub raw_output: Option<String>,
    pub error: Option<String>,
}

/// ターン限定オーバーライドの追加実行アクション
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TurnOverrideActions {
    pub trigger_rag_search: bool,
    pub inject_agent_prompt: bool,
}

/// UTF-8 文字境界を保ち、長文は冒頭と末尾を残して512文字以内に縮める。
/// 末尾に書かれた直接の依頼がルーティング対象から落ちるのを防ぐ。
pub fn truncate_router_input(input: &str) -> String {
    let trimmed = input.trim();
    let char_count = trimmed.chars().count();
    if char_count <= ROUTER_INPUT_MAX_CHARS {
        return trimmed.to_string();
    }

    let marker = "\n…\n";
    let marker_len = marker.chars().count();
    let prefix_len = (ROUTER_INPUT_MAX_CHARS - marker_len) / 2;
    let suffix_len = ROUTER_INPUT_MAX_CHARS - marker_len - prefix_len;
    let prefix: String = trimmed.chars().take(prefix_len).collect();
    let suffix: String = trimmed.chars().skip(char_count - suffix_len).collect();
    format!("{prefix}{marker}{suffix}")
}

/// `composePromptWithAttachments` が先頭へ付加した `### Attached File:` / `### Attached Video:` ブロックを除去し、
/// ユーザー本来の指示文（末尾側）を優先抽出して UTF-8 安全に 512 文字へ切詰める。
/// 添付ファイルのみで本文が空の場合はファイル名一覧の短い要約へフォールバックする。
pub fn extract_router_query(input: &str) -> String {
    let trimmed = input.trim();
    if !trimmed.contains("### Attached ") {
        return truncate_router_input(trimmed);
    }

    let lines: Vec<&str> = trimmed.lines().collect();
    let mut i = 0usize;
    let mut user_lines: Vec<&str> = Vec::new();
    let mut attached_names: Vec<&str> = Vec::new();

    while i < lines.len() {
        let line = lines[i];
        if let Some(name) = line
            .strip_prefix("### Attached File: ")
            .or_else(|| line.strip_prefix("### Attached Video: "))
        {
            if attached_names.len() < 3 {
                attached_names.push(name.trim());
            }
            i += 1;
            if i < lines.len() {
                let next_trimmed = lines[i].trim_start();
                let backtick_count = next_trimmed.bytes().take_while(|&b| b == b'`').count();
                if backtick_count >= 3 {
                    // 任意長バッククォートフェンスの終端までスキップ
                    i += 1;
                    while i < lines.len() {
                        let closing = lines[i].trim();
                        if closing.len() >= backtick_count
                            && closing.bytes().all(|b| b == b'`')
                        {
                            i += 1;
                            break;
                        }
                        i += 1;
                    }
                    continue;
                }
            }
            // フェンスなし（動画/バイナリメタデータ）は次の空行までスキップ
            while i < lines.len() && !lines[i].trim().is_empty() {
                i += 1;
            }
            continue;
        }
        user_lines.push(line);
        i += 1;
    }

    let extracted = user_lines.join("\n").trim().to_string();
    if !extracted.is_empty() {
        truncate_router_input(&extracted)
    } else if !attached_names.is_empty() {
        truncate_router_input(&format!(
            "添付ファイル ({}) の内容を確認して",
            attached_names.join(", ")
        ))
    } else {
        truncate_router_input(trimmed)
    }
}

/// Vision 画像のみ送信（テキスト空）や動画フレームのみでユーザー指示文が存在しない場合に
/// 無駄なルーター呼び出しをスキップするための判定ヘルパー
pub fn has_meaningful_router_text(input: &str, has_images: bool) -> bool {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return false;
    }
    if !has_images {
        return true;
    }
    // 画像/動画フレーム添付時は、添付メタデータブロックを除いたユーザー自身の質問文がある場合のみルーティングする
    if !trimmed.contains("### Attached ") {
        return true;
    }
    let lines: Vec<&str> = trimmed.lines().collect();
    let mut i = 0usize;
    while i < lines.len() {
        let line = lines[i];
        if line.starts_with("### Attached File: ") || line.starts_with("### Attached Video: ") {
            i += 1;
            if i < lines.len() {
                let next_trimmed = lines[i].trim_start();
                let backtick_count = next_trimmed.bytes().take_while(|&b| b == b'`').count();
                if backtick_count >= 3 {
                    i += 1;
                    while i < lines.len() {
                        let closing = lines[i].trim();
                        if closing.len() >= backtick_count && closing.bytes().all(|b| b == b'`') {
                            i += 1;
                            break;
                        }
                        i += 1;
                    }
                    continue;
                }
            }
            while i < lines.len() && !lines[i].trim().is_empty() {
                i += 1;
            }
            continue;
        }
        if !line.trim().is_empty() {
            return true;
        }
        i += 1;
    }
    false
}

/// 厳密 4 値ホワイトリスト JSON パーサ（`{"route":"chat"|"code"|"rag"|"agent"}` のみ受理）
pub fn parse_strict_route_json(raw: &str) -> Result<RouteClass, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Empty router response".to_string());
    }
    let val: serde_json::Value = serde_json::from_str(trimmed)
        .map_err(|e| format!("Invalid router JSON: {}", e))?;
    let obj = val
        .as_object()
        .ok_or_else(|| "Router response is not a JSON object".to_string())?;
    if obj.len() != 1 {
        return Err("Router JSON must contain only the 'route' key".to_string());
    }
    let route_str = obj
        .get("route")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "Missing or non-string 'route' field".to_string())?;
    match route_str {
        "chat" => Ok(RouteClass::Chat),
        "code" => Ok(RouteClass::Code),
        "rag" => Ok(RouteClass::Rag),
        "agent" => Ok(RouteClass::Agent),
        other => Err(format!("Unknown route value: {}", other)),
    }
}

/// リダイレクト禁止・ループバックプロキシバイパス付き専用ルーター HTTP クライアントを構築する
pub fn build_router_http_client() -> reqwest::Client {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .build()
        .unwrap_or_else(|_| reqwest::Client::new())
}

/// ルーターサーバーへ意図分類を問い合わせる。
///
/// セキュリティ強制:
/// - `validate_and_normalize_api_url` で SSRF/不正 URL を拒否
/// - `reqwest::redirect::Policy::none()` クライアントを使用
/// - メイン設定の `api_key`（Bearer）は引数にすら受け取らず絶対に送信しない
/// - 接続不能・タイムアウト・不正 JSON・未知値はすべて `RouteOutcome::Fallback` へ安全フォールバック
pub async fn classify_intent(
    client: &reqwest::Client,
    cfg: &AutoRouterConfig,
    user_input: &str,
) -> RouteOutcome {
    let started = Instant::now();
    let elapsed = || started.elapsed().as_millis() as u64;

    let normalized_url = match validate_and_normalize_api_url(&cfg.api_url) {
        Ok(u) => u,
        Err(err) => {
            return RouteOutcome::Fallback {
                reason: format!("Invalid router URL: {}", err),
                latency_ms: elapsed(),
                raw_output: None,
            };
        }
    };

    let truncated = extract_router_query(user_input);
    if truncated.is_empty() {
        return RouteOutcome::Fallback {
            reason: "Empty user input".to_string(),
            latency_ms: elapsed(),
            raw_output: None,
        };
    }

    let model = if cfg.model.trim().is_empty() {
        default_router_model()
    } else {
        cfg.model.trim().to_string()
    };

    let endpoint = format!("{}/v1/chat/completions", normalized_url);
    let timeout_ms = cfg
        .timeout_ms
        .clamp(ROUTER_TIMEOUT_MIN_MS, ROUTER_TIMEOUT_MAX_MS);

    let payload = serde_json::json!({
        "model": model,
        "messages": [
            { "role": "system", "content": ROUTER_SYSTEM_PROMPT },
            { "role": "user", "content": truncated }
        ],
        "temperature": 0.0,
        "max_tokens": 24,
        "stream": false
    });

    // Authorization ヘッダは一切付与しない（メイン設定の api_key 漏洩を型レベルで防止）
    let req_fut = async {
        let resp = client
            .post(&endpoint)
            .json(&payload)
            .send()
            .await
            .map_err(|e| format!("Router request failed: {}", e))?;

        let status = resp.status();
        if !status.is_success() {
            return Err(format!("Router HTTP {}", status.as_u16()));
        }

        if let Some(len) = resp.content_length() {
            if len > MAX_ROUTER_RESPONSE_BYTES as u64 {
                return Err("Router response exceeded 64 KiB limit".to_string());
            }
        }

        let bytes = resp
            .bytes()
            .await
            .map_err(|e| format!("Router read error: {}", e))?;
        if bytes.len() > MAX_ROUTER_RESPONSE_BYTES {
            return Err("Router response exceeded 64 KiB limit".to_string());
        }

        let body: serde_json::Value = serde_json::from_slice(&bytes)
            .map_err(|e| format!("Router envelope JSON error: {}", e))?;

        let content = body
            .get("choices")
            .and_then(|c| c.get(0))
            .and_then(|c| c.get("message"))
            .and_then(|m| m.get("content"))
            .and_then(|s| s.as_str())
            .ok_or_else(|| "Router response missing choices[0].message.content".to_string())?;

        Ok::<String, String>(content.to_string())
    };

    match tokio::time::timeout(Duration::from_millis(timeout_ms), req_fut).await {
        Ok(Ok(raw_content)) => match parse_strict_route_json(&raw_content) {
            Ok(route) => RouteOutcome::Classified {
                route,
                latency_ms: elapsed(),
                raw_output: raw_content.trim().to_string(),
            },
            Err(reason) => RouteOutcome::Fallback {
                reason,
                latency_ms: elapsed(),
                raw_output: Some(raw_content.trim().to_string()),
            },
        },
        Ok(Err(reason)) => RouteOutcome::Fallback {
            reason,
            latency_ms: elapsed(),
            raw_output: None,
        },
        Err(_) => RouteOutcome::Fallback {
            reason: format!("Router timeout after {}ms", timeout_ms),
            latency_ms: elapsed(),
            raw_output: None,
        },
    }
}

/// 設定画面からの「ルーター疎通＆分類テスト」実行ヘルパー
pub async fn run_router_connection_test(
    client: &reqwest::Client,
    cfg: &AutoRouterConfig,
    sample_prompt: &str,
) -> RouterTestResult {
    let prompt = if sample_prompt.trim().is_empty() {
        "RustでVecの合計を求める関数を書いて"
    } else {
        sample_prompt
    };
    match classify_intent(client, cfg, prompt).await {
        RouteOutcome::Classified {
            route,
            latency_ms,
            raw_output,
        } => RouterTestResult {
            ok: true,
            route,
            latency_ms,
            raw_output: Some(raw_output),
            error: None,
        },
        RouteOutcome::Fallback {
            reason,
            latency_ms,
            raw_output,
        } => RouterTestResult {
            ok: false,
            route: RouteClass::Fallback,
            latency_ms,
            raw_output,
            error: Some(reason),
        },
    }
}

/// 分類結果を「その 1 ターン限りの実効設定」へ反映する純粋関数。
///
/// セキュリティ不変条件:
/// - 保存済み `AppConfig` は一切書き換えない（ローカルコピーのみ変更）
/// - `permission_level` は値渡し不変であり、どのルートでも絶対に昇格しない
/// - `agent` は Workspace が紐付け済みのときのみ有効化する
/// - `rag` はチャンクが 1 件以上登録されているときのみ検索を実行する
#[allow(clippy::too_many_arguments)]
pub fn apply_route_overrides(
    cfg: &AutoRouterConfig,
    outcome: &RouteOutcome,
    params: &mut ModelParams,
    agent_mode: &mut bool,
    rag_already_enabled: bool,
    has_rag_chunks: bool,
    workspace_dir: &str,
    _permission_level: PermissionLevel,
) -> (RouteDecision, TurnOverrideActions) {
    let mut actions = TurnOverrideActions::default();
    let mut applied_overrides = Vec::new();

    match outcome {
        RouteOutcome::Classified {
            route, latency_ms, ..
        } => {
            match route {
                RouteClass::Chat => {
                    // 通常応答設定をそのまま維持（DRY 強制なし）
                }
                RouteClass::Code => {
                    // ユーザーが手動で有効な DRY multiplier を設定済みの場合は弱めず尊重する
                    let existing_dry = params.dry_multiplier.unwrap_or(0.0);
                    if existing_dry <= 0.0
                        && cfg.code_dry_multiplier > 0.0
                        && cfg.code_dry_multiplier.is_finite()
                    {
                        let dry = f64::from(cfg.code_dry_multiplier);
                        params.dry_multiplier = Some(dry);
                        if params.dry_base.is_none() {
                            params.dry_base = Some(1.75);
                        }
                        if params.dry_allowed_length.is_none() {
                            params.dry_allowed_length = Some(2);
                        }
                        applied_overrides.push(format_dry_label(cfg.code_dry_multiplier));
                    }
                }
                RouteClass::Rag => {
                    if cfg.auto_enable_rag && !rag_already_enabled && has_rag_chunks {
                        actions.trigger_rag_search = true;
                        applied_overrides.push("RAG".to_string());
                    }
                }
                RouteClass::Agent => {
                    if cfg.auto_enable_agent && !workspace_dir.trim().is_empty() && !*agent_mode {
                        *agent_mode = true;
                        actions.inject_agent_prompt = true;
                        applied_overrides.push("Agent".to_string());
                    }
                }
                RouteClass::Fallback => {}
            }

            (
                RouteDecision {
                    route: *route,
                    latency_ms: *latency_ms,
                    applied_overrides,
                    fallback_reason: None,
                },
                actions,
            )
        }
        RouteOutcome::Fallback {
            reason, latency_ms, ..
        } => (
            RouteDecision {
                route: RouteClass::Fallback,
                latency_ms: *latency_ms,
                applied_overrides,
                fallback_reason: Some(reason.clone()),
            },
            actions,
        ),
    }
}

fn format_dry_label(v: f32) -> String {
    let s = format!("{:.2}", v);
    let trimmed = s.trim_end_matches('0').trim_end_matches('.');
    format!("DRY {}", trimmed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn spawn_mock_router_server(
        status_line: &'static str,
        body: String,
        delay_ms: u64,
        captured_headers: Arc<Mutex<Vec<String>>>,
        captured_body: Arc<Mutex<String>>,
    ) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            if let Ok((mut socket, _)) = listener.accept().await {
                let mut buf = vec![0u8; 16384];
                let n = socket.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                if let Some((head, req_body)) = req.split_once("\r\n\r\n") {
                    *captured_headers.lock().unwrap() =
                        head.lines().map(|l| l.to_string()).collect();
                    *captured_body.lock().unwrap() = req_body.to_string();
                }
                if delay_ms > 0 {
                    tokio::time::sleep(Duration::from_millis(delay_ms)).await;
                }
                let resp = format!(
                    "HTTP/1.1 {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    status_line,
                    body.len(),
                    body
                );
                let _ = socket.write_all(resp.as_bytes()).await;
            }
        });
        format!("http://127.0.0.1:{}", addr.port())
    }

    #[test]
    fn strict_route_json_parser_accepts_only_4_whitelisted_routes() {
        assert_eq!(
            parse_strict_route_json(r#"{"route":"chat"}"#).unwrap(),
            RouteClass::Chat
        );
        assert_eq!(
            parse_strict_route_json("  {\"route\": \"code\"}\n").unwrap(),
            RouteClass::Code
        );
        assert_eq!(
            parse_strict_route_json(r#"{"route":"rag"}"#).unwrap(),
            RouteClass::Rag
        );
        assert_eq!(
            parse_strict_route_json(r#"{"route":"agent"}"#).unwrap(),
            RouteClass::Agent
        );

        // 不正値・余計なキー・壊れた JSON・マークダウン囲みはすべて拒否
        assert!(parse_strict_route_json(r#"{"route":"shell"}"#).is_err());
        assert!(parse_strict_route_json(r#"{"route":"fallback"}"#).is_err());
        assert!(parse_strict_route_json(r#"{"route":"code","extra":1}"#).is_err());
        assert!(parse_strict_route_json("```json\n{\"route\":\"code\"}\n```").is_err());
        assert!(parse_strict_route_json("not json").is_err());
        assert!(parse_strict_route_json("").is_err());
    }

    #[test]
    fn truncate_router_input_is_utf8_safe_at_512_chars() {
        let jp = "あいうえお".repeat(150); // 750 Japanese chars (2250 bytes)
        let truncated = truncate_router_input(&jp);
        assert_eq!(truncated.chars().count(), ROUTER_INPUT_MAX_CHARS);
        assert!(truncated.is_char_boundary(truncated.len()));
        assert!(truncated.starts_with("あいうえお"));
        assert!(truncated.ends_with("あいうえお"));
        assert!(truncated.contains("\n…\n"));
    }

    #[test]
    fn truncate_router_input_preserves_long_request_at_the_end() {
        let long = format!(
            "{}最後の依頼: ファイルを修正してください",
            "前置き ".repeat(200)
        );
        let truncated = truncate_router_input(&long);
        assert_eq!(truncated.chars().count(), ROUTER_INPUT_MAX_CHARS);
        assert!(truncated.ends_with("最後の依頼: ファイルを修正してください"));
    }

    #[test]
    fn extract_router_query_strips_attached_files_and_keeps_user_prompt() {
        let msg = format!(
            "### Attached File: spec.md\n````markdown\n{}```\n````\n\n### Attached File: app.bin\nBinary File Metadata\nName: app.bin\nSize: 12 KB\n\nこのファイルのバグを直してRustコードを書いてください",
            "# Spec\nTimeout is 1500ms.\n".repeat(30)
        );
        let q = extract_router_query(&msg);
        assert_eq!(q, "このファイルのバグを直してRustコードを書いてください");

        // 添付ファイルのみで本文が空の場合はファイル名要約へフォールバック
        let only_file = "### Attached File: main.rs\n```rust\nfn main() {}\n```";
        let q2 = extract_router_query(only_file);
        assert!(q2.contains("main.rs"));
    }

    #[test]
    fn apply_route_overrides_preserves_explicit_user_dry_multiplier() {
        let cfg = AutoRouterConfig::default();
        let mut params = ModelParams {
            dry_multiplier: Some(1.2),
            ..ModelParams::default()
        };
        let mut agent = false;
        let outcome = RouteOutcome::Classified {
            route: RouteClass::Code,
            latency_ms: 20,
            raw_output: r#"{"route":"code"}"#.to_string(),
        };
        let (dec, _) = apply_route_overrides(
            &cfg,
            &outcome,
            &mut params,
            &mut agent,
            false,
            false,
            "",
            PermissionLevel::Off,
        );
        assert_eq!(params.dry_multiplier, Some(1.2));
        assert!(dec.applied_overrides.is_empty());
    }

    #[test]
    fn vision_image_only_skips_router_while_image_with_question_routes() {
        // 画像のみ（テキスト空・空白のみ）はルーター呼出をスキップ
        assert!(!has_meaningful_router_text("", true));
        assert!(!has_meaningful_router_text("   \n  ", true));
        // 動画キーフレーム添付＋質問なしもスキップ
        let video_only = "### Attached Video: demo.mp4\nDuration: 5.2s\nExtracted 4 keyframes";
        assert!(!has_meaningful_router_text(video_only, true));
        // 画像＋質問ありは通常どおりルーティング対象
        assert!(has_meaningful_router_text("このエラー画面の原因を教えて", true));
        let video_with_q = format!("{}\n\nこの動画のバグ箇所をコードで修正して", video_only);
        assert!(has_meaningful_router_text(&video_with_q, true));
        assert_eq!(
            extract_router_query(&video_with_q),
            "この動画のバグ箇所をコードで修正して"
        );
    }

    #[test]
    fn router_config_validation_blocks_ssrf_and_invalid_bounds() {
        let mut cfg = AutoRouterConfig::default();
        assert!(cfg.validate_and_normalize().is_ok());

        cfg.api_url = "http://169.254.169.254".to_string();
        assert!(cfg.validate_and_normalize().is_err());

        cfg.api_url = "file:///etc/passwd".to_string();
        assert!(cfg.validate_and_normalize().is_err());

        cfg.api_url = "http://127.0.0.1:1236".to_string();
        cfg.timeout_ms = 50;
        assert!(cfg.validate_and_normalize().is_err());
        cfg.timeout_ms = 20_000;
        assert!(cfg.validate_and_normalize().is_err());

        cfg.timeout_ms = 1500;
        cfg.code_dry_multiplier = f32::NAN;
        assert!(cfg.validate_and_normalize().is_err());
    }

    #[test]
    fn apply_route_overrides_enforces_turn_only_and_security_invariants() {
        let cfg = AutoRouterConfig::default();

        // 1. code: DRY 0.8 + dry_base 1.75 + dry_allowed_length 2
        let mut params = ModelParams::default();
        let mut agent = false;
        let outcome = RouteOutcome::Classified {
            route: RouteClass::Code,
            latency_ms: 18,
            raw_output: r#"{"route":"code"}"#.to_string(),
        };
        let (dec, act) = apply_route_overrides(
            &cfg,
            &outcome,
            &mut params,
            &mut agent,
            false,
            true,
            "C:\\work",
            PermissionLevel::Off,
        );
        assert_eq!(dec.route, RouteClass::Code);
        assert_eq!(dec.applied_overrides, vec!["DRY 0.8".to_string()]);
        assert!((params.dry_multiplier.unwrap() - 0.8).abs() < 1e-5);
        assert_eq!(params.dry_base, Some(1.75));
        assert_eq!(params.dry_allowed_length, Some(2));
        assert!(!agent);
        assert!(!act.trigger_rag_search);

        // 2. rag: チャンク 0 件なら RAG 無効のまま
        let mut params2 = ModelParams::default();
        let mut agent2 = false;
        let rag_out = RouteOutcome::Classified {
            route: RouteClass::Rag,
            latency_ms: 15,
            raw_output: r#"{"route":"rag"}"#.to_string(),
        };
        let (dec_no_chunks, act_no_chunks) = apply_route_overrides(
            &cfg,
            &rag_out,
            &mut params2,
            &mut agent2,
            false,
            false,
            "C:\\work",
            PermissionLevel::Off,
        );
        assert!(!act_no_chunks.trigger_rag_search);
        assert!(dec_no_chunks.applied_overrides.is_empty());

        // チャンク有りなら RAG 発動
        let (dec_rag, act_rag) = apply_route_overrides(
            &cfg,
            &rag_out,
            &mut params2,
            &mut agent2,
            false,
            true,
            "C:\\work",
            PermissionLevel::Off,
        );
        assert!(act_rag.trigger_rag_search);
        assert_eq!(dec_rag.applied_overrides, vec!["RAG".to_string()]);

        // 3. agent: Workspace 空なら有効化しない。Workspace 有りなら有効化するが permission_level は一切昇格しない
        let mut params3 = ModelParams::default();
        let mut agent3 = false;
        let agent_out = RouteOutcome::Classified {
            route: RouteClass::Agent,
            latency_ms: 21,
            raw_output: r#"{"route":"agent"}"#.to_string(),
        };
        let perm = PermissionLevel::Off;
        let (dec_no_ws, act_no_ws) = apply_route_overrides(
            &cfg,
            &agent_out,
            &mut params3,
            &mut agent3,
            false,
            false,
            "   ",
            perm,
        );
        assert!(!agent3);
        assert!(!act_no_ws.inject_agent_prompt);
        assert!(dec_no_ws.applied_overrides.is_empty());

        let (dec_ws, act_ws) = apply_route_overrides(
            &cfg,
            &agent_out,
            &mut params3,
            &mut agent3,
            false,
            false,
            "C:\\work",
            perm,
        );
        assert!(agent3);
        assert!(act_ws.inject_agent_prompt);
        assert_eq!(dec_ws.applied_overrides, vec!["Agent".to_string()]);
        assert_eq!(perm, PermissionLevel::Off); // 権限昇格なし
    }

    #[tokio::test]
    async fn classify_intent_succeeds_and_never_sends_authorization_header() {
        let headers = Arc::new(Mutex::new(Vec::new()));
        let req_body = Arc::new(Mutex::new(String::new()));
        let resp_body = serde_json::json!({
            "choices": [{ "message": { "content": "{\"route\":\"code\"}" } }]
        })
        .to_string();

        let url = spawn_mock_router_server(
            "200 OK",
            resp_body,
            0,
            Arc::clone(&headers),
            Arc::clone(&req_body),
        )
        .await;

        let cfg = AutoRouterConfig {
            enabled: true,
            api_url: url,
            model: "scratch-126m-v2".to_string(),
            timeout_ms: 1500,
            ..AutoRouterConfig::default()
        };
        let client = build_router_http_client();
        let outcome = classify_intent(&client, &cfg, "Rustで配列をソートして").await;

        match outcome {
            RouteOutcome::Classified { route, .. } => assert_eq!(route, RouteClass::Code),
            other => panic!("Expected Classified(Code), got {:?}", other),
        }

        // Authorization ヘッダが絶対に含まれないことを検証
        let hdrs = headers.lock().unwrap();
        assert!(
            !hdrs
                .iter()
                .any(|h| h.to_ascii_lowercase().starts_with("authorization:")),
            "Router request MUST NOT include Authorization header: {:?}",
            *hdrs
        );

        // v2-3 学習時と完全同一のシステムプロンプト・temperature=0・max_tokens=24 を検証
        let sent: serde_json::Value = serde_json::from_str(&req_body.lock().unwrap()).unwrap();
        assert_eq!(sent["messages"][0]["content"], ROUTER_SYSTEM_PROMPT);
        assert_eq!(sent["temperature"], 0.0);
        assert_eq!(sent["max_tokens"], 24);
        assert_eq!(sent["stream"], false);
    }

    #[tokio::test]
    async fn classify_intent_falls_back_safely_on_invalid_json_unknown_route_timeout_and_refused() {
        let client = build_router_http_client();

        // 1. 不正 JSON
        let h1 = Arc::new(Mutex::new(Vec::new()));
        let b1 = Arc::new(Mutex::new(String::new()));
        let url_bad = spawn_mock_router_server(
            "200 OK",
            serde_json::json!({
                "choices": [{ "message": { "content": "invalid json" } }]
            })
            .to_string(),
            0,
            h1,
            b1,
        )
        .await;
        let cfg_bad = AutoRouterConfig {
            api_url: url_bad,
            ..AutoRouterConfig::default()
        };
        assert!(matches!(
            classify_intent(&client, &cfg_bad, "hello").await,
            RouteOutcome::Fallback { .. }
        ));

        // 2. 未知のルート値
        let h2 = Arc::new(Mutex::new(Vec::new()));
        let b2 = Arc::new(Mutex::new(String::new()));
        let url_unknown = spawn_mock_router_server(
            "200 OK",
            serde_json::json!({
                "choices": [{ "message": { "content": "{\"route\":\"admin\"}" } }]
            })
            .to_string(),
            0,
            h2,
            b2,
        )
        .await;
        let cfg_unknown = AutoRouterConfig {
            api_url: url_unknown,
            ..AutoRouterConfig::default()
        };
        assert!(matches!(
            classify_intent(&client, &cfg_unknown, "hello").await,
            RouteOutcome::Fallback { .. }
        ));

        // 3. タイムアウト (200ms 制限に対して 450ms 遅延)
        let h3 = Arc::new(Mutex::new(Vec::new()));
        let b3 = Arc::new(Mutex::new(String::new()));
        let url_slow = spawn_mock_router_server(
            "200 OK",
            serde_json::json!({
                "choices": [{ "message": { "content": "{\"route\":\"chat\"}" } }]
            })
            .to_string(),
            450,
            h3,
            b3,
        )
        .await;
        let cfg_slow = AutoRouterConfig {
            api_url: url_slow,
            timeout_ms: 200,
            ..AutoRouterConfig::default()
        };
        let slow_out = classify_intent(&client, &cfg_slow, "hello").await;
        match slow_out {
            RouteOutcome::Fallback { reason, .. } => assert!(reason.contains("timeout")),
            other => panic!("Expected timeout fallback, got {:?}", other),
        }

        // 4. SSRF URL 拒否 -> Fallback
        let cfg_ssrf = AutoRouterConfig {
            api_url: "http://169.254.169.254".to_string(),
            ..AutoRouterConfig::default()
        };
        assert!(matches!(
            classify_intent(&client, &cfg_ssrf, "hello").await,
            RouteOutcome::Fallback { .. }
        ));

        // 5. 接続不能ポート -> Fallback
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let closed_port = listener.local_addr().unwrap().port();
        drop(listener);
        let cfg_closed = AutoRouterConfig {
            api_url: format!("http://127.0.0.1:{}", closed_port),
            timeout_ms: 500,
            ..AutoRouterConfig::default()
        };
        assert!(matches!(
            classify_intent(&client, &cfg_closed, "hello").await,
            RouteOutcome::Fallback { .. }
        ));
    }
}
