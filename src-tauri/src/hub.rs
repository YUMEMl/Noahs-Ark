//! 内蔵 Model & Runtime Hub（Hugging Face / GitHub Releases からのレジューム対応・SHA-256 検証付きダウンローダー）
//!
//! WebView の厳格 CSP (`connect-src 'self'`) を一切緩めず、Rust バックエンド側で
//! 許可ドメインホワイトリスト検証・HTTP Range 再開・進捗通知・アトミックリネームを完結させる。

use futures::StreamExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use tauri::{AppHandle, Emitter};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::{oneshot, watch, Mutex};

pub const DOWNLOAD_PROGRESS_EVENT_NAME: &str = "llm:download-progress";
pub const HF_MODELS_API_BASE: &str = "https://huggingface.co";
/// 並列チャンク Range DL を発動する既定サイズ閾値（32 MiB 以上で 4 並列接続を使用）
const DEFAULT_MULTIPART_MIN_BYTES: u64 = 32 * 1024 * 1024;
const DEFAULT_MULTIPART_WORKERS: usize = 4;
const MAX_HF_SEARCH_RESPONSE_BYTES: usize = 2 * 1024 * 1024;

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
    pub role: String, // "main" | "router" | "vision" | "draft"
    pub quantization: String,
    pub size_gb: f64,
    pub min_vram_gb: f64,
    pub filename: String,
    pub url: String,
    pub sha256: Option<String>,
    pub description_ja: String,
    pub description_en: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HfGgufFileEntry {
    pub id: String,
    pub filename: String,
    pub quantization: String,
    pub role: String, // "main" | "vision" | "router" | "draft"
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HfGgufRepoResult {
    pub repo_id: String,
    pub downloads: u64,
    pub likes: u64,
    pub updated_at: String,
    pub files: Vec<HfGgufFileEntry>,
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
            sha256: Some("971a85da5f822aa1119486d67b54ce9dd0af08c35336b813c3d99032ed85aa9c".to_string()),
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
            sha256: Some("5dde2b02900aa3133fe93b31464f602c1bd581dd3b5bce54cdd136b64fea80a3".to_string()),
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

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ChunkPartState {
    start: u64,
    end: u64,
    done: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ChunkManifest {
    total_bytes: u64,
    chunks: Vec<ChunkPartState>,
}

/// Windows NTFS 上で巨大ファイルの事前サイズ確保時のゼロ埋め I/O を抑止する (`FSCTL_SET_SPARSE`)
#[cfg(windows)]
fn try_set_sparse_file(file: &std::fs::File) {
    use std::ffi::c_void;
    use std::os::windows::io::AsRawHandle;

    const FSCTL_SET_SPARSE: u32 = 0x0009_00C4;
    #[link(name = "kernel32")]
    extern "system" {
        fn DeviceIoControl(
            h_device: *mut c_void,
            dw_io_control_code: u32,
            lp_in_buffer: *mut c_void,
            n_in_buffer_size: u32,
            lp_out_buffer: *mut c_void,
            n_out_buffer_size: u32,
            lp_bytes_returned: *mut u32,
            lp_overlapped: *mut c_void,
        ) -> i32;
    }

    let mut bytes_returned: u32 = 0;
    unsafe {
        let _ = DeviceIoControl(
            file.as_raw_handle(),
            FSCTL_SET_SPARSE,
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            0,
            &mut bytes_returned,
            std::ptr::null_mut(),
        );
    }
}

#[cfg(not(windows))]
fn try_set_sparse_file(_file: &std::fs::File) {}

fn write_all_at_offset(file: &std::fs::File, mut data: &[u8], mut offset: u64) -> Result<(), String> {
    while !data.is_empty() {
        #[cfg(windows)]
        let written = std::os::windows::fs::FileExt::seek_write(file, data, offset)
            .map_err(|e| format!("Failed writing chunk at offset {}: {}", offset, e))?;
        #[cfg(unix)]
        let written = std::os::unix::fs::FileExt::write_at(file, data, offset)
            .map_err(|e| format!("Failed writing chunk at offset {}: {}", offset, e))?;
        if written == 0 {
            return Err("Zero-byte write while saving download chunk".to_string());
        }
        data = &data[written..];
        offset = offset.saturating_add(written as u64);
    }
    Ok(())
}

fn build_chunk_plan(total_bytes: u64, workers: usize) -> Vec<ChunkPartState> {
    let n = workers.clamp(2, 6) as u64;
    let chunk_size = total_bytes.div_ceil(n);
    let mut chunks = Vec::new();
    let mut start = 0u64;
    while start < total_bytes {
        let end = (start.saturating_add(chunk_size).saturating_sub(1)).min(total_bytes - 1);
        chunks.push(ChunkPartState {
            start,
            end,
            done: false,
        });
        start = end.saturating_add(1);
    }
    chunks
}

/// サーバーが `Accept-Ranges: bytes` かつ `Content-Length >= min_bytes` を返すか `HEAD` で軽量確認する
async fn probe_multipart_support(
    client: &reqwest::Client,
    url: &str,
    min_bytes: u64,
) -> Option<u64> {
    let resp = client
        .head(url)
        .timeout(std::time::Duration::from_secs(12))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let accepts_ranges = resp
        .headers()
        .get(reqwest::header::ACCEPT_RANGES)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_ascii_lowercase().contains("bytes"))
        .unwrap_or(false);
    if !accepts_ranges {
        return None;
    }
    // reqwest 0.12 / hyper 1.x では HEAD 応答の body size_hint が 0 になるため、ヘッダーから直接 Content-Length を読む
    let total = resp
        .headers()
        .get(reqwest::header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok())
        .or_else(|| resp.content_length())?;
    if total >= min_bytes {
        Some(total)
    } else {
        None
    }
}

/// HTTP Range 再開・並列チャンク高速化・キャンセル・SHA-256 検証・アトミックリネーム付きダウンローダー
#[allow(clippy::too_many_arguments)]
pub async fn download_file_resumable<F>(
    client: &reqwest::Client,
    id: &str,
    url: &str,
    dest_dir: &Path,
    filename: &str,
    expected_sha256: Option<&str>,
    cancel_rx: oneshot::Receiver<()>,
    on_progress: F,
) -> Result<(PathBuf, String), String>
where
    F: FnMut(DownloadProgressEvent),
{
    download_file_resumable_with_threshold(
        client,
        id,
        url,
        dest_dir,
        filename,
        expected_sha256,
        cancel_rx,
        DEFAULT_MULTIPART_MIN_BYTES,
        DEFAULT_MULTIPART_WORKERS,
        on_progress,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn download_file_resumable_with_threshold<F>(
    client: &reqwest::Client,
    id: &str,
    url: &str,
    dest_dir: &Path,
    filename: &str,
    expected_sha256: Option<&str>,
    mut cancel_rx: oneshot::Receiver<()>,
    multipart_min_bytes: u64,
    multipart_workers: usize,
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
    let manifest_path = dest_dir.join(format!("{}.part.chunks.json", safe_name));
    if crate::tools::is_symlink_or_junction(&final_path)
        || crate::tools::is_symlink_or_junction(&part_path)
        || crate::tools::is_symlink_or_junction(&manifest_path)
    {
        return Err(
            "[SECURITY_BLOCKED] Refusing to overwrite a symlink or junction file.".to_string(),
        );
    }

    // 既存の単一ストリーム `.part`（チャンクマニフェスト無し）が存在する場合は既存レジュームを優先
    let has_legacy_partial = part_path.exists() && !manifest_path.exists();
    if !has_legacy_partial && multipart_workers >= 2 {
        if let Some(total_bytes) = probe_multipart_support(client, url, multipart_min_bytes).await {
            return download_multipart_range(
                client,
                id,
                url,
                &safe_name,
                &final_path,
                &part_path,
                &manifest_path,
                total_bytes,
                multipart_workers,
                expected_sha256,
                cancel_rx,
                on_progress,
            )
            .await;
        }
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

#[allow(clippy::too_many_arguments)]
async fn download_multipart_range<F>(
    client: &reqwest::Client,
    id: &str,
    url: &str,
    safe_name: &str,
    final_path: &Path,
    part_path: &Path,
    manifest_path: &Path,
    total_bytes: u64,
    workers: usize,
    expected_sha256: Option<&str>,
    mut cancel_rx: oneshot::Receiver<()>,
    mut on_progress: F,
) -> Result<(PathBuf, String), String>
where
    F: FnMut(DownloadProgressEvent),
{
    // 既存チャンクマニフェスト＋同サイズ .part が揃っていれば完了済みチャンクをスキップして再開
    let mut manifest = if part_path.exists() && manifest_path.exists() {
        let same_size = std::fs::metadata(part_path)
            .map(|m| m.len() == total_bytes)
            .unwrap_or(false);
        let loaded = std::fs::read_to_string(manifest_path)
            .ok()
            .and_then(|s| serde_json::from_str::<ChunkManifest>(&s).ok())
            .filter(|m| m.total_bytes == total_bytes && !m.chunks.is_empty());
        if same_size {
            loaded.unwrap_or_else(|| ChunkManifest {
                total_bytes,
                chunks: build_chunk_plan(total_bytes, workers),
            })
        } else {
            ChunkManifest {
                total_bytes,
                chunks: build_chunk_plan(total_bytes, workers),
            }
        }
    } else {
        ChunkManifest {
            total_bytes,
            chunks: build_chunk_plan(total_bytes, workers),
        }
    };

    let shared_file = {
        let f = std::fs::OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(part_path)
            .map_err(|e| format!("Failed to open multipart download file: {}", e))?;
        try_set_sparse_file(&f);
        if f.metadata().map(|m| m.len()).unwrap_or(0) != total_bytes {
            f.set_len(total_bytes)
                .map_err(|e| format!("Failed sizing multipart download file: {}", e))?;
        }
        Arc::new(f)
    };

    if let Ok(json) = serde_json::to_string(&manifest) {
        let _ = std::fs::write(manifest_path, json);
    }

    let initial_done: u64 = manifest
        .chunks
        .iter()
        .filter(|c| c.done)
        .map(|c| c.end.saturating_sub(c.start).saturating_add(1))
        .sum();
    let downloaded_atomic = Arc::new(AtomicU64::new(initial_done));
    let manifest_arc = Arc::new(Mutex::new(manifest.clone()));
    let (cancel_tx, cancel_watch_rx) = watch::channel(false);

    let mut handles = Vec::new();
    for (idx, chunk) in manifest.chunks.iter().enumerate() {
        if chunk.done {
            continue;
        }
        let c_client = client.clone();
        let c_url = url.to_string();
        let c_file = Arc::clone(&shared_file);
        let c_downloaded = Arc::clone(&downloaded_atomic);
        let c_manifest = Arc::clone(&manifest_arc);
        let c_manifest_path = manifest_path.to_path_buf();
        let mut c_cancel = cancel_watch_rx.clone();
        let start = chunk.start;
        let end = chunk.end;
        let expected_len = end.saturating_sub(start).saturating_add(1);

        handles.push(tokio::spawn(async move {
            let mut last_err = String::new();
            for attempt in 0..3u8 {
                if *c_cancel.borrow() {
                    return Err("Download cancelled by user.".to_string());
                }
                let mut offset = start;
                let mut chunk_written = 0u64;
                let req = c_client
                    .get(&c_url)
                    .header(reqwest::header::RANGE, format!("bytes={}-{}", start, end));
                let resp = tokio::select! {
                    _ = c_cancel.changed() => {
                        return Err("Download cancelled by user.".to_string());
                    }
                    r = req.send() => r,
                };
                let resp = match resp {
                    Ok(r) if r.status() == reqwest::StatusCode::PARTIAL_CONTENT || (start == 0 && r.status().is_success()) => r,
                    Ok(r) => {
                        last_err = format!("Chunk {} failed with HTTP {}", idx, r.status());
                        if attempt < 2 {
                            tokio::time::sleep(std::time::Duration::from_millis(400 * u64::from(attempt + 1))).await;
                            continue;
                        }
                        return Err(last_err);
                    }
                    Err(e) => {
                        last_err = format!("Chunk {} request error: {}", idx, e);
                        if attempt < 2 {
                            tokio::time::sleep(std::time::Duration::from_millis(400 * u64::from(attempt + 1))).await;
                            continue;
                        }
                        return Err(last_err);
                    }
                };

                let mut stream = resp.bytes_stream();
                let mut failed = false;
                loop {
                    tokio::select! {
                        _ = c_cancel.changed() => {
                            if *c_cancel.borrow() {
                                return Err("Download cancelled by user.".to_string());
                            }
                        }
                        next = stream.next() => {
                            match next {
                                Some(Ok(bytes)) => {
                                    let rem = expected_len.saturating_sub(chunk_written) as usize;
                                    let take_len = bytes.len().min(rem);
                                    if take_len > 0 {
                                        let write_res = write_all_at_offset(&c_file, &bytes[..take_len], offset);
                                        if let Err(e) = write_res {
                                            last_err = e;
                                            failed = true;
                                            break;
                                        }
                                        offset = offset.saturating_add(take_len as u64);
                                        chunk_written = chunk_written.saturating_add(take_len as u64);
                                        c_downloaded.fetch_add(take_len as u64, Ordering::Relaxed);
                                    }
                                    if chunk_written >= expected_len {
                                        break;
                                    }
                                }
                                Some(Err(e)) => {
                                    last_err = format!("Chunk {} stream interrupted: {}", idx, e);
                                    failed = true;
                                    break;
                                }
                                None => break,
                            }
                        }
                    }
                }

                if !failed && chunk_written == expected_len {
                    let mut guard = c_manifest.lock().await;
                    if let Some(slot) = guard.chunks.get_mut(idx) {
                        slot.done = true;
                    }
                    if let Ok(json) = serde_json::to_string(&*guard) {
                        let _ = std::fs::write(&c_manifest_path, json);
                    }
                    return Ok(());
                }

                // 未完了リトライ時は本試行で加算した分を巻き戻す
                c_downloaded.fetch_sub(chunk_written, Ordering::Relaxed);
                if last_err.is_empty() {
                    last_err = format!(
                        "Chunk {} incomplete ({}/{} bytes)",
                        idx, chunk_written, expected_len
                    );
                }
                if attempt < 2 {
                    tokio::time::sleep(std::time::Duration::from_millis(400 * u64::from(attempt + 1))).await;
                }
            }
            Err(last_err)
        }));
    }

    let mut progress_tick = tokio::time::interval(std::time::Duration::from_millis(120));
    let mut join_fut = Box::pin(futures::future::try_join_all(handles));
    let mut cancelled = false;

    let worker_results = loop {
        tokio::select! {
            _ = &mut cancel_rx => {
                cancelled = true;
                let _ = cancel_tx.send(true);
                break None;
            }
            _ = progress_tick.tick() => {
                let done_now = downloaded_atomic.load(Ordering::Relaxed).min(total_bytes);
                on_progress(DownloadProgressEvent {
                    id: id.to_string(),
                    filename: safe_name.to_string(),
                    downloaded_bytes: done_now,
                    total_bytes,
                    percent: if total_bytes > 0 {
                        ((done_now as f64 / total_bytes as f64) * 100.0).min(100.0)
                    } else {
                        0.0
                    },
                    phase: "downloading".to_string(),
                    saved_path: None,
                    sha256: None,
                    error: None,
                });
            }
            res = &mut join_fut => {
                break Some(res);
            }
        }
    };

    if cancelled {
        let done_now = downloaded_atomic.load(Ordering::Relaxed).min(total_bytes);
        on_progress(DownloadProgressEvent {
            id: id.to_string(),
            filename: safe_name.to_string(),
            downloaded_bytes: done_now,
            total_bytes,
            percent: if total_bytes > 0 {
                (done_now as f64 / total_bytes as f64) * 100.0
            } else {
                0.0
            },
            phase: "cancelled".to_string(),
            saved_path: None,
            sha256: None,
            error: None,
        });
        return Err("Download cancelled by user.".to_string());
    }

    let results = worker_results
        .ok_or_else(|| "Multipart download cancelled".to_string())?
        .map_err(|e| format!("Download worker panic: {}", e))?;
    for r in results {
        if let Err(err) = r {
            let _ = cancel_tx.send(true);
            return Err(err);
        }
    }

    manifest = manifest_arc.lock().await.clone();
    if !manifest.chunks.iter().all(|c| c.done) {
        return Err("Multipart download did not complete all chunks.".to_string());
    }
    let _ = shared_file.sync_all();
    drop(shared_file);

    on_progress(DownloadProgressEvent {
        id: id.to_string(),
        filename: safe_name.to_string(),
        downloaded_bytes: total_bytes,
        total_bytes,
        percent: 100.0,
        phase: "verifying".to_string(),
        saved_path: None,
        sha256: None,
        error: None,
    });

    let actual_sha = compute_file_sha256(part_path).await?;
    if let Some(expected) = expected_sha256.map(str::trim).filter(|s| !s.is_empty()) {
        if !actual_sha.eq_ignore_ascii_case(expected) {
            let _ = tokio::fs::remove_file(part_path).await;
            let _ = tokio::fs::remove_file(manifest_path).await;
            return Err(format!(
                "SHA-256 verification failed: expected {}, got {}",
                expected, actual_sha
            ));
        }
    }

    if final_path.exists() {
        let _ = tokio::fs::remove_file(final_path).await;
    }
    tokio::fs::rename(part_path, final_path)
        .await
        .map_err(|e| format!("Failed to finalize downloaded file: {}", e))?;
    let _ = tokio::fs::remove_file(manifest_path).await;

    on_progress(DownloadProgressEvent {
        id: id.to_string(),
        filename: safe_name.to_string(),
        downloaded_bytes: total_bytes,
        total_bytes,
        percent: 100.0,
        phase: "done".to_string(),
        saved_path: Some(final_path.to_string_lossy().to_string()),
        sha256: Some(actual_sha.clone()),
        error: None,
    });

    Ok((final_path.to_path_buf(), actual_sha))
}

/// Tauri イベント通知ラッパー
pub fn emit_download_progress(app: &AppHandle, event: DownloadProgressEvent) {
    let _ = app.emit(DOWNLOAD_PROGRESS_EVENT_NAME, &event);
}

fn percent_encode_component(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 8);
    for b in raw.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(*b, b'-' | b'_' | b'.' | b'~') {
            out.push(*b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

fn validate_hf_repo_id(repo_id: &str) -> bool {
    let trimmed = repo_id.trim();
    if trimmed.is_empty() || trimmed.len() > 160 || trimmed.contains("..") {
        return false;
    }
    let Some((owner, repo)) = trimmed.split_once('/') else {
        return false;
    };
    if owner.is_empty() || repo.is_empty() || repo.contains('/') {
        return false;
    }
    let valid_seg = |s: &str| {
        !s.starts_with('.')
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    valid_seg(owner) && valid_seg(repo)
}

/// `-00001-of-00003.gguf` のような複数分割シャードかを判定（単体 DL しても起動不能になる分割ファイルを除外）
fn is_multi_shard_gguf(filename: &str) -> bool {
    let lower = filename.to_ascii_lowercase();
    let Some(stem) = lower.strip_suffix(".gguf") else {
        return false;
    };
    let Some((before_of, total_part)) = stem.rsplit_once("-of-") else {
        return false;
    };
    if total_part.len() < 4 || !total_part.chars().all(|c| c.is_ascii_digit()) {
        return false;
    }
    let Some((_, idx_part)) = before_of.rsplit_once('-') else {
        return false;
    };
    if idx_part.len() < 4 || !idx_part.chars().all(|c| c.is_ascii_digit()) {
        return false;
    }
    total_part.parse::<u32>().unwrap_or(1) > 1
}

fn infer_gguf_role(filename: &str) -> &'static str {
    let lower = filename.to_ascii_lowercase();
    if lower.contains("mmproj") {
        "vision"
    } else if lower.contains("router") {
        "router"
    } else if lower.contains("dflash") || lower.contains("draft") {
        "draft"
    } else {
        "main"
    }
}

fn infer_gguf_quant(filename: &str) -> String {
    const KNOWN_QUANTS: &[&str] = &[
        "IQ4_XS", "IQ4_NL", "IQ3_M", "IQ3_XS", "IQ3_XXS", "IQ2_M", "IQ2_XS", "Q8_0", "Q6_K_L",
        "Q6_K", "Q5_K_M", "Q5_K_S", "Q5_0", "Q4_K_M", "Q4_K_S", "Q4_0", "Q3_K_L", "Q3_K_M",
        "Q3_K_S", "Q2_K", "BF16", "F16", "FP16", "F32",
    ];
    let upper = filename.to_ascii_uppercase();
    for q in KNOWN_QUANTS {
        if upper.contains(q) {
            return (*q).to_string();
        }
    }
    "GGUF".to_string()
}

fn quant_display_priority(quant: &str, role: &str) -> u8 {
    if role == "vision" {
        return 7;
    }
    match quant {
        "Q4_K_M" => 0,
        "Q6_K" | "Q6_K_L" => 1,
        "Q5_K_M" => 2,
        "IQ4_XS" => 3,
        "Q8_0" => 4,
        "Q4_K_S" | "IQ4_NL" => 5,
        "F16" | "BF16" => 8,
        _ => 6,
    }
}

/// Hugging Face Hub API (`/api/models?filter=gguf`) から安全に GGUF リポジトリと量子化ファイル一覧を検索する
pub async fn search_huggingface_gguf_models(
    api_base: &str,
    query: &str,
    limit: usize,
) -> Result<Vec<HfGgufRepoResult>, String> {
    let trimmed_q = query.trim();
    if trimmed_q.is_empty() {
        return Err("Search query cannot be empty.".to_string());
    }
    if trimmed_q.chars().count() > 120 || trimmed_q.chars().any(|c| c.is_control()) {
        return Err("Search query is too long or contains invalid characters.".to_string());
    }

    let base_trimmed = api_base.trim().trim_end_matches('/');
    let parsed_base =
        reqwest::Url::parse(base_trimmed).map_err(|e| format!("Invalid HF API base: {}", e))?;
    let host = parsed_base
        .host_str()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let allowed_base = (parsed_base.scheme() == "https"
        && (host == "huggingface.co" || host == "hf.co"))
        || (cfg!(test)
            && parsed_base.scheme() == "http"
            && (host == "127.0.0.1" || host == "localhost"));
    if !allowed_base {
        return Err(format!(
            "[SECURITY_BLOCKED] Disallowed Hugging Face API host: '{}'",
            host
        ));
    }

    let clamped_limit = limit.clamp(1, 10);
    let url = format!(
        "{}/api/models?search={}&filter=gguf&sort=downloads&direction=-1&limit={}&full=true",
        base_trimmed,
        percent_encode_component(trimmed_q),
        clamped_limit
    );

    let client = build_hub_http_client();
    let resp = client
        .get(&url)
        .header(reqwest::header::USER_AGENT, "Noahs-Ark-Desktop")
        .timeout(std::time::Duration::from_secs(15))
        .send()
        .await
        .map_err(|e| format!("Hugging Face search request failed: {}", e))?;
    if !resp.status().is_success() {
        return Err(format!("Hugging Face search returned HTTP {}", resp.status()));
    }

    let mut body = Vec::new();
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let bytes = chunk.map_err(|e| format!("Failed reading HF search response: {}", e))?;
        if body.len().saturating_add(bytes.len()) > MAX_HF_SEARCH_RESPONSE_BYTES {
            return Err("Hugging Face search response exceeded 2 MiB safety limit.".to_string());
        }
        body.extend_from_slice(&bytes);
    }

    let items: Vec<serde_json::Value> = serde_json::from_slice(&body)
        .map_err(|e| format!("Invalid JSON from Hugging Face search: {}", e))?;

    let download_host_base = if cfg!(test) && parsed_base.scheme() == "http" {
        base_trimmed
    } else {
        HF_MODELS_API_BASE
    };

    let mut out = Vec::new();
    for item in items {
        let repo_id = item
            .get("id")
            .or_else(|| item.get("modelId"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        if !validate_hf_repo_id(repo_id) {
            continue;
        }
        let downloads = item.get("downloads").and_then(|v| v.as_u64()).unwrap_or(0);
        let likes = item.get("likes").and_then(|v| v.as_u64()).unwrap_or(0);
        let updated_at = item
            .get("lastModified")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();

        let mut files: Vec<HfGgufFileEntry> = Vec::new();
        let mut seen_names = std::collections::HashSet::new();
        if let Some(siblings) = item.get("siblings").and_then(|v| v.as_array()) {
            for sib in siblings {
                let rfile = sib
                    .get("rfilename")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim();
                if rfile.is_empty()
                    || rfile.contains('\\')
                    || rfile.contains("..")
                    || rfile.starts_with('/')
                    || rfile.chars().any(|c| c.is_control())
                {
                    continue;
                }
                let basename = rfile.rsplit('/').next().unwrap_or(rfile);
                if !basename.to_ascii_lowercase().ends_with(".gguf")
                    || basename.to_ascii_lowercase().contains("imatrix")
                    || is_multi_shard_gguf(basename)
                {
                    continue;
                }
                let Ok(safe_filename) = sanitize_hub_filename(basename) else {
                    continue;
                };
                if !seen_names.insert(safe_filename.to_ascii_lowercase()) {
                    continue;
                }
                let encoded_path = rfile
                    .split('/')
                    .filter(|s| !s.is_empty())
                    .map(percent_encode_component)
                    .collect::<Vec<_>>()
                    .join("/");
                let dl_url = format!("{}/{}/resolve/main/{}", download_host_base, repo_id, encoded_path);
                if validate_hub_download_url(&dl_url).is_err() {
                    continue;
                }

                let role = infer_gguf_role(&safe_filename).to_string();
                let quantization = infer_gguf_quant(&safe_filename);
                let id = format!(
                    "hf-{}-{}",
                    repo_id.replace('/', "--"),
                    safe_filename.to_ascii_lowercase()
                );
                files.push(HfGgufFileEntry {
                    id,
                    filename: safe_filename,
                    quantization,
                    role,
                    url: dl_url,
                });
            }
        }

        if files.is_empty() {
            continue;
        }
        files.sort_by(|a, b| {
            quant_display_priority(&a.quantization, &a.role)
                .cmp(&quant_display_priority(&b.quantization, &b.role))
                .then_with(|| a.filename.cmp(&b.filename))
        });
        files.truncate(12);

        out.push(HfGgufRepoResult {
            repo_id: repo_id.to_string(),
            downloads,
            likes,
            updated_at,
            files,
        });
    }

    Ok(out)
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

    #[tokio::test]
    async fn e2e_multipart_parallel_download_resume_and_sha256() {
        let payload: Vec<u8> = (0..16_384u32).map(|i| ((i * 31 + 7) % 251) as u8).collect();
        let expected_sha: String = Sha256::digest(&payload)
            .iter()
            .map(|b| format!("{:02x}", b))
            .collect();

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let p_clone = Arc::new(payload.clone());
        let range_gets = Arc::new(AtomicU64::new(0));
        let range_gets_srv = Arc::clone(&range_gets);

        let srv = tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let data = Arc::clone(&p_clone);
                let counter = Arc::clone(&range_gets_srv);
                tokio::spawn(async move {
                    let mut req_buf = [0u8; 2048];
                    let Ok(n) = sock.read(&mut req_buf).await else {
                        return;
                    };
                    let req_str = String::from_utf8_lossy(&req_buf[..n]);
                    if req_str.starts_with("HEAD ") {
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nAccept-Ranges: bytes\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            data.len()
                        );
                        let _ = sock.write_all(resp.as_bytes()).await;
                        return;
                    }
                    counter.fetch_add(1, Ordering::Relaxed);
                    let (start, end) = req_str
                        .lines()
                        .find_map(|l| {
                            let lower = l.to_ascii_lowercase();
                            let rest = lower.strip_prefix("range: bytes=")?;
                            let (a, b) = rest.split_once('-')?;
                            let s = a.trim().parse::<usize>().ok()?;
                            let e = b.trim().parse::<usize>().ok().unwrap_or(data.len() - 1);
                            Some((s, e.min(data.len() - 1)))
                        })
                        .unwrap_or((0, data.len() - 1));
                    let slice = &data[start..=end];
                    let header = format!(
                        "HTTP/1.1 206 Partial Content\r\nAccept-Ranges: bytes\r\nContent-Length: {}\r\nContent-Range: bytes {}-{}/{}\r\nConnection: close\r\n\r\n",
                        slice.len(),
                        start,
                        end,
                        data.len()
                    );
                    let _ = sock.write_all(header.as_bytes()).await;
                    let _ = sock.write_all(slice).await;
                });
            }
        });

        let tmp = std::env::temp_dir().join(format!("noahs_ark_mp_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).unwrap();

        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let (_tx, rx) = oneshot::channel();
        let mut phases = Vec::new();
        let (saved, sha) = download_file_resumable_with_threshold(
            &client,
            "test-mp",
            &format!("http://127.0.0.1:{}/big.gguf", port),
            &tmp,
            "big.gguf",
            Some(&expected_sha),
            rx,
            4096,
            4,
            |ev| phases.push(ev.phase),
        )
        .await
        .unwrap();

        srv.abort();
        assert_eq!(range_gets.load(Ordering::Relaxed), 4, "expected 4 parallel Range chunk GETs");
        assert_eq!(sha, expected_sha);
        assert_eq!(std::fs::read(&saved).unwrap(), payload);
        assert!(!tmp.join("big.gguf.part").exists());
        assert!(!tmp.join("big.gguf.part.chunks.json").exists());
        assert!(phases.contains(&"verifying".to_string()));
        assert!(phases.contains(&"done".to_string()));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn hf_gguf_search_parses_siblings_infers_roles_and_skips_unsafe_or_split_files() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();

        let srv = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut req_buf = [0u8; 1024];
            let n = sock.read(&mut req_buf).await.unwrap();
            let req_line = String::from_utf8_lossy(&req_buf[..n]);
            assert!(req_line.contains("search=Qwen3%209B"));
            assert!(req_line.contains("filter=gguf"));

            let body = serde_json::json!([
                {
                    "id": "y0mes/Noahs-Ark-9B-GGUF",
                    "downloads": 4200,
                    "likes": 88,
                    "lastModified": "2026-12-15T10:00:00.000Z",
                    "siblings": [
                        { "rfilename": "README.md" },
                        { "rfilename": "Noahs-Ark-9B-Q8_0.gguf" },
                        { "rfilename": "Noahs-Ark-9B-Q4_K_M.gguf" },
                        { "rfilename": "Noahs-Ark-9B-mmproj-F16.gguf" },
                        { "rfilename": "sub/Qwen3.5-9B-DFlash-Q4_K_M.gguf" },
                        { "rfilename": "Giant-70B-Q8_0-00001-of-00002.gguf" },
                        { "rfilename": "../evil.gguf" }
                    ]
                },
                {
                    "id": "../bad-repo",
                    "downloads": 999,
                    "siblings": [{ "rfilename": "x.gguf" }]
                }
            ])
            .to_string();

            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            sock.write_all(resp.as_bytes()).await.unwrap();
        });

        let results = search_huggingface_gguf_models(
            &format!("http://127.0.0.1:{}", port),
            "Qwen3 9B",
            5,
        )
        .await
        .unwrap();
        srv.await.unwrap();

        assert_eq!(results.len(), 1);
        let repo = &results[0];
        assert_eq!(repo.repo_id, "y0mes/Noahs-Ark-9B-GGUF");
        assert_eq!(repo.downloads, 4200);
        // Split shard (00001-of-00002), README.md, and ../evil.gguf excluded; Q4_K_M sorted first
        assert_eq!(repo.files.len(), 4);
        assert_eq!(repo.files[0].filename, "Noahs-Ark-9B-Q4_K_M.gguf");
        assert_eq!(repo.files[0].quantization, "Q4_K_M");
        assert_eq!(repo.files[0].role, "main");
        assert!(repo.files.iter().any(|f| f.role == "vision" && f.filename == "Noahs-Ark-9B-mmproj-F16.gguf"));
        assert!(repo.files.iter().any(|f| f.role == "draft" && f.filename == "Qwen3.5-9B-DFlash-Q4_K_M.gguf" && f.url.ends_with("/resolve/main/sub/Qwen3.5-9B-DFlash-Q4_K_M.gguf")));
    }
}
