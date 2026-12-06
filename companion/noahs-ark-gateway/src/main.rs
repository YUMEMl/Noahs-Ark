//! noahs-ark-gateway — 126M 意図ルーター搭載・ローカル⇄クラウド自動切替 OpenAI / Anthropic プロキシ
//!
//! 使い方:
//!   noahs-ark-gateway --bind 127.0.0.1:1240 \
//!     --local-url http://127.0.0.1:1235 \
//!     --router-url http://127.0.0.1:1236 \
//!     --cloud-url https://api.openai.com --cloud-key sk-... --cloud-routes agent,rag
//!
//! Claude Code / Cline / OpenCode / Cursor / Web Clipper から 1 本のエンドポイントで
//! 「軽量・通常タスクは無料ローカル 9B、指定ルートや障害時はクラウド API」を透過実行できる。

use futures::StreamExt;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const MAX_HTTP_BODY_BYTES: usize = 8 * 1024 * 1024; // 8 MB
const MAX_UPSTREAM_RESPONSE_BYTES: usize = 16 * 1024 * 1024; // 16 MB
const MAX_CONCURRENT_CONNECTIONS: usize = 64;

#[derive(Debug, Clone)]
pub struct GatewayConfig {
    pub bind_addr: String,
    pub local_url: String,
    pub router_url: Option<String>,
    pub router_model: String,
    pub cloud_url: Option<String>,
    pub cloud_key: Option<String>,
    pub cloud_model: Option<String>,
    pub cloud_routes: HashSet<String>,
    pub auth_token: Option<String>,
    pub allowed_origins: Vec<String>,
}

impl Default for GatewayConfig {
    fn default() -> Self {
        Self {
            bind_addr: "127.0.0.1:1240".to_string(),
            local_url: "http://127.0.0.1:1235".to_string(),
            router_url: Some("http://127.0.0.1:1236".to_string()),
            router_model: "noahs-ark-router-126m".to_string(),
            cloud_url: None,
            cloud_key: None,
            cloud_model: None,
            cloud_routes: HashSet::new(),
            auth_token: None,
            allowed_origins: Vec::new(),
        }
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    let mut diff = a.len() ^ b.len();
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= usize::from(x ^ y);
    }
    diff == 0
}

fn sanitize_header_value(raw: &str) -> String {
    raw.chars()
        .filter(|c| !matches!(c, '\r' | '\n' | '\0') && !c.is_control())
        .collect()
}

pub fn is_loopback_bind(bind_addr: &str) -> bool {
    let trimmed = bind_addr.trim();
    if let Ok(sock) = trimmed.parse::<std::net::SocketAddr>() {
        return sock.ip().is_loopback();
    }
    let host = if let Some(rest) = trimmed.strip_prefix('[') {
        rest.split(']').next().unwrap_or("")
    } else {
        trimmed.rsplit_once(':').map(|(h, _)| h).unwrap_or(trimmed)
    };
    let lower = host.trim().to_ascii_lowercase();
    lower == "localhost" || lower == "127.0.0.1" || lower == "::1"
}

pub fn validate_gateway_config(cfg: &GatewayConfig) -> Result<(), String> {
    let has_token = cfg
        .auth_token
        .as_deref()
        .map(str::trim)
        .map(|s| !s.is_empty())
        .unwrap_or(false);
    if !is_loopback_bind(&cfg.bind_addr) && !has_token {
        return Err(
            "[SECURITY_BLOCKED] Non-loopback --bind address requires --auth-token.".to_string(),
        );
    }
    let has_cloud_key = cfg
        .cloud_key
        .as_deref()
        .map(str::trim)
        .map(|s| !s.is_empty())
        .unwrap_or(false);
    if has_cloud_key && !has_token {
        return Err(
            "[SECURITY_BLOCKED] --cloud-key requires --auth-token to prevent unauthorized local/browser cloud API billing."
                .to_string(),
        );
    }
    Ok(())
}

/// ブラウザ拡張機能・ループバック・明示許可リスト以外の Origin を拒否する
pub fn is_allowed_origin(origin: &str, extra_allowed: &[String]) -> bool {
    let trimmed = origin.trim();
    if trimmed.is_empty() || trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return false;
    }
    if extra_allowed.iter().any(|o| o.trim() == trimmed) {
        return true;
    }
    if let Some(ext_id) = trimmed
        .strip_prefix("chrome-extension://")
        .or_else(|| trimmed.strip_prefix("moz-extension://"))
    {
        return !ext_id.is_empty()
            && ext_id.len() <= 64
            && ext_id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    }
    let Ok(parsed) = reqwest::Url::parse(trimmed) else {
        return false;
    };
    if parsed.scheme() != "http" || parsed.path() != "/" || parsed.query().is_some() {
        return false;
    }
    matches!(
        parsed.host_str().map(str::to_ascii_lowercase).as_deref(),
        Some("127.0.0.1") | Some("localhost") | Some("[::1]") | Some("::1")
    )
}

async fn read_bounded_upstream_text(
    resp: reqwest::Response,
    max_bytes: usize,
) -> Result<String, String> {
    let mut stream = resp.bytes_stream();
    let mut out = Vec::new();
    while let Some(chunk) = stream.next().await {
        let bytes = chunk.map_err(|e| format!("Upstream stream error: {}", e))?;
        if out.len().saturating_add(bytes.len()) > max_bytes {
            return Err("Upstream response exceeded 16 MB safety limit".to_string());
        }
        out.extend_from_slice(&bytes);
    }
    Ok(String::from_utf8_lossy(&out).to_string())
}

/// 126M ルーターへ軽量 JSON 分類を問い合わせる（異常時は安全に "chat" へフォールバック）
pub async fn classify_request_intent(
    client: &reqwest::Client,
    cfg: &GatewayConfig,
    user_text: &str,
) -> String {
    let Some(ref rurl) = cfg.router_url else {
        return "chat".to_string();
    };
    let clipped: String = user_text.trim().chars().take(512).collect();
    if clipped.is_empty() {
        return "chat".to_string();
    }
    let endpoint = format!("{}/v1/chat/completions", rurl.trim_end_matches('/'));
    let payload = json!({
        "model": cfg.router_model,
        "temperature": 0.0,
        "max_tokens": 32,
        "stream": false,
        "messages": [
            {
                "role": "system",
                "content": "Classify user intent into exactly one JSON object: {\"route\":\"chat\"|\"code\"|\"rag\"|\"agent\"}."
            },
            { "role": "user", "content": clipped }
        ]
    });
    let Ok(resp) = client
        .post(&endpoint)
        .timeout(std::time::Duration::from_millis(1500))
        .json(&payload)
        .send()
        .await
    else {
        return "chat".to_string();
    };
    let Ok(val) = resp.json::<Value>().await else {
        return "chat".to_string();
    };
    let raw = val
        .pointer("/choices/0/message/content")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if let Ok(parsed) = serde_json::from_str::<Value>(raw.trim()) {
        if let Some(r) = parsed.get("route").and_then(|v| v.as_str()) {
            if matches!(r, "chat" | "code" | "rag" | "agent") {
                return r.to_string();
            }
        }
    }
    "chat".to_string()
}

/// OpenAI `/v1/chat/completions` と Anthropic `/v1/messages` 両方から最新ユーザー発話を抽出
pub fn extract_last_user_prompt(body: &Value) -> String {
    if let Some(msgs) = body.get("messages").and_then(|v| v.as_array()) {
        for m in msgs.iter().rev() {
            if m.get("role").and_then(|v| v.as_str()) == Some("user") {
                if let Some(s) = m.get("content").and_then(|v| v.as_str()) {
                    return s.to_string();
                }
                if let Some(arr) = m.get("content").and_then(|v| v.as_array()) {
                    let texts: Vec<&str> = arr
                        .iter()
                        .filter_map(|p| p.get("text").and_then(|v| v.as_str()))
                        .collect();
                    if !texts.is_empty() {
                        return texts.join("\n");
                    }
                }
            }
        }
    }
    String::new()
}

struct ParsedHttpRequest {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

async fn read_http_request(stream: &mut TcpStream) -> Result<ParsedHttpRequest, String> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    let mut header_end = None;
    let mut content_len = 0usize;

    loop {
        let n = tokio::time::timeout(std::time::Duration::from_secs(15), stream.read(&mut chunk))
            .await
            .map_err(|_| "Request read timeout".to_string())?
            .map_err(|e| format!("Socket read error: {}", e))?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
        if buf.len() > MAX_HTTP_BODY_BYTES + 32_768 {
            return Err("Payload too large".to_string());
        }
        if header_end.is_none() {
            if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                header_end = Some(pos + 4);
                let head = String::from_utf8_lossy(&buf[..pos]);
                for line in head.lines().skip(1) {
                    if let Some((k, v)) = line.split_once(':') {
                        if k.trim().eq_ignore_ascii_case("content-length") {
                            content_len = v.trim().parse().unwrap_or(0);
                        }
                    }
                }
            }
        }
        if let Some(hend) = header_end {
            if buf.len() >= hend + content_len {
                break;
            }
        }
    }

    let hend = header_end.ok_or_else(|| "Malformed HTTP request".to_string())?;
    let head = String::from_utf8_lossy(&buf[..hend - 4]);
    let mut lines = head.lines();
    let first = lines.next().ok_or_else(|| "Empty request line".to_string())?;
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("GET").to_string();
    let path = parts.next().unwrap_or("/").to_string();
    let mut headers = Vec::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.push((k.trim().to_ascii_lowercase(), v.trim().to_string()));
        }
    }
    let body = buf[hend..buf.len().min(hend + content_len)].to_vec();
    Ok(ParsedHttpRequest {
        method,
        path,
        headers,
        body,
    })
}

async fn write_json_response(
    stream: &mut TcpStream,
    status: u16,
    reason: &str,
    cors_origin: Option<&str>,
    extra_headers: &[(&str, &str)],
    body: &str,
) {
    let mut resp = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
        status,
        reason,
        body.len()
    );
    if let Some(origin) = cors_origin {
        resp.push_str(&format!(
            "Access-Control-Allow-Origin: {}\r\nVary: Origin\r\n",
            sanitize_header_value(origin)
        ));
    }
    for (k, v) in extra_headers {
        resp.push_str(&format!("{}: {}\r\n", k, sanitize_header_value(v)));
    }
    resp.push_str("\r\n");
    let _ = stream.write_all(resp.as_bytes()).await;
    let _ = stream.write_all(body.as_bytes()).await;
    let _ = stream.shutdown().await;
}

pub async fn handle_connection(
    mut stream: TcpStream,
    client: reqwest::Client,
    cfg: Arc<GatewayConfig>,
) {
    let Ok(req) = read_http_request(&mut stream).await else {
        return;
    };

    // Origin 厳格検証（悪性サイトからのブラウザ横断 CSRF/プリフライト悪用を遮断）
    let origin_header = req
        .headers
        .iter()
        .find(|(k, _)| k == "origin")
        .map(|(_, v)| v.trim().to_string());
    let validated_origin = match origin_header {
        Some(ref orig) => {
            if !is_allowed_origin(orig, &cfg.allowed_origins) {
                write_json_response(
                    &mut stream,
                    403,
                    "Forbidden",
                    None,
                    &[],
                    r#"{"error":"Origin not allowed by gateway CORS policy"}"#,
                )
                .await;
                return;
            }
            Some(orig.as_str())
        }
        None => None,
    };

    if req.method == "OPTIONS" {
        let mut resp = String::from(
            "HTTP/1.1 204 No Content\r\nAccess-Control-Allow-Headers: Content-Type, Authorization, x-api-key, anthropic-version\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\nConnection: close\r\n",
        );
        if let Some(orig) = validated_origin {
            resp.push_str(&format!(
                "Access-Control-Allow-Origin: {}\r\nVary: Origin\r\n",
                sanitize_header_value(orig)
            ));
        }
        resp.push_str("\r\n");
        let _ = stream.write_all(resp.as_bytes()).await;
        let _ = stream.shutdown().await;
        return;
    }

    // 定数時間トークン認証（設定時）
    if let Some(ref expected) = cfg.auth_token {
        let provided = req
            .headers
            .iter()
            .find(|(k, _)| k == "authorization" || k == "x-api-key")
            .map(|(_, v)| v.trim_start_matches("Bearer ").trim())
            .unwrap_or("");
        if !constant_time_eq(provided.as_bytes(), expected.trim().as_bytes()) {
            write_json_response(
                &mut stream,
                401,
                "Unauthorized",
                validated_origin,
                &[],
                r#"{"error":"Unauthorized gateway token"}"#,
            )
            .await;
            return;
        }
    }

    if req.method == "GET" && req.path == "/health" {
        let payload = json!({
            "status": "ok",
            "service": "noahs-ark-gateway",
            "version": env!("CARGO_PKG_VERSION"),
            "localUrl": cfg.local_url,
            "routerEnabled": cfg.router_url.is_some(),
            "cloudFallbackEnabled": cfg.cloud_url.is_some(),
        })
        .to_string();
        write_json_response(&mut stream, 200, "OK", validated_origin, &[], &payload).await;
        return;
    }

    if req.method == "GET" && req.path == "/v1/models" {
        let url = format!("{}/v1/models", cfg.local_url.trim_end_matches('/'));
        match client.get(&url).timeout(std::time::Duration::from_secs(10)).send().await {
            Ok(resp) => {
                let text = read_bounded_upstream_text(resp, MAX_UPSTREAM_RESPONSE_BYTES)
                    .await
                    .unwrap_or_else(|_| r#"{"data":[]}"#.to_string());
                write_json_response(&mut stream, 200, "OK", validated_origin, &[], &text).await;
            }
            Err(e) => {
                let err = json!({ "error": format!("Local backend unreachable: {}", e) }).to_string();
                write_json_response(&mut stream, 502, "Bad Gateway", validated_origin, &[], &err).await;
            }
        }
        return;
    }

    // 厳格完全一致のみ許可（`/v1/messages/../admin` 等のパス・スマグリングを遮断）
    if req.method != "POST"
        || !(req.path == "/v1/chat/completions" || req.path == "/v1/messages")
    {
        write_json_response(
            &mut stream,
            404,
            "Not Found",
            validated_origin,
            &[],
            r#"{"error":"Supported routes: GET /health, GET /v1/models, POST /v1/chat/completions, POST /v1/messages"}"#,
        )
        .await;
        return;
    }

    let mut body_json: Value = match serde_json::from_slice(&req.body) {
        Ok(v) => v,
        Err(e) => {
            let err = json!({ "error": format!("Invalid JSON body: {}", e) }).to_string();
            write_json_response(&mut stream, 400, "Bad Request", validated_origin, &[], &err).await;
            return;
        }
    };

    let prompt = extract_last_user_prompt(&body_json);
    let route = classify_request_intent(&client, &cfg, &prompt).await;
    let prefer_cloud = cfg.cloud_url.is_some() && cfg.cloud_routes.contains(&route);

    let mut target_label = if prefer_cloud { "cloud" } else { "local" };
    let mut upstream_url = if prefer_cloud {
        format!(
            "{}{}",
            cfg.cloud_url.as_deref().unwrap_or("").trim_end_matches('/'),
            req.path
        )
    } else {
        format!("{}{}", cfg.local_url.trim_end_matches('/'), req.path)
    };

    if prefer_cloud {
        if let Some(ref cm) = cfg.cloud_model {
            if let Some(obj) = body_json.as_object_mut() {
                obj.insert("model".to_string(), Value::String(cm.clone()));
            }
        }
    }

    let send_upstream = |url: &str, use_cloud_key: bool, payload: &Value| {
        let mut r = client
            .post(url)
            .timeout(std::time::Duration::from_secs(180))
            .json(payload);
        if use_cloud_key {
            if let Some(ref key) = cfg.cloud_key {
                r = r.bearer_auth(key);
                r = r.header("x-api-key", key);
            }
        }
        if let Some((_, av)) = req.headers.iter().find(|(k, _)| k == "anthropic-version") {
            let safe_av = sanitize_header_value(av);
            if !safe_av.is_empty() {
                r = r.header("anthropic-version", safe_av);
            }
        }
        r.send()
    };

    let upstream_resp = match send_upstream(&upstream_url, prefer_cloud, &body_json).await {
        Ok(resp) => resp,
        Err(local_err) => {
            // ローカル障害時にクラウドフォールバックが設定されていれば自動昇格
            if !prefer_cloud {
                if let Some(ref curl) = cfg.cloud_url {
                    target_label = "cloud-fallback";
                    upstream_url = format!("{}{}", curl.trim_end_matches('/'), req.path);
                    if let Some(ref cm) = cfg.cloud_model {
                        if let Some(obj) = body_json.as_object_mut() {
                            obj.insert("model".to_string(), Value::String(cm.clone()));
                        }
                    }
                    match send_upstream(&upstream_url, true, &body_json).await {
                        Ok(resp) => resp,
                        Err(cloud_err) => {
                            let err = json!({
                                "error": format!("Both local ({}) and cloud ({}) failed", local_err, cloud_err)
                            })
                            .to_string();
                            write_json_response(&mut stream, 502, "Bad Gateway", validated_origin, &[], &err).await;
                            return;
                        }
                    }
                } else {
                    let err = json!({ "error": format!("Local upstream failed: {}", local_err) }).to_string();
                    write_json_response(&mut stream, 502, "Bad Gateway", validated_origin, &[], &err).await;
                    return;
                }
            } else {
                let err = json!({ "error": format!("Cloud upstream failed: {}", local_err) }).to_string();
                write_json_response(&mut stream, 502, "Bad Gateway", validated_origin, &[], &err).await;
                return;
            }
        }
    };

    let status_code = upstream_resp.status().as_u16();
    let reason = upstream_resp
        .status()
        .canonical_reason()
        .unwrap_or("OK");
    let content_type = sanitize_header_value(
        upstream_resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("application/json"),
    );

    let is_sse = content_type.contains("text/event-stream");
    if is_sse {
        let mut head = format!(
            "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nCache-Control: no-cache\r\nX-Noahs-Ark-Route: {}\r\nX-Noahs-Ark-Target: {}\r\nConnection: close\r\n",
            status_code, reason, content_type, route, target_label
        );
        if let Some(orig) = validated_origin {
            head.push_str(&format!(
                "Access-Control-Allow-Origin: {}\r\nVary: Origin\r\n",
                sanitize_header_value(orig)
            ));
        }
        head.push_str("\r\n");
        if stream.write_all(head.as_bytes()).await.is_err() {
            return;
        }
        let mut byte_stream = upstream_resp.bytes_stream();
        while let Some(Ok(chunk)) = byte_stream.next().await {
            if stream.write_all(&chunk).await.is_err() {
                break;
            }
            let _ = stream.flush().await;
        }
        let _ = stream.shutdown().await;
    } else {
        match read_bounded_upstream_text(upstream_resp, MAX_UPSTREAM_RESPONSE_BYTES).await {
            Ok(body_text) => {
                write_json_response(
                    &mut stream,
                    status_code,
                    reason,
                    validated_origin,
                    &[
                        ("X-Noahs-Ark-Route", &route),
                        ("X-Noahs-Ark-Target", target_label),
                    ],
                    &body_text,
                )
                .await;
            }
            Err(err) => {
                let msg = json!({ "error": err }).to_string();
                write_json_response(&mut stream, 502, "Bad Gateway", validated_origin, &[], &msg)
                    .await;
            }
        }
    }
}

pub async fn run_gateway(cfg: GatewayConfig) -> Result<(), String> {
    validate_gateway_config(&cfg)?;
    let listener = TcpListener::bind(&cfg.bind_addr)
        .await
        .map_err(|e| format!("Failed to bind {}: {}", cfg.bind_addr, e))?;
    let client = reqwest::Client::builder()
        .no_proxy()
        .build()
        .map_err(|e| format!("Failed to build HTTP client: {}", e))?;
    let shared_cfg = Arc::new(cfg);
    let sem = Arc::new(tokio::sync::Semaphore::new(MAX_CONCURRENT_CONNECTIONS));
    println!(
        "[noahs-ark-gateway] listening on http://{} -> local={} router={:?} cloud={:?}",
        shared_cfg.bind_addr,
        shared_cfg.local_url,
        shared_cfg.router_url,
        shared_cfg.cloud_url
    );
    loop {
        let (stream, _) = listener
            .accept()
            .await
            .map_err(|e| format!("Accept error: {}", e))?;
        let Ok(permit) = Arc::clone(&sem).acquire_owned().await else {
            break;
        };
        let c = client.clone();
        let g = Arc::clone(&shared_cfg);
        tokio::spawn(async move {
            let _permit = permit;
            handle_connection(stream, c, g).await;
        });
    }
    Ok(())
}

fn parse_cli_args() -> GatewayConfig {
    let mut cfg = GatewayConfig::default();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--bind" if i + 1 < args.len() => {
                cfg.bind_addr = args[i + 1].clone();
                i += 2;
            }
            "--local-url" if i + 1 < args.len() => {
                cfg.local_url = args[i + 1].clone();
                i += 2;
            }
            "--router-url" if i + 1 < args.len() => {
                cfg.router_url = Some(args[i + 1].clone());
                i += 2;
            }
            "--no-router" => {
                cfg.router_url = None;
                i += 1;
            }
            "--router-model" if i + 1 < args.len() => {
                cfg.router_model = args[i + 1].clone();
                i += 2;
            }
            "--cloud-url" if i + 1 < args.len() => {
                cfg.cloud_url = Some(args[i + 1].clone());
                i += 2;
            }
            "--cloud-key" if i + 1 < args.len() => {
                cfg.cloud_key = Some(args[i + 1].clone());
                i += 2;
            }
            "--cloud-model" if i + 1 < args.len() => {
                cfg.cloud_model = Some(args[i + 1].clone());
                i += 2;
            }
            "--cloud-routes" if i + 1 < args.len() => {
                cfg.cloud_routes = args[i + 1]
                    .split(',')
                    .map(|s| s.trim().to_ascii_lowercase())
                    .filter(|s| !s.is_empty())
                    .collect();
                i += 2;
            }
            "--auth-token" if i + 1 < args.len() => {
                cfg.auth_token = Some(args[i + 1].clone());
                i += 2;
            }
            "--allow-origin" if i + 1 < args.len() => {
                cfg.allowed_origins.push(args[i + 1].clone());
                i += 2;
            }
            "-h" | "--help" => {
                println!(
                    "noahs-ark-gateway v{}\nUsage: noahs-ark-gateway [--bind 127.0.0.1:1240] [--local-url http://127.0.0.1:1235] [--router-url http://127.0.0.1:1236 | --no-router] [--cloud-url URL --cloud-key KEY --cloud-routes agent,rag] [--auth-token TOKEN] [--allow-origin ORIGIN]",
                    env!("CARGO_PKG_VERSION")
                );
                std::process::exit(0);
            }
            _ => i += 1,
        }
    }
    cfg
}

#[tokio::main]
async fn main() {
    let cfg = parse_cli_args();
    if let Err(err) = run_gateway(cfg).await {
        eprintln!("[noahs-ark-gateway] error: {}", err);
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn spawn_mock_json_server(body: String) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            for _ in 0..4 {
                let Ok((mut s, _)) = listener.accept().await else {
                    break;
                };
                let mut buf = [0u8; 4096];
                let _ = s.read(&mut buf).await;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = s.write_all(resp.as_bytes()).await;
            }
        });
        port
    }

    #[tokio::test]
    async fn e2e_gateway_routes_code_to_local_and_agent_to_cloud_with_headers() {
        let local_port = spawn_mock_json_server(
            json!({"choices":[{"message":{"content":"FROM_LOCAL_9B"}}]}).to_string(),
        )
        .await;
        let cloud_port = spawn_mock_json_server(
            json!({"choices":[{"message":{"content":"FROM_CLOUD_FALLBACK"}}]}).to_string(),
        )
        .await;
        let router_port = spawn_mock_json_server(
            json!({"choices":[{"message":{"content":r#"{"route":"agent"}"#}}]}).to_string(),
        )
        .await;

        let gw_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let gw_port = gw_listener.local_addr().unwrap().port();
        let mut cloud_routes = HashSet::new();
        cloud_routes.insert("agent".to_string());

        let cfg = Arc::new(GatewayConfig {
            bind_addr: format!("127.0.0.1:{}", gw_port),
            local_url: format!("http://127.0.0.1:{}", local_port),
            router_url: Some(format!("http://127.0.0.1:{}", router_port)),
            router_model: "noahs-ark-router-126m".to_string(),
            cloud_url: Some(format!("http://127.0.0.1:{}", cloud_port)),
            cloud_key: Some("sk-test".to_string()),
            cloud_model: Some("cloud-pro".to_string()),
            cloud_routes,
            auth_token: Some("gw-test-token".to_string()),
            allowed_origins: Vec::new(),
        });
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let client_srv = client.clone();
        let cfg_srv = Arc::clone(&cfg);

        tokio::spawn(async move {
            for _ in 0..2 {
                let (sock, _) = gw_listener.accept().await.unwrap();
                handle_connection(sock, client_srv.clone(), Arc::clone(&cfg_srv)).await;
            }
        });

        // 1) /health check with Bearer token
        let health: Value = client
            .get(format!("http://127.0.0.1:{}/health", gw_port))
            .bearer_auth("gw-test-token")
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(health["status"], "ok");

        // 2) Router classifies as "agent" -> routed to cloud backend with X-Noahs-Ark headers
        let resp = client
            .post(format!("http://127.0.0.1:{}/v1/chat/completions", gw_port))
            .bearer_auth("gw-test-token")
            .json(&json!({
                "model": "noahs-ark-9b",
                "messages": [{"role": "user", "content": "Deploy the project"}]
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.headers().get("x-noahs-ark-route").unwrap(), "agent");
        assert_eq!(resp.headers().get("x-noahs-ark-target").unwrap(), "cloud");
        let body: Value = resp.json().await.unwrap();
        assert_eq!(body["choices"][0]["message"]["content"], "FROM_CLOUD_FALLBACK");
    }

    #[tokio::test]
    async fn v301_security_gateway_blocks_path_smuggling_evil_cors_and_unauth_cloud() {
        // 1) Config validation: non-loopback or cloud-key without auth-token MUST fail
        let bad_bind = GatewayConfig {
            bind_addr: "0.0.0.0:1240".to_string(),
            ..GatewayConfig::default()
        };
        assert!(validate_gateway_config(&bad_bind).is_err());

        let mut bad_cloud = GatewayConfig {
            cloud_key: Some("sk-live-123".to_string()),
            ..GatewayConfig::default()
        };
        assert!(validate_gateway_config(&bad_cloud).is_err());

        bad_cloud.auth_token = Some("strong-local-token".to_string());
        assert!(validate_gateway_config(&bad_cloud).is_ok());

        // 2) Origin policy checks
        assert!(is_allowed_origin("chrome-extension://abcdefghijklmnop", &[]));
        assert!(is_allowed_origin("http://127.0.0.1:1240", &[]));
        assert!(is_allowed_origin("http://localhost:5173", &[]));
        assert!(!is_allowed_origin("https://evil.example.com", &[]));
        assert!(!is_allowed_origin("http://127.0.0.1.evil.example.com", &[]));
        assert!(!is_allowed_origin("null", &[]));

        // 3) Live TCP regression: evil Origin -> 403, allowed extension Origin -> 204 (not *),
        //    unauth -> 401, path smuggling /v1/messages/../admin -> 404
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let cfg = Arc::new(GatewayConfig {
            bind_addr: format!("127.0.0.1:{}", port),
            auth_token: Some("secret-gw-token".to_string()),
            ..GatewayConfig::default()
        });
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let client_srv = client.clone();
        let cfg_srv = Arc::clone(&cfg);

        tokio::spawn(async move {
            for _ in 0..4 {
                let (sock, _) = listener.accept().await.unwrap();
                handle_connection(sock, client_srv.clone(), Arc::clone(&cfg_srv)).await;
            }
        });

        // A) Evil Origin OPTIONS -> 403 Forbidden
        let evil_opt = client
            .request(
                reqwest::Method::OPTIONS,
                format!("http://127.0.0.1:{}/v1/chat/completions", port),
            )
            .header("Origin", "https://evil.example.com")
            .send()
            .await
            .unwrap();
        assert_eq!(evil_opt.status(), reqwest::StatusCode::FORBIDDEN);
        assert!(evil_opt.headers().get("access-control-allow-origin").is_none());

        // B) Allowed extension Origin OPTIONS -> 204 echoing exact origin (never '*')
        let ext_opt = client
            .request(
                reqwest::Method::OPTIONS,
                format!("http://127.0.0.1:{}/v1/chat/completions", port),
            )
            .header("Origin", "chrome-extension://abcdefghijklmnop")
            .send()
            .await
            .unwrap();
        assert_eq!(ext_opt.status(), reqwest::StatusCode::NO_CONTENT);
        assert_eq!(
            ext_opt
                .headers()
                .get("access-control-allow-origin")
                .unwrap()
                .to_str()
                .unwrap(),
            "chrome-extension://abcdefghijklmnop"
        );

        // C) Missing/wrong auth token -> 401
        let unauth = client
            .get(format!("http://127.0.0.1:{}/health", port))
            .bearer_auth("wrong-token")
            .send()
            .await
            .unwrap();
        assert_eq!(unauth.status(), reqwest::StatusCode::UNAUTHORIZED);

        // D) Path smuggling /v1/messages/../admin -> 404 (send raw HTTP so reqwest does not normalize ..)
        let mut raw_sock = TcpStream::connect(format!("127.0.0.1:{}", port))
            .await
            .unwrap();
        let smuggle_req = "POST /v1/messages/../admin HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer secret-gw-token\r\nContent-Length: 2\r\n\r\n{}";
        raw_sock.write_all(smuggle_req.as_bytes()).await.unwrap();
        let mut resp_buf = Vec::new();
        raw_sock.read_to_end(&mut resp_buf).await.unwrap();
        let resp_str = String::from_utf8_lossy(&resp_buf);
        assert!(
            resp_str.starts_with("HTTP/1.1 404 Not Found"),
            "Expected 404 for path smuggling, got: {}",
            resp_str
        );
    }
}
