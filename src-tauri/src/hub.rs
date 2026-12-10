//! 内蔵 Model & Runtime Hub（Hugging Face / GitHub Releases からのレジューム対応・SHA-256 検証付きダウンローダー）
//!
//! WebView の厳格 CSP (`connect-src 'self'`) を一切緩めず、Rust バックエンド側で
//! 許可ドメインホワイトリスト検証・HTTP Range 再開・進捗通知・アトミックリネームを完結させる。

use futures::StreamExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::{AppHandle, Emitter};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::{oneshot, Mutex};

pub const DOWNLOAD_PROGRESS_EVENT_NAME: &str = "llm:download-progress";

const ALLOWED_DOWNLOAD_HOSTS: &[&str] = &[
    "huggingface.co",
    "hf.co",
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubCatalogItem {
    pub id: String,
    pub name: String,
    pub role: String, // "main" | "router" | "vision"
    pub quantization: String,
    pub size_gb: f64,
    pub min_vram_gb: f64,
    pub filename: String,
    pub url: String,
    pub sha256: Option<String>,
    pub description_ja: String,
    pub description_en: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadProgressEvent {
    pub id: String,
    pub filename: String,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub percent: f64,
    pub phase: String, // "downloading" | "verifying" | "done" | "cancelled" | "error"
    pub saved_path: Option<String>,
    pub sha256: Option<String>,
    pub error: Option<String>,
}

#[derive(Default)]
pub struct DownloadManager {
    active_cancels: HashMap<String, oneshot::Sender<()>>,
}

pub type SharedDownloads = Arc<Mutex<DownloadManager>>;

impl DownloadManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, id: &str) -> Result<oneshot::Receiver<()>, String> {
        if self.active_cancels.contains_key(id) {
            return Err(format!("Download '{}' is already in progress.", id));
        }
        let (tx, rx) = oneshot::channel();
        self.active_cancels.insert(id.to_string(), tx);
        Ok(rx)
    }

    pub fn cancel(&mut self, id: &str) -> bool {
        if let Some(tx) = self.active_cancels.remove(id) {
            let _ = tx.send(());
            true
        } else {
            false
        }
    }

    pub fn finish(&mut self, id: &str) {
        self.active_cancels.remove(id);
    }
}

/// 公式推奨カタログ（Noah's Ark 9B 全 5 量子化 + Vision mmproj + 126M Router）
pub fn default_hub_catalog() -> Vec<HubCatalogItem> {
    vec![
        HubCatalogItem {
            id: "noahs-ark-9b-q8_0".to_string(),
            name: "Noah's Ark 9B v4 (Q8_0 · Reference)".to_string(),
            role: "main".to_string(),
            quantization: "Q8_0".to_string(),
            size_gb: 9.53,
            min_vram_gb: 12.0,
            filename: "Noahs-Ark-9B-Q8_0.gguf".to_string(),
            url: "https://huggingface.co/y0mes/Noahs-Ark-9B-GGUF/resolve/main/Noahs-Ark-9B-Q8_0.gguf".to_string(),
            sha256: Some("2b36608c652823b014b1369a5ff7a9fdc8f2893d37bd5839049a9ec302750f6f".to_string()),
            description_ja: "劣化ほぼゼロの最高精度版（12–24 GB GPU 向け・v4 Hybrid SLERP + Epistemic-Protected Abliteration・ネイティブ 256K 対応）".to_string(),
            description_en: "Near-lossless v4 reference quality for 12–24 GB GPUs (native 256K context)".to_string(),
        },
        HubCatalogItem {
            id: "noahs-ark-9b-q6k".to_string(),
            name: "Noah's Ark 9B v4 (Q6_K · Native 256K)".to_string(),
            role: "main".to_string(),
            quantization: "Q6_K".to_string(),
            size_gb: 7.36,
            min_vram_gb: 10.0,
            filename: "Noahs-Ark-9B-Q6_K.gguf".to_string(),
            url: "https://huggingface.co/y0mes/Noahs-Ark-9B-GGUF/resolve/main/Noahs-Ark-9B-Q6_K.gguf".to_string(),
            sha256: Some("d14d6b9c9e98ea515c7c1de314aabb38c8df4a961713af280874abf49ccba73f".to_string()),
            description_ja: "11–12 GB GPU で日常 32K / 開発 128K Q8_0、16 GB+ で 256K Q8_0 に最適な v4 高精度主力モデル（TruthfulQA 71.2% / MMLU-Pro 55.1% / IFEval 75.6%）".to_string(),
            description_en: "High-precision v4 main model (32K/128K Q8_0 on 11–12 GB GPUs; TruthfulQA 71.2% / MMLU-Pro 55.1% / IFEval 75.6%)".to_string(),
        },
        HubCatalogItem {
            id: "noahs-ark-9b-q5_k_m".to_string(),
            name: "Noah's Ark 9B v4 (Q5_K_M · Balanced)".to_string(),
            role: "main".to_string(),
            quantization: "Q5_K_M".to_string(),
            size_gb: 6.49,
            min_vram_gb: 9.0,
            filename: "Noahs-Ark-9B-Q5_K_M.gguf".to_string(),
            url: "https://huggingface.co/y0mes/Noahs-Ark-9B-GGUF/resolve/main/Noahs-Ark-9B-Q5_K_M.gguf".to_string(),
            sha256: Some("98d49c9804cac8a12b1ad49c1a2a671c510a456cc90c7400c44756ee51314f1c".to_string()),
            description_ja: "8–10 GB GPU 向けの高品質・省メモリバランス量子化（v4 imatrix 適用）".to_string(),
            description_en: "High-precision balanced v4 imatrix quant for 8–10 GB GPUs".to_string(),
        },
        HubCatalogItem {
            id: "noahs-ark-9b-q4_k_m".to_string(),
            name: "Noah's Ark 9B v4 (Q4_K_M · Standard)".to_string(),
            role: "main".to_string(),
            quantization: "Q4_K_M".to_string(),
            size_gb: 5.68,
            min_vram_gb: 8.0,
            filename: "Noahs-Ark-9B-Q4_K_M.gguf".to_string(),
            url: "https://huggingface.co/y0mes/Noahs-Ark-9B-GGUF/resolve/main/Noahs-Ark-9B-Q4_K_M.gguf".to_string(),
            sha256: Some("47638b67958731f28c088273a73b538a400fbf262e1002cc9797ba46af49e264".to_string()),
            description_ja: "8 GB GPU や標準用途のベストバランス（v4 imatrix・TruthfulQA 69.4% / MMLU-Pro 54.5% / MMMLU-JA 70.5%）".to_string(),
            description_en: "Best all-around v4 default for 8 GB GPUs (imatrix, TruthfulQA 69.4% / MMLU-Pro 54.5% / MMMLU-JA 70.5%)".to_string(),
        },
        HubCatalogItem {
            id: "noahs-ark-9b-iq4xs".to_string(),
            name: "Noah's Ark 9B v4 (IQ4_XS · Native 256K)".to_string(),
            role: "main".to_string(),
            quantization: "IQ4_XS".to_string(),
            size_gb: 5.26,
            min_vram_gb: 8.0,
            filename: "Noahs-Ark-9B-IQ4_XS.gguf".to_string(),
            url: "https://huggingface.co/y0mes/Noahs-Ark-9B-GGUF/resolve/main/Noahs-Ark-9B-IQ4_XS.gguf".to_string(),
            sha256: Some("a392eebba4bcc95c130f1941d713772250ce20fc27079f80826326c66d688089".to_string()),
            description_ja: "11–12 GB GPU で 256K フル長文（Q4_0 KV・ピーク 8,805 MiB）または 8 GB GPU 向け超軽量 v4 モデル".to_string(),
            description_en: "Compact native-256K v4 quant: runs full 256K (Q4_0 KV, 8,805 MiB peak) on 11–12 GB GPUs or 32K–64K on 8 GB GPUs".to_string(),
        },
        HubCatalogItem {
            id: "noahs-ark-9b-mmproj".to_string(),
            name: "Noah's Ark 9B Vision mmproj (F16)".to_string(),
            role: "vision".to_string(),
            quantization: "F16".to_string(),
            size_gb: 0.88,
            min_vram_gb: 1.0,
            filename: "Noahs-Ark-9B-mmproj-F16.gguf".to_string(),
            url: "https://huggingface.co/y0mes/Noahs-Ark-9B-GGUF/resolve/main/Noahs-Ark-9B-mmproj-F16.gguf".to_string(),
            sha256: Some("4c0026b7983e10b9b5c3c5f8b3279a57effdd2a20996bccfe624916604b7d933".to_string()),
            description_ja: "9B モデルに画像・スクリーンショット認識を追加する Vision プロジェクター".to_string(),
            description_en: "Vision projector enabling image & screenshot understanding on Noah's Ark 9B".to_string(),
        },
        HubCatalogItem {
            id: "noahs-ark-router-126m-q8".to_string(),
            name: "Noah's Ark Router 126M (Q8_0)".to_string(),
            role: "router".to_string(),
            quantization: "Q8_0".to_string(),
            size_gb: 0.13,
            min_vram_gb: 0.2,
            filename: "Noahs-Ark-Router-126M-Q8_0.gguf".to_string(),
            url: "https://huggingface.co/y0mes/Noahs-Ark-Router-126M/resolve/main/Noahs-Ark-Router-126M-Q8_0.gguf".to_string(),
            sha256: None,
            description_ja: "CPU のみ（VRAM 0 MiB）でも ~70ms で 4 クラス意図分類する超軽量ルーター".to_string(),
            description_en: "Ultra-fast 126M intent classifier (~70ms on CPU, 0 MiB VRAM)".to_string(),
        },
        HubCatalogItem {
            id: "noahs-ark-router-126m-f16".to_string(),
            name: "Noah's Ark Router 126M (F16)".to_string(),
            role: "router".to_string(),
            quantization: "F16".to_string(),
            size_gb: 0.24,
            min_vram_gb: 0.4,
            filename: "Noahs-Ark-Router-126M-F16.gguf".to_string(),
            url: "https://huggingface.co/y0mes/Noahs-Ark-Router-126M/resolve/main/Noahs-Ark-Router-126M-F16.gguf".to_string(),
            sha256: None,
            description_ja: "最高精度（96.7%）の 126M 意図ルーター（F16 量子化なし）".to_string(),
            description_en: "Full-precision F16 126M intent classifier (96.7% accuracy)".to_string(),
        },
    ]
}

/// ダウンロード先 URL を厳格検証（HTTPS のみ・許可ホスト限定・テスト時のみループバック許可）
pub fn validate_hub_download_url(raw: &str) -> Result<reqwest::Url, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(|c| c.is_control()) {
        return Err("Download URL is empty or contains control characters.".to_string());
    }
    let parsed = reqwest::Url::parse(trimmed)
        .map_err(|e| format!("Invalid download URL: {}", e))?;
    let host = parsed
        .host_str()
        .ok_or_else(|| "Download URL is missing a host.".to_string())?
        .to_ascii_lowercase();

    #[cfg(test)]
    if parsed.scheme() == "http" && (host == "127.0.0.1" || host == "localhost" || host == "::1") {
        return Ok(parsed);
    }

    if parsed.scheme() != "https" {
        return Err("Model Hub only permits HTTPS download URLs.".to_string());
    }
    let allowed = ALLOWED_DOWNLOAD_HOSTS
        .iter()
        .any(|h| host == *h || host.ends_with(&format!(".{}", h)))
        || host.ends_with(".hf.co")
        || host.ends_with(".huggingface.co")
        || host.ends_with(".githubusercontent.com");
    if !allowed {
        return Err(format!(
            "[SECURITY_BLOCKED] Host '{}' is not in the Model Hub allowlist (huggingface.co / github.com).",
            host
        ));
    }
    Ok(parsed)
}

/// ホワイトリストを再検証するリダイレクトポリシー付き Model Hub 専用 HTTP クライアントを構築する
/// （Hugging Face / GitHub Releases の 302 CDN リダイレクトを通しつつ、内部 IP/悪性ホストへの SSRF リダイレクトを遮断）
pub fn build_hub_http_client() -> reqwest::Client {
    let policy = reqwest::redirect::Policy::custom(|attempt| {
        if attempt.previous().len() >= 5 {
            return attempt.error(std::io::Error::other(
                "[SECURITY_BLOCKED] Too many redirects during Model Hub request.",
            ));
        }
        match validate_hub_download_url(attempt.url().as_str()) {
            Ok(_) => attempt.follow(),
            Err(reason) => attempt.error(std::io::Error::other(reason)),
        }
    });
    let mut builder = reqwest::Client::builder()
        .redirect(policy)
        .no_proxy()
        .connect_timeout(std::time::Duration::from_secs(15));

    // ループバックは直結しつつ、企業プロキシ / VPN 環境の HTTPS_PROXY は外部ダウンロードで利用可能にする
    let env_http = std::env::var("HTTP_PROXY")
        .or_else(|_| std::env::var("http_proxy"))
        .ok()
        .filter(|s| !s.trim().is_empty());
    let env_https = std::env::var("HTTPS_PROXY")
        .or_else(|_| std::env::var("https_proxy"))
        .ok()
        .filter(|s| !s.trim().is_empty());
    if env_http.is_some() || env_https.is_some() {
        builder = builder.proxy(reqwest::Proxy::custom(move |url| {
            let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
            if matches!(host.as_str(), "127.0.0.1" | "localhost" | "::1" | "[::1]") {
                return None;
            }
            match url.scheme() {
                "https" => env_https.clone().or_else(|| env_http.clone()),
                "http" => env_http.clone(),
                _ => None,
            }
        }));
    }

    builder
        .build()
        .unwrap_or_else(|_| reqwest::Client::new())
}

/// ダウンロード先ディレクトリの安全性を検証（UNC・親トラバーサル・シンボリックリンク/ジャンクションを拒否）
pub fn validate_hub_dest_dir(dest_dir: &Path) -> Result<(), String> {
    let raw = dest_dir.to_string_lossy();
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(|c| c.is_control()) {
        return Err("[SECURITY_BLOCKED] Destination directory is empty or invalid.".to_string());
    }
    if trimmed.starts_with("\\\\") || trimmed.starts_with("//") {
        return Err(
            "[SECURITY_BLOCKED] UNC network paths are prohibited for Model Hub downloads."
                .to_string(),
        );
    }
    for comp in dest_dir.components() {
        if matches!(comp, std::path::Component::ParentDir) {
            return Err(
                "[SECURITY_BLOCKED] Destination directory must not contain '..' path segments."
                    .to_string(),
            );
        }
    }
    // 既存ディレクトリまたは既存の直近親ディレクトリがシンボリックリンク/ジャンクションでないことを検証
    let mut cur: Option<&Path> = Some(dest_dir);
    while let Some(p) = cur {
        if p.exists() {
            if crate::tools::is_symlink_or_junction(p) {
                return Err(format!(
                    "[SECURITY_BLOCKED] Symlink or junction destination is prohibited: {}",
                    p.display()
                ));
            }
            break;
        }
        cur = p.parent();
    }
    Ok(())
}

/// 安全なファイル名検証（パストラバーサル・区切り文字・制御文字・非 .gguf 拡張子を拒否）
pub fn sanitize_hub_filename(raw: &str) -> Result<String, String> {
    let name = raw.trim();
    if name.is_empty()
        || name.len() > 180
        || name.starts_with('.')
        || name.starts_with('-')
        || name.contains('/')
        || name.contains('\\')
        || name.contains("..")
        || name.contains(':')
        || name.chars().any(|c| c.is_control())
    {
        return Err(format!("[SECURITY_BLOCKED] Unsafe download filename: '{}'", name));
    }
    if !name.to_ascii_lowercase().ends_with(".gguf") {
        return Err(format!(
            "[SECURITY_BLOCKED] Model Hub only permits .gguf downloads (got '{}').",
            name
        ));
    }
    Ok(name.to_string())
}

async fn compute_file_sha256(path: &Path) -> Result<String, String> {
    let mut f = tokio::fs::File::open(path)
        .await
        .map_err(|e| format!("Failed to open file for SHA-256 verification: {}", e))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = f
            .read(&mut buf)
            .await
            .map_err(|e| format!("Failed reading file for SHA-256: {}", e))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    Ok(digest.iter().map(|b| format!("{:02x}", b)).collect())
}

/// HTTP Range 再開・キャンセル・SHA-256 検証・アトミックリネーム付きの純粋非同期ダウンローダー（テスト可能）
#[allow(clippy::too_many_arguments)]
pub async fn download_file_resumable<F>(
    client: &reqwest::Client,
    id: &str,
    url: &str,
    dest_dir: &Path,
    filename: &str,
    expected_sha256: Option<&str>,
    mut cancel_rx: oneshot::Receiver<()>,
    mut on_progress: F,
) -> Result<(PathBuf, String), String>
where
    F: FnMut(DownloadProgressEvent),
{
    validate_hub_download_url(url)?;
    let safe_name = sanitize_hub_filename(filename)?;
    validate_hub_dest_dir(dest_dir)?;
    tokio::fs::create_dir_all(dest_dir)
        .await
        .map_err(|e| format!("Failed to create destination directory: {}", e))?;
    if crate::tools::is_symlink_or_junction(dest_dir) {
        return Err(format!(
            "[SECURITY_BLOCKED] Symlink or junction destination is prohibited: {}",
            dest_dir.display()
        ));
    }

    let final_path = dest_dir.join(&safe_name);
    let part_path = dest_dir.join(format!("{}.part", safe_name));
    if crate::tools::is_symlink_or_junction(&final_path)
        || crate::tools::is_symlink_or_junction(&part_path)
    {
        return Err(
            "[SECURITY_BLOCKED] Refusing to overwrite a symlink or junction file.".to_string(),
        );
    }

    let mut existing_len = tokio::fs::metadata(&part_path)
        .await
        .map(|m| m.len())
        .unwrap_or(0);

    let mut req = client.get(url);
    if existing_len > 0 {
        req = req.header(reqwest::header::RANGE, format!("bytes={}-", existing_len));
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("Download request failed: {}", e))?;

    let status = resp.status();
    if status == reqwest::StatusCode::RANGE_NOT_SATISFIABLE {
        // 既存 .part がファイルサイズ以上だった場合はゼロから取り直す
        let _ = tokio::fs::remove_file(&part_path).await;
        return Err("Partial file exceeded remote size; cleared .part — please retry.".to_string());
    }
    if !status.is_success() && status != reqwest::StatusCode::PARTIAL_CONTENT {
        return Err(format!("Download failed with HTTP {}", status));
    }

    let resumed = status == reqwest::StatusCode::PARTIAL_CONTENT && existing_len > 0;
    if !resumed {
        existing_len = 0;
    }

    let content_len = resp.content_length().unwrap_or(0);
    let total_bytes = if resumed {
        existing_len.saturating_add(content_len)
    } else {
        content_len
    };

    let mut file = if resumed {
        tokio::fs::OpenOptions::new()
            .append(true)
            .open(&part_path)
            .await
            .map_err(|e| format!("Failed to open partial file for resume: {}", e))?
    } else {
        tokio::fs::File::create(&part_path)
            .await
            .map_err(|e| format!("Failed to create partial file: {}", e))?
    };

    let mut downloaded = existing_len;
    let mut stream = resp.bytes_stream();
    let mut last_emit = std::time::Instant::now()
        .checked_sub(std::time::Duration::from_secs(1))
        .unwrap_or_else(std::time::Instant::now);

    loop {
        tokio::select! {
            _ = &mut cancel_rx => {
                let _ = file.flush().await;
                on_progress(DownloadProgressEvent {
                    id: id.to_string(),
                    filename: safe_name.clone(),
                    downloaded_bytes: downloaded,
                    total_bytes,
                    percent: if total_bytes > 0 { (downloaded as f64 / total_bytes as f64) * 100.0 } else { 0.0 },
                    phase: "cancelled".to_string(),
                    saved_path: None,
                    sha256: None,
                    error: None,
                });
                return Err("Download cancelled by user.".to_string());
            }
            next = stream.next() => {
                match next {
                    Some(Ok(chunk)) => {
                        file.write_all(&chunk)
                            .await
                            .map_err(|e| format!("Failed writing downloaded bytes: {}", e))?;
                        downloaded = downloaded.saturating_add(chunk.len() as u64);
                        if last_emit.elapsed() >= std::time::Duration::from_millis(120) {
                            last_emit = std::time::Instant::now();
                            on_progress(DownloadProgressEvent {
                                id: id.to_string(),
                                filename: safe_name.clone(),
                                downloaded_bytes: downloaded,
                                total_bytes,
                                percent: if total_bytes > 0 {
                                    ((downloaded as f64 / total_bytes as f64) * 100.0).min(100.0)
                                } else {
                                    0.0
                                },
                                phase: "downloading".to_string(),
                                saved_path: None,
                                sha256: None,
                                error: None,
                            });
                        }
                    }
                    Some(Err(err)) => {
                        let _ = file.flush().await;
                        return Err(format!("Download stream interrupted: {}", err));
                    }
                    None => break,
                }
            }
        }
    }

    file.flush()
        .await
        .map_err(|e| format!("Failed flushing download file: {}", e))?;
    drop(file);

    on_progress(DownloadProgressEvent {
        id: id.to_string(),
        filename: safe_name.clone(),
        downloaded_bytes: downloaded,
        total_bytes: total_bytes.max(downloaded),
        percent: 100.0,
        phase: "verifying".to_string(),
        saved_path: None,
        sha256: None,
        error: None,
    });

    let actual_sha = compute_file_sha256(&part_path).await?;
    if let Some(expected) = expected_sha256.map(str::trim).filter(|s| !s.is_empty()) {
        if !actual_sha.eq_ignore_ascii_case(expected) {
            let _ = tokio::fs::remove_file(&part_path).await;
            return Err(format!(
                "SHA-256 verification failed: expected {}, got {}",
                expected, actual_sha
            ));
        }
    }

    if final_path.exists() {
        let _ = tokio::fs::remove_file(&final_path).await;
    }
    tokio::fs::rename(&part_path, &final_path)
        .await
        .map_err(|e| format!("Failed to finalize downloaded file: {}", e))?;

    on_progress(DownloadProgressEvent {
        id: id.to_string(),
        filename: safe_name,
        downloaded_bytes: downloaded,
        total_bytes: total_bytes.max(downloaded),
        percent: 100.0,
        phase: "done".to_string(),
        saved_path: Some(final_path.to_string_lossy().to_string()),
        sha256: Some(actual_sha.clone()),
        error: None,
    });

    Ok((final_path, actual_sha))
}

/// Tauri イベント通知ラッパー
pub fn emit_download_progress(app: &AppHandle, event: DownloadProgressEvent) {
    let _ = app.emit(DOWNLOAD_PROGRESS_EVENT_NAME, &event);
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn download_url_allowlist_and_filename_sanitizer_block_attacks() {
        assert!(validate_hub_download_url(
            "https://huggingface.co/y0mes/Noahs-Ark-9B-GGUF/resolve/main/Noahs-Ark-9B-Q6_K.gguf"
        )
        .is_ok());
        assert!(validate_hub_download_url("https://github.com/ggml-org/llama.cpp/releases/latest").is_ok());
        assert!(validate_hub_download_url("http://huggingface.co/file.gguf").is_err());
        assert!(validate_hub_download_url("https://evil.example.com/model.gguf").is_err());
        assert!(validate_hub_download_url("file:///C:/Windows/System32/cmd.exe").is_err());

        assert!(sanitize_hub_filename("model.gguf").is_ok());
        assert!(sanitize_hub_filename("../evil.gguf").is_err());
        assert!(sanitize_hub_filename("a/b.gguf").is_err());
        assert!(sanitize_hub_filename("C:evil.gguf").is_err());
    }

    #[tokio::test]
    async fn e2e_resumable_download_and_sha256_verification_over_real_http() {
        let payload = b"GGUF_MOCK_MODEL_PAYLOAD_0123456789_ABCDEFGHIJKLMNOPQRSTUVWXYZ".to_vec();
        let expected_sha: String = Sha256::digest(&payload)
            .iter()
            .map(|b| format!("{:02x}", b))
            .collect();

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let p_clone = payload.clone();

        let srv = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut req_buf = [0u8; 2048];
            let n = sock.read(&mut req_buf).await.unwrap();
            let req_str = String::from_utf8_lossy(&req_buf[..n]);
            let range_start = req_str
                .lines()
                .find_map(|l| {
                    let lower = l.to_ascii_lowercase();
                    if lower.starts_with("range: bytes=") {
                        lower
                            .trim_start_matches("range: bytes=")
                            .split('-')
                            .next()
                            .and_then(|v| v.parse::<usize>().ok())
                    } else {
                        None
                    }
                })
                .unwrap_or(0);
            let slice = &p_clone[range_start..];
            let header = if range_start > 0 {
                format!(
                    "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {}-{}/{}\r\nConnection: close\r\n\r\n",
                    slice.len(),
                    range_start,
                    p_clone.len() - 1,
                    p_clone.len()
                )
            } else {
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    slice.len()
                )
            };
            sock.write_all(header.as_bytes()).await.unwrap();
            sock.write_all(slice).await.unwrap();
        });

        let tmp = std::env::temp_dir().join(format!("noahs_ark_hub_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        // 先頭 10 バイトだけ既に落ちた .part を仕込んでレジュームを実証
        std::fs::write(tmp.join("test.gguf.part"), &payload[..10]).unwrap();

        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let (_tx, rx) = oneshot::channel();
        let mut phases = Vec::new();
        let (saved, sha) = download_file_resumable(
            &client,
            "test-dl",
            &format!("http://127.0.0.1:{}/test.gguf", port),
            &tmp,
            "test.gguf",
            Some(&expected_sha),
            rx,
            |ev| phases.push(ev.phase),
        )
        .await
        .unwrap();

        srv.await.unwrap();
        assert_eq!(sha, expected_sha);
        assert_eq!(std::fs::read(&saved).unwrap(), payload);
        assert!(!tmp.join("test.gguf.part").exists());
        assert!(phases.contains(&"done".to_string()));
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
