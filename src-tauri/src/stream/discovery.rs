use crate::config::{ConnectionCheckResult, DiscoveredServer};
use std::time::Instant;

pub async fn fetch_models(
    client: &reqwest::Client,
    api_url: &str,
    api_key: &str,
) -> Result<Vec<String>, String> {
    let url = crate::config::build_openai_endpoint(api_url, "models");
    let mut req = client.get(&url).timeout(std::time::Duration::from_secs(10));
    if crate::config::should_attach_bearer_auth(api_url, api_key) {
        req = req.bearer_auth(api_key.trim());
    }

    let response = req
        .send()
        .await
        .map_err(|e| format!("Failed to fetch models from {}: {}", url, e))?;

    if !response.status().is_success() {
        return Err(format!("Model list API error: {}", response.status()));
    }

    let json = response
        .json::<serde_json::Value>()
        .await
        .map_err(|e| format!("Invalid JSON from /v1/models: {}", e))?;

    let models = json
        .get("data")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|m| m.get("id").and_then(|id| id.as_str()))
                .map(String::from)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    Ok(models)
}

/// `/props` (llama-server) や `/api/show` (Ollama) から抽出したサーバー・モデル能力メタデータ
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ServerPropsInfo {
    pub n_ctx: Option<u32>,
    pub supports_vision: Option<bool>,
    pub is_sleeping: Option<bool>,
}

/// `llama-server` 等の `/props` エンドポイントから `n_ctx`・`modalities.vision`・`is_sleeping` を安全にプローブする
/// （非対応サーバーでは無音でデフォルト値を返す。`/props` は `llama-server --sleep-idle-seconds` を起床させない）
pub async fn probe_server_props(
    client: &reqwest::Client,
    api_url: &str,
    api_key: &str,
) -> ServerPropsInfo {
    let url = format!("{}/props", crate::config::strip_trailing_v1(api_url));
    let mut req = client
        .get(&url)
        .timeout(std::time::Duration::from_millis(1200));
    if crate::config::should_attach_bearer_auth(api_url, api_key) {
        req = req.bearer_auth(api_key.trim());
    }
    let Ok(resp) = req.send().await else {
        return ServerPropsInfo::default();
    };
    if !resp.status().is_success() {
        return ServerPropsInfo::default();
    }
    let Ok(json) = resp.json::<serde_json::Value>().await else {
        return ServerPropsInfo::default();
    };

    let n_ctx = json
        .get("default_generation_settings")
        .and_then(|s| s.get("n_ctx"))
        .or_else(|| json.get("n_ctx"))
        .and_then(|v| v.as_u64())
        .filter(|n| (256..=2_097_152).contains(n))
        .map(|n| n as u32);

    let supports_vision = json
        .get("modalities")
        .and_then(|m| m.get("vision"))
        .and_then(|v| v.as_bool());

    let is_sleeping = json.get("is_sleeping").and_then(|v| v.as_bool());

    ServerPropsInfo {
        n_ctx,
        supports_vision,
        is_sleeping,
    }
}

/// Ollama (`/api/show`) 接続時に先頭モデルの `capabilities` から Vision 対応有無を補助取得する
async fn probe_ollama_vision_capability(
    client: &reqwest::Client,
    api_url: &str,
    model: &str,
) -> Option<bool> {
    if model.trim().is_empty() || !crate::config::is_local_llm_endpoint(api_url) {
        return None;
    }
    let url = format!("{}/api/show", crate::config::strip_trailing_v1(api_url));
    let resp = client
        .post(&url)
        .timeout(std::time::Duration::from_millis(800))
        .json(&serde_json::json!({ "model": model }))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let json = resp.json::<serde_json::Value>().await.ok()?;
    let caps = json.get("capabilities")?.as_array()?;
    Some(caps.iter().any(|c| c.as_str() == Some("vision")))
}

/// `llama-server` 等の `/props` エンドポイントから実効 `n_ctx` を安全にプローブする
/// （非対応の LM Studio / OpenAI 互換 API では無音で `None` を返す）
pub async fn probe_server_props_ctx(
    client: &reqwest::Client,
    api_url: &str,
    api_key: &str,
) -> Option<u32> {
    probe_server_props(client, api_url, api_key).await.n_ctx
}

pub async fn test_connection(
    client: &reqwest::Client,
    api_url: &str,
    api_key: &str,
) -> ConnectionCheckResult {
    let start = Instant::now();
    match fetch_models(client, api_url, api_key).await {
        Ok(models) => {
            let latency_ms = start.elapsed().as_millis() as u64;
            let mut props = probe_server_props(client, api_url, api_key).await;
            if props.supports_vision.is_none() {
                if let Some(first_model) = models.first() {
                    if api_url.contains(":11434") {
                        props.supports_vision =
                            probe_ollama_vision_capability(client, api_url, first_model).await;
                    }
                }
            }
            ConnectionCheckResult {
                ok: true,
                latency_ms,
                model_count: models.len(),
                models,
                error: None,
                server_ctx_size: props.n_ctx,
                supports_vision: props.supports_vision,
                is_sleeping: props.is_sleeping,
            }
        }
        Err(err) => ConnectionCheckResult {
            ok: false,
            latency_ms: start.elapsed().as_millis() as u64,
            model_count: 0,
            models: Vec::new(),
            error: Some(err),
            server_ctx_size: None,
            supports_vision: None,
            is_sleeping: None,
        },
    }
}

/// 標準公開ポート（3-Tier 9B:1235 / llama-server:8080 / LM Studio:1234 / Ollama:11434）を並列チェックし、稼働中のローカル推論サーバーを自動検出する
/// （1236 は 126M 意図ルーター専用のためメイン候補から意図的に除外）
pub async fn discover_local_servers(client: &reqwest::Client) -> Vec<DiscoveredServer> {
    let candidates = [
        ("3-Tier 9B (1235)", "http://127.0.0.1:1235"),
        ("llama-server", "http://127.0.0.1:8080"),
        ("LM Studio", "http://127.0.0.1:1234"),
        ("Ollama", "http://127.0.0.1:11434"),
    ];

    let probe = |label: &'static str, url: &'static str| async move {
        let start = Instant::now();
        let target = format!("{}/v1/models", url);
        let resp = tokio::time::timeout(
            std::time::Duration::from_millis(1200),
            client.get(&target).send(),
        )
        .await
        .ok()?
        .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let latency_ms = start.elapsed().as_millis() as u64;
        let json = resp.json::<serde_json::Value>().await.ok()?;
        let models = json
            .get("data")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|m| m.get("id").and_then(|id| id.as_str()))
                    .map(String::from)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let mut props = probe_server_props(client, url, "").await;
        if props.supports_vision.is_none() && url.contains(":11434") {
            if let Some(first_model) = models.first() {
                props.supports_vision =
                    probe_ollama_vision_capability(client, url, first_model).await;
            }
        }

        Some(DiscoveredServer {
            label: label.to_string(),
            api_url: url.to_string(),
            latency_ms,
            models,
            server_ctx_size: props.n_ctx,
            supports_vision: props.supports_vision,
            is_sleeping: props.is_sleeping,
        })
    };

    let (r0, r1, r2, r3) = tokio::join!(
        probe(candidates[0].0, candidates[0].1),
        probe(candidates[1].0, candidates[1].1),
        probe(candidates[2].0, candidates[2].1),
        probe(candidates[3].0, candidates[3].1),
    );

    [r0, r1, r2, r3].into_iter().flatten().collect()
}
