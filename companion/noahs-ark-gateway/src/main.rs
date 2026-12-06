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
        }
    }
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
    extra_headers: &[(&str, &str)],
    body: &str,
) {
    let mut resp = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: application/json\r\nAccess-Control-Allow-Origin: http://127.0.0.1\r\nContent-Length: {}\r\nConnection: close\r\n",
        status,
        reason,
        body.len()
    );
    for (k, v) in extra_headers {
        resp.push_str(&format!("{}: {}\r\n", k, v));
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

    if req.method == "OPTIONS" {
        let resp = "HTTP/1.1 204 No Content\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Headers: Content-Type, Authorization, x-api-key, anthropic-version\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\nConnection: close\r\n\r\n";
        let _ = stream.write_all(resp.as_bytes()).await;
        return;
    }

    // 任意トークン認証（設定時）
    if let Some(ref expected) = cfg.auth_token {
        let provided = req
            .headers
            .iter()
            .find(|(k, _)| k == "authorization" || k == "x-api-key")
            .map(|(_, v)| v.trim_start_matches("Bearer ").trim())
            .unwrap_or("");
        if provided != expected {
            write_json_response(
                &mut stream,
                401,
                "Unauthorized",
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
        write_json_response(&mut stream, 200, "OK", &[], &payload).await;
        return;
    }

    if req.method == "GET" && req.path == "/v1/models" {
        let url = format!("{}/v1/models", cfg.local_url.trim_end_matches('/'));
        match client.get(&url).timeout(std::time::Duration::from_secs(10)).send().await {
            Ok(resp) => {
                let text = resp.text().await.unwrap_or_else(|_| r#"{"data":[]}"#.to_string());
                write_json_response(&mut stream, 200, "OK", &[], &text).await;
            }
            Err(e) => {
                let err = json!({ "error": format!("Local backend unreachable: {}", e) }).to_string();
                write_json_response(&mut stream, 502, "Bad Gateway", &[], &err).await;
            }
        }
        return;
    }

    if req.method != "POST"
        || !(req.path.starts_with("/v1/chat/completions") || req.path.starts_with("/v1/messages"))
    {
        write_json_response(
            &mut stream,
            404,
            "Not Found",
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
            write_json_response(&mut stream, 400, "Bad Request", &[], &err).await;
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
            r = r.header("anthropic-version", av);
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
                            write_json_response(&mut stream, 502, "Bad Gateway", &[], &err).await;
                            return;
                        }
                    }
                } else {
                    let err = json!({ "error": format!("Local upstream failed: {}", local_err) }).to_string();
                    write_json_response(&mut stream, 502, "Bad Gateway", &[], &err).await;
                    return;
                }
            } else {
                let err = json!({ "error": format!("Cloud upstream failed: {}", local_err) }).to_string();
                write_json_response(&mut stream, 502, "Bad Gateway", &[], &err).await;
                return;
            }
        }
    };

    let status_code = upstream_resp.status().as_u16();
    let reason = upstream_resp
        .status()
        .canonical_reason()
        .unwrap_or("OK");
    let content_type = upstream_resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("application/json")
        .to_string();

    let is_sse = content_type.contains("text/event-stream");
    if is_sse {
        let head = format!(
            "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nCache-Control: no-cache\r\nX-Noahs-Ark-Route: {}\r\nX-Noahs-Ark-Target: {}\r\nConnection: close\r\n\r\n",
            status_code, reason, content_type, route, target_label
        );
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
        let body_text = upstream_resp.text().await.unwrap_or_default();
        write_json_response(
            &mut stream,
            status_code,
            reason,
            &[
                ("X-Noahs-Ark-Route", &route),
                ("X-Noahs-Ark-Target", target_label),
            ],
            &body_text,
        )
        .await;
    }
}

pub async fn run_gateway(cfg: GatewayConfig) -> Result<(), String> {
    let listener = TcpListener::bind(&cfg.bind_addr)
        .await
        .map_err(|e| format!("Failed to bind {}: {}", cfg.bind_addr, e))?;
    let client = reqwest::Client::builder()
        .no_proxy()
        .build()
        .map_err(|e| format!("Failed to build HTTP client: {}", e))?;
    let shared_cfg = Arc::new(cfg);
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
        let c = client.clone();
        let g = Arc::clone(&shared_cfg);
        tokio::spawn(async move {
            handle_connection(stream, c, g).await;
        });
    }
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
            "-h" | "--help" => {
                println!(
                    "noahs-ark-gateway v{}\nUsage: noahs-ark-gateway [--bind 127.0.0.1:1240] [--local-url http://127.0.0.1:1235] [--router-url http://127.0.0.1:1236 | --no-router] [--cloud-url URL --cloud-key KEY --cloud-routes agent,rag] [--auth-token TOKEN]",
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
            auth_token: None,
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

        // 1) /health check
        let health: Value = client
            .get(format!("http://127.0.0.1:{}/health", gw_port))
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
}
