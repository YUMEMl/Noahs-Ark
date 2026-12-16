//! 公式 `ggml-org/llama.cpp` Windows リリース 1 クリック導入エンジン
//!
//! 外部クレートを追加せず（既存の `reqwest` / `sha2` / `flate2` のみで）以下を完結させる:
//! - GitHub Releases API（`ggml-org/llama.cpp` 固定許可）から最新 Windows x64 アセット解決
//! - CUDA 選択時は対応する `cudart` ランタイム DLL アーカイブも自動取得して同フォルダ展開
//! - Pure-Rust ストリーミング ZIP 展開（Zip Slip / Symlink / Zip Bomb / 拡張子許可リスト防御）
//! - ステージング展開→`llama-server.exe` 実在検証→アトミック配置

use crate::hub::{
    build_hub_http_client, validate_hub_dest_dir, validate_hub_download_url, DownloadProgressEvent,
};
use flate2::read::DeflateDecoder;
use futures::StreamExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::oneshot;

pub const RUNTIME_DOWNLOAD_ID: &str = "runtime-llama-cpp";
pub const LLAMA_CPP_LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/ggml-org/llama.cpp/releases/latest";

const MAX_ZIP_ENTRIES: usize = 256;
const MAX_SINGLE_FILE_BYTES: u64 = 512 * 1024 * 1024; // 512 MiB
const MAX_TOTAL_EXTRACTED_BYTES: u64 = 1536 * 1024 * 1024; // 1.5 GiB

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeAssetInfo {
    pub name: String,
    pub url: String,
    pub size_bytes: u64,
    pub sha256: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeReleaseInfo {
    pub tag: String,
    pub published_at: String,
    pub html_url: String,
    pub backend: String,
    pub primary_asset: RuntimeAssetInfo,
    pub cudart_asset: Option<RuntimeAssetInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeInstallResult {
    pub tag: String,
    pub backend: String,
    pub install_dir: String,
    pub binary_path: String,
    pub extracted_files: Vec<String>,
    pub sha256: String,
}

#[derive(Debug, Deserialize)]
struct GhReleasePayload {
    tag_name: String,
    #[serde(default)]
    published_at: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    assets: Vec<GhAssetPayload>,
}

#[derive(Debug, Deserialize)]
struct GhAssetPayload {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    digest: Option<String>,
}

/// バックエンド種別を厳格正規化（"cuda" | "vulkan" | "cpu" のみ許可）
pub fn normalize_runtime_backend(raw: &str) -> Result<&'static str, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "cuda" | "nvidia" => Ok("cuda"),
        "vulkan" => Ok("vulkan"),
        "cpu" => Ok("cpu"),
        other => Err(format!(
            "Unsupported runtime backend '{}'. Use 'cuda', 'vulkan', or 'cpu'.",
            other
        )),
    }
}

/// GitHub Release メタデータ API URL を厳格検証（`ggml-org/llama.cpp` のみ許可）
pub fn validate_github_release_api_url(raw: &str) -> Result<reqwest::Url, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(|c| c.is_control()) {
        return Err("[SECURITY_BLOCKED] Release API URL is empty or invalid.".to_string());
    }
    let parsed = reqwest::Url::parse(trimmed)
        .map_err(|e| format!("Invalid release API URL: {}", e))?;
    let host = parsed
        .host_str()
        .ok_or_else(|| "Release API URL missing host.".to_string())?
        .to_ascii_lowercase();

    #[cfg(test)]
    if parsed.scheme() == "http" && matches!(host.as_str(), "127.0.0.1" | "localhost" | "::1") {
        return Ok(parsed);
    }

    if parsed.scheme() != "https" || host != "api.github.com" {
        return Err(format!(
            "[SECURITY_BLOCKED] Runtime release metadata must come from https://api.github.com (got '{}').",
            host
        ));
    }
    if !parsed
        .path()
        .starts_with("/repos/ggml-org/llama.cpp/releases")
    {
        return Err(format!(
            "[SECURITY_BLOCKED] Runtime release metadata restricted to ggml-org/llama.cpp (got '{}').",
            parsed.path()
        ));
    }
    Ok(parsed)
}

/// GitHub Releases API の `digest: "sha256:<64hex>"` を抽出・検証
fn parse_github_sha256_digest(digest: Option<&str>) -> Option<String> {
    let raw = digest?.trim();
    let hex = raw.strip_prefix("sha256:")?.trim();
    if hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(hex.to_ascii_lowercase())
    } else {
        None
    }
}

fn sanitize_tag_segment(tag: &str) -> Result<String, String> {
    let cleaned: String = tag
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        .take(48)
        .collect();
    if cleaned.is_empty() || cleaned.starts_with('.') || cleaned.contains("..") {
        return Err(format!("Unsafe release tag name: '{}'", tag));
    }
    Ok(cleaned)
}

fn sanitize_zip_filename(raw: &str) -> Result<String, String> {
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
        || !name.to_ascii_lowercase().ends_with(".zip")
    {
        return Err(format!(
            "[SECURITY_BLOCKED] Unsafe runtime archive filename: '{}'",
            name
        ));
    }
    Ok(name.to_string())
}

fn extract_cuda_ver_key(lower_name: &str) -> Option<(u32, u32)> {
    let idx = lower_name.find("cuda-")?;
    let rest = &lower_name[idx + 5..];
    let ver_token = rest.split('-').next()?;
    let mut parts = ver_token.split('.');
    let major = parts.next()?.parse::<u32>().ok()?;
    let minor = parts.next().and_then(|p| p.parse::<u32>().ok()).unwrap_or(0);
    Some((major, minor))
}

fn to_asset_info(asset: &GhAssetPayload) -> Result<RuntimeAssetInfo, String> {
    validate_hub_download_url(&asset.browser_download_url)?;
    sanitize_zip_filename(&asset.name)?;
    Ok(RuntimeAssetInfo {
        name: asset.name.clone(),
        url: asset.browser_download_url.clone(),
        size_bytes: asset.size,
        sha256: parse_github_sha256_digest(asset.digest.as_deref()),
    })
}

/// Windows x64 向け公式アセットを選択（CUDA 時は対応する cudart DLL ZIP も自動ペアリング）
fn select_windows_runtime_assets(
    assets: &[GhAssetPayload],
    backend: &str,
) -> Result<(RuntimeAssetInfo, Option<RuntimeAssetInfo>), String> {
    let is_win_x64_zip = |name: &str| {
        let lower = name.to_ascii_lowercase();
        lower.ends_with(".zip")
            && lower.contains("-win-")
            && lower.contains("x64")
            && !lower.contains("arm64")
            && !lower.contains("aarch64")
    };

    match backend {
        "cuda" => {
            let mut cuda_bins: Vec<&GhAssetPayload> = assets
                .iter()
                .filter(|a| {
                    let l = a.name.to_ascii_lowercase();
                    is_win_x64_zip(&a.name)
                        && !l.starts_with("cudart-")
                        && l.contains("-bin-win-cuda-")
                })
                .collect();
            // CUDA 12.x 最新を優先、無ければ最高バージョン
            cuda_bins.sort_by_key(|a| {
                let l = a.name.to_ascii_lowercase();
                let (maj, min) = extract_cuda_ver_key(&l).unwrap_or((0, 0));
                let prefer_12 = if maj == 12 { 1u8 } else { 0u8 };
                (prefer_12, maj, min)
            });
            let primary_raw = cuda_bins.pop().ok_or_else(|| {
                "No Windows x64 CUDA zip asset found in latest llama.cpp release.".to_string()
            })?;
            let primary = to_asset_info(primary_raw)?;
            let target_ver = extract_cuda_ver_key(&primary.name.to_ascii_lowercase());

            let mut cudarts: Vec<&GhAssetPayload> = assets
                .iter()
                .filter(|a| {
                    let l = a.name.to_ascii_lowercase();
                    is_win_x64_zip(&a.name) && l.starts_with("cudart-") && l.contains("cuda-")
                })
                .collect();
            cudarts.sort_by_key(|a| {
                let ver = extract_cuda_ver_key(&a.name.to_ascii_lowercase());
                let exact = if target_ver.is_some() && ver == target_ver {
                    1u8
                } else {
                    0u8
                };
                let (maj, min) = ver.unwrap_or((0, 0));
                (exact, maj, min)
            });
            let cudart = match cudarts.pop() {
                Some(raw) => Some(to_asset_info(raw)?),
                None => None,
            };
            Ok((primary, cudart))
        }
        "vulkan" => {
            let primary_raw = assets
                .iter()
                .find(|a| {
                    let l = a.name.to_ascii_lowercase();
                    is_win_x64_zip(&a.name) && l.contains("-bin-win-vulkan-")
                })
                .ok_or_else(|| {
                    "No Windows x64 Vulkan zip asset found in latest llama.cpp release.".to_string()
                })?;
            Ok((to_asset_info(primary_raw)?, None))
        }
        "cpu" => {
            let primary_raw = assets
                .iter()
                .find(|a| {
                    let l = a.name.to_ascii_lowercase();
                    is_win_x64_zip(&a.name) && l.contains("-bin-win-cpu-")
                })
                .or_else(|| {
                    assets.iter().find(|a| {
                        let l = a.name.to_ascii_lowercase();
                        is_win_x64_zip(&a.name) && l.contains("-bin-win-avx2-")
                    })
                })
                .ok_or_else(|| {
                    "No Windows x64 CPU zip asset found in latest llama.cpp release.".to_string()
                })?;
            Ok((to_asset_info(primary_raw)?, None))
        }
        other => Err(format!("Unsupported runtime backend: {}", other)),
    }
}

/// リダイレクト無効のメタデータ専用 HTTP クライアント（企業プロキシ対応・ループバック直結）
fn build_metadata_http_client() -> reqwest::Client {
    let mut builder = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .timeout(std::time::Duration::from_secs(20));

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

    builder.build().unwrap_or_else(|_| reqwest::Client::new())
}

/// 公式 `ggml-org/llama.cpp` 最新リリース情報を取得し、対象バックエンドの ZIP アセットを解決する
pub async fn fetch_latest_llama_cpp_release(
    api_url: &str,
    backend_raw: &str,
) -> Result<RuntimeReleaseInfo, String> {
    let backend = normalize_runtime_backend(backend_raw)?;
    validate_github_release_api_url(api_url)?;

    let client = build_metadata_http_client();
    let resp = client
        .get(api_url)
        .header(reqwest::header::USER_AGENT, "Noahs-Ark-RuntimeHub/3.0")
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("Failed to query llama.cpp releases API: {}", e))?;

    if !resp.status().is_success() {
        return Err(format!(
            "GitHub Releases API returned HTTP {}",
            resp.status()
        ));
    }

    let body = resp
        .bytes()
        .await
        .map_err(|e| format!("Failed reading release API response: {}", e))?;
    if body.len() > 2 * 1024 * 1024 {
        return Err("[SECURITY_BLOCKED] Release metadata payload exceeded 2 MB limit.".to_string());
    }

    let payload: GhReleasePayload = serde_json::from_slice(&body)
        .map_err(|e| format!("Failed parsing llama.cpp release JSON: {}", e))?;
    let safe_tag = sanitize_tag_segment(&payload.tag_name)?;
    let (primary_asset, cudart_asset) = select_windows_runtime_assets(&payload.assets, backend)?;

    Ok(RuntimeReleaseInfo {
        tag: safe_tag,
        published_at: payload.published_at,
        html_url: payload.html_url,
        backend: backend.to_string(),
        primary_asset,
        cudart_asset,
    })
}

fn read_u16_le(slice: &[u8], off: usize) -> Result<u16, String> {
    let bytes: [u8; 2] = slice
        .get(off..off + 2)
        .ok_or_else(|| "Truncated ZIP header (u16).".to_string())?
        .try_into()
        .map_err(|_| "Invalid ZIP u16 slice.".to_string())?;
    Ok(u16::from_le_bytes(bytes))
}

fn read_u32_le(slice: &[u8], off: usize) -> Result<u32, String> {
    let bytes: [u8; 4] = slice
        .get(off..off + 4)
        .ok_or_else(|| "Truncated ZIP header (u32).".to_string())?
        .try_into()
        .map_err(|_| "Invalid ZIP u32 slice.".to_string())?;
    Ok(u32::from_le_bytes(bytes))
}

fn read_u64_le(slice: &[u8], off: usize) -> Result<u64, String> {
    let bytes: [u8; 8] = slice
        .get(off..off + 8)
        .ok_or_else(|| "Truncated ZIP64 header (u64).".to_string())?
        .try_into()
        .map_err(|_| "Invalid ZIP64 u64 slice.".to_string())?;
    Ok(u64::from_le_bytes(bytes))
}

/// ZIP エントリ名を厳格検証し、展開許可ファイルであれば安全なベース名を返す
fn validate_and_classify_zip_entry(raw_name: &str) -> Result<Option<String>, String> {
    if raw_name.is_empty()
        || raw_name.len() > 240
        || raw_name.chars().any(|c| c.is_control())
        || raw_name.starts_with('/')
        || raw_name.starts_with('\\')
        || raw_name.contains('\\')
        || raw_name.contains(':')
    {
        return Err(format!(
            "[SECURITY_BLOCKED] Unsafe ZIP entry path rejected: '{}'",
            raw_name
        ));
    }

    for seg in raw_name.split('/') {
        if seg == ".." {
            return Err(format!(
                "[SECURITY_BLOCKED] ZIP Slip traversal rejected: '{}'",
                raw_name
            ));
        }
    }

    if raw_name.ends_with('/') {
        return Ok(None);
    }

    let base = raw_name.rsplit('/').next().unwrap_or_default().trim();
    if base.is_empty() || base == "." || base == ".." || base.starts_with('.') {
        return Err(format!(
            "[SECURITY_BLOCKED] Invalid ZIP entry basename: '{}'",
            raw_name
        ));
    }

    let lower = base.to_ascii_lowercase();
    let allowed = lower.ends_with(".exe")
        || lower.ends_with(".dll")
        || lower.ends_with(".txt")
        || lower.ends_with(".md")
        || lower.starts_with("license");

    if !allowed {
        // 実行可能スクリプト・ショートカット等は即ブロック、その他付帯ファイルは無視
        let dangerous = lower.ends_with(".bat")
            || lower.ends_with(".cmd")
            || lower.ends_with(".ps1")
            || lower.ends_with(".vbs")
            || lower.ends_with(".js")
            || lower.ends_with(".msi")
            || lower.ends_with(".lnk")
            || lower.ends_with(".scr")
            || lower.ends_with(".com");
        if dangerous {
            return Err(format!(
                "[SECURITY_BLOCKED] Prohibited script/payload inside runtime ZIP: '{}'",
                raw_name
            ));
        }
        return Ok(None);
    }

    Ok(Some(base.to_string()))
}

struct ZipEntryMeta {
    basename: String,
    compression_method: u16,
    compressed_size: u64,
    uncompressed_size: u64,
    local_header_offset: u64,
}

fn parse_zip64_extra(
    extra: &[u8],
    need_uncomp: bool,
    need_comp: bool,
    need_offset: bool,
) -> (Option<u64>, Option<u64>, Option<u64>) {
    let mut pos = 0usize;
    while pos + 4 <= extra.len() {
        let Ok(tag) = read_u16_le(extra, pos) else {
            break;
        };
        let Ok(len) = read_u16_le(extra, pos + 2) else {
            break;
        };
        let body_start = pos + 4;
        let body_end = body_start.saturating_add(len as usize);
        if body_end > extra.len() {
            break;
        }
        if tag == 0x0001 {
            let body = &extra[body_start..body_end];
            let mut cur = 0usize;
            let uncomp = if need_uncomp && cur + 8 <= body.len() {
                let v = read_u64_le(body, cur).ok();
                cur += 8;
                v
            } else {
                None
            };
            let comp = if need_comp && cur + 8 <= body.len() {
                let v = read_u64_le(body, cur).ok();
                cur += 8;
                v
            } else {
                None
            };
            let off = if need_offset && cur + 8 <= body.len() {
                read_u64_le(body, cur).ok()
            } else {
                None
            };
            return (uncomp, comp, off);
        }
        pos = body_end;
    }
    (None, None, None)
}

/// 堅牢な Pure-Rust ストリーミング ZIP 展開（Zip Slip / Symlink / Zip Bomb / 拡張子検証付き）
pub fn extract_runtime_zip_secure(
    zip_path: &Path,
    dest_dir: &Path,
) -> Result<Vec<String>, String> {
    extract_runtime_zip_secure_with_limits(
        zip_path,
        dest_dir,
        MAX_ZIP_ENTRIES,
        MAX_SINGLE_FILE_BYTES,
        MAX_TOTAL_EXTRACTED_BYTES,
    )
}

fn extract_runtime_zip_secure_with_limits(
    zip_path: &Path,
    dest_dir: &Path,
    max_entries: usize,
    max_single_bytes: u64,
    max_total_bytes: u64,
) -> Result<Vec<String>, String> {
    validate_hub_dest_dir(dest_dir)?;
    std::fs::create_dir_all(dest_dir)
        .map_err(|e| format!("Failed creating runtime extract directory: {}", e))?;
    if crate::tools::is_symlink_or_junction(dest_dir) {
        return Err("[SECURITY_BLOCKED] Extraction directory cannot be a symlink/junction.".to_string());
    }

    let mut file = File::open(zip_path)
        .map_err(|e| format!("Failed opening downloaded runtime ZIP: {}", e))?;
    let file_len = file
        .metadata()
        .map_err(|e| format!("Failed reading ZIP metadata: {}", e))?
        .len();
    if file_len < 22 {
        return Err("Downloaded file is too small to be a valid ZIP archive.".to_string());
    }

    // 1. EOCD (0x06054b50) を末尾最大 65,557 バイトから探索
    let tail_len = file_len.min(65535 + 22) as usize;
    let tail_start = file_len - tail_len as u64;
    file.seek(SeekFrom::Start(tail_start))
        .map_err(|e| format!("Failed seeking ZIP EOCD: {}", e))?;
    let mut tail = vec![0u8; tail_len];
    file.read_exact(&mut tail)
        .map_err(|e| format!("Failed reading ZIP tail: {}", e))?;

    let mut eocd_rel: Option<usize> = None;
    for i in (0..=tail_len.saturating_sub(22)).rev() {
        if &tail[i..i + 4] == b"PK\x05\x06" {
            let comment_len = read_u16_le(&tail, i + 20)? as usize;
            if i + 22 + comment_len == tail_len {
                eocd_rel = Some(i);
                break;
            }
        }
    }
    let eocd_pos =
        eocd_rel.ok_or_else(|| "Invalid ZIP archive: EOCD signature not found.".to_string())?;
    let eocd_abs = tail_start + eocd_pos as u64;

    let mut cd_entries = read_u16_le(&tail, eocd_pos + 10)? as u64;
    let mut cd_size = read_u32_le(&tail, eocd_pos + 12)? as u64;
    let mut cd_offset = read_u32_le(&tail, eocd_pos + 16)? as u64;

    // ZIP64 対応
    if (cd_entries == 0xFFFF || cd_size == 0xFFFF_FFFF || cd_offset == 0xFFFF_FFFF)
        && eocd_abs >= 20
    {
        file.seek(SeekFrom::Start(eocd_abs - 20))
            .map_err(|e| format!("Failed seeking ZIP64 locator: {}", e))?;
        let mut loc = [0u8; 20];
        file.read_exact(&mut loc)
            .map_err(|e| format!("Failed reading ZIP64 locator: {}", e))?;
        if &loc[0..4] == b"PK\x06\x07" {
            let z64_eocd_off = read_u64_le(&loc, 8)?;
            file.seek(SeekFrom::Start(z64_eocd_off))
                .map_err(|e| format!("Failed seeking ZIP64 EOCD: {}", e))?;
            let mut z64 = [0u8; 56];
            file.read_exact(&mut z64)
                .map_err(|e| format!("Failed reading ZIP64 EOCD: {}", e))?;
            if &z64[0..4] != b"PK\x06\x06" {
                return Err("Corrupt ZIP64 EOCD signature.".to_string());
            }
            cd_entries = read_u64_le(&z64, 32)?;
            cd_size = read_u64_le(&z64, 40)?;
            cd_offset = read_u64_le(&z64, 48)?;
        }
    }

    if cd_entries as usize > max_entries * 4 {
        return Err(format!(
            "[SECURITY_BLOCKED] ZIP contains too many entries ({}).",
            cd_entries
        ));
    }
    if cd_size > 16 * 1024 * 1024 || cd_offset.saturating_add(cd_size) > file_len {
        return Err("[SECURITY_BLOCKED] Invalid or oversized ZIP central directory.".to_string());
    }

    // 2. Central Directory 全エントリを解析＆セキュリティ検証
    file.seek(SeekFrom::Start(cd_offset))
        .map_err(|e| format!("Failed seeking ZIP central directory: {}", e))?;
    let mut cd_buf = vec![0u8; cd_size as usize];
    file.read_exact(&mut cd_buf)
        .map_err(|e| format!("Failed reading ZIP central directory: {}", e))?;

    let mut entries: Vec<ZipEntryMeta> = Vec::new();
    let mut pos = 0usize;
    for _ in 0..cd_entries {
        if pos + 46 > cd_buf.len() || &cd_buf[pos..pos + 4] != b"PK\x01\x02" {
            return Err("Corrupt ZIP central directory entry.".to_string());
        }
        let compression_method = read_u16_le(&cd_buf, pos + 10)?;
        let comp32 = read_u32_le(&cd_buf, pos + 20)?;
        let uncomp32 = read_u32_le(&cd_buf, pos + 24)?;
        let name_len = read_u16_le(&cd_buf, pos + 28)? as usize;
        let extra_len = read_u16_le(&cd_buf, pos + 30)? as usize;
        let comment_len = read_u16_le(&cd_buf, pos + 32)? as usize;
        let external_attrs = read_u32_le(&cd_buf, pos + 38)?;
        let lfh_off32 = read_u32_le(&cd_buf, pos + 42)?;

        let name_start = pos + 46;
        let name_end = name_start + name_len;
        let extra_end = name_end + extra_len;
        let next_pos = extra_end + comment_len;
        if next_pos > cd_buf.len() {
            return Err("Truncated ZIP central directory metadata.".to_string());
        }

        // Unix symlink (S_IFLNK = 0o120000) を全面拒否
        let unix_mode = (external_attrs >> 16) & 0o170000;
        if unix_mode == 0o120000 {
            return Err("[SECURITY_BLOCKED] Symlink entry inside runtime ZIP is prohibited.".to_string());
        }

        let raw_name = std::str::from_utf8(&cd_buf[name_start..name_end])
            .map_err(|_| "[SECURITY_BLOCKED] Non-UTF8 ZIP entry name rejected.".to_string())?;
        let extra_slice = &cd_buf[name_end..extra_end];
        pos = next_pos;

        let Some(basename) = validate_and_classify_zip_entry(raw_name)? else {
            continue;
        };

        let (z64_uncomp, z64_comp, z64_off) = parse_zip64_extra(
            extra_slice,
            uncomp32 == 0xFFFF_FFFF,
            comp32 == 0xFFFF_FFFF,
            lfh_off32 == 0xFFFF_FFFF,
        );
        let compressed_size = z64_comp.unwrap_or(comp32 as u64);
        let uncompressed_size = z64_uncomp.unwrap_or(uncomp32 as u64);
        let local_header_offset = z64_off.unwrap_or(lfh_off32 as u64);

        if uncompressed_size > max_single_bytes {
            return Err(format!(
                "[SECURITY_BLOCKED] ZIP entry '{}' exceeds max single-file size ({} bytes).",
                basename, uncompressed_size
            ));
        }
        if entries.len() >= max_entries {
            return Err(format!(
                "[SECURITY_BLOCKED] ZIP exceeds maximum allowed extracted files ({}).",
                max_entries
            ));
        }

        entries.push(ZipEntryMeta {
            basename,
            compression_method,
            compressed_size,
            uncompressed_size,
            local_header_offset,
        });
    }

    // 3. ストリーミング展開（ヘッダ偽装に備え実展開バイト数も厳格上限強制）
    let mut extracted_names: Vec<String> = Vec::new();
    let mut total_extracted: u64 = 0;

    for entry in entries {
        file.seek(SeekFrom::Start(entry.local_header_offset))
            .map_err(|e| format!("Failed seeking local ZIP header: {}", e))?;
        let mut lfh = [0u8; 30];
        file.read_exact(&mut lfh)
            .map_err(|e| format!("Failed reading local ZIP header: {}", e))?;
        if &lfh[0..4] != b"PK\x03\x04" {
            return Err("Corrupt ZIP local file header signature.".to_string());
        }
        let lfh_name_len = read_u16_le(&lfh, 26)? as u64;
        let lfh_extra_len = read_u16_le(&lfh, 28)? as u64;
        let data_start = entry
            .local_header_offset
            .saturating_add(30)
            .saturating_add(lfh_name_len)
            .saturating_add(lfh_extra_len);
        if data_start.saturating_add(entry.compressed_size) > file_len {
            return Err("[SECURITY_BLOCKED] ZIP entry payload extends past archive EOF.".to_string());
        }
        file.seek(SeekFrom::Start(data_start))
            .map_err(|e| format!("Failed seeking ZIP payload: {}", e))?;

        let out_path = dest_dir.join(&entry.basename);
        if crate::tools::is_symlink_or_junction(&out_path) {
            return Err("[SECURITY_BLOCKED] Refusing to write through a symlink.".to_string());
        }
        let mut out_file = File::create(&out_path)
            .map_err(|e| format!("Failed creating extracted file '{}': {}", entry.basename, e))?;

        let remaining_total = max_total_bytes.saturating_sub(total_extracted);
        let entry_cap = max_single_bytes.min(remaining_total);

        let copy_bounded = |reader: &mut dyn Read, out: &mut File| -> Result<u64, String> {
            let mut limited = reader.take(entry_cap.saturating_add(1));
            let mut buf = [0u8; 64 * 1024];
            let mut written: u64 = 0;
            loop {
                let n = limited
                    .read(&mut buf)
                    .map_err(|e| format!("Failed decompressing '{}': {}", entry.basename, e))?;
                if n == 0 {
                    break;
                }
                written = written.saturating_add(n as u64);
                if written > entry_cap {
                    return Err(format!(
                        "[SECURITY_BLOCKED] ZIP bomb / uncompressed size limit exceeded on '{}'.",
                        entry.basename
                    ));
                }
                out.write_all(&buf[..n])
                    .map_err(|e| format!("Failed writing '{}': {}", entry.basename, e))?;
            }
            Ok(written)
        };

        let written = match entry.compression_method {
            0 => {
                let mut bounded_raw = (&file).take(entry.compressed_size);
                copy_bounded(&mut bounded_raw, &mut out_file)?
            }
            8 => {
                let bounded_raw = (&file).take(entry.compressed_size);
                let mut decoder = DeflateDecoder::new(bounded_raw);
                copy_bounded(&mut decoder, &mut out_file)?
            }
            method => {
                return Err(format!(
                    "Unsupported ZIP compression method {} on '{}'.",
                    method, entry.basename
                ));
            }
        };

        // 宣言サイズが 0 以外で実展開サイズと乖離する場合も不正改ざんとして弾く
        if entry.uncompressed_size > 0 && written != entry.uncompressed_size {
            let _ = std::fs::remove_file(&out_path);
            return Err(format!(
                "[SECURITY_BLOCKED] ZIP size mismatch on '{}' (header {}, actual {}).",
                entry.basename, entry.uncompressed_size, written
            ));
        }

        out_file
            .flush()
            .map_err(|e| format!("Failed flushing '{}': {}", entry.basename, e))?;
        total_extracted = total_extracted.saturating_add(written);
        extracted_names.push(entry.basename);
    }

    Ok(extracted_names)
}

async fn compute_sha256(path: &Path) -> Result<String, String> {
    let mut f = tokio::fs::File::open(path)
        .await
        .map_err(|e| format!("Failed opening archive for SHA-256: {}", e))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = f
            .read(&mut buf)
            .await
            .map_err(|e| format!("Failed reading archive for SHA-256: {}", e))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{:02x}", b))
        .collect())
}

#[allow(clippy::too_many_arguments)]
async fn download_zip_asset<F>(
    client: &reqwest::Client,
    asset: &RuntimeAssetInfo,
    cache_dir: &Path,
    bytes_offset: u64,
    combined_total: u64,
    cancel_rx: &mut oneshot::Receiver<()>,
    on_progress: &mut F,
) -> Result<(PathBuf, String, u64), String>
where
    F: FnMut(DownloadProgressEvent),
{
    validate_hub_download_url(&asset.url)?;
    let safe_name = sanitize_zip_filename(&asset.name)?;
    validate_hub_dest_dir(cache_dir)?;
    tokio::fs::create_dir_all(cache_dir)
        .await
        .map_err(|e| format!("Failed creating runtime cache directory: {}", e))?;

    let part_path = cache_dir.join(format!("{}.part", safe_name));
    let final_path = cache_dir.join(&safe_name);
    if crate::tools::is_symlink_or_junction(&part_path)
        || crate::tools::is_symlink_or_junction(&final_path)
    {
        return Err("[SECURITY_BLOCKED] Refusing to overwrite symlink in runtime cache.".to_string());
    }

    let mut existing = tokio::fs::metadata(&part_path)
        .await
        .map(|m| m.len())
        .unwrap_or(0);
    let mut req = client
        .get(&asset.url)
        .header(reqwest::header::USER_AGENT, "Noahs-Ark-RuntimeHub/3.0");
    if existing > 0 {
        req = req.header(reqwest::header::RANGE, format!("bytes={}-", existing));
    }

    let resp = req
        .send()
        .await
        .map_err(|e| format!("Runtime download request failed: {}", e))?;
    let status = resp.status();
    if status == reqwest::StatusCode::RANGE_NOT_SATISFIABLE {
        let _ = tokio::fs::remove_file(&part_path).await;
        return Err("Partial runtime archive exceeded remote size; cleared .part — please retry.".to_string());
    }
    if !status.is_success() && status != reqwest::StatusCode::PARTIAL_CONTENT {
        return Err(format!("Runtime download failed with HTTP {}", status));
    }

    let resumed = status == reqwest::StatusCode::PARTIAL_CONTENT && existing > 0;
    if !resumed {
        existing = 0;
    }

    let mut file = if resumed {
        tokio::fs::OpenOptions::new()
            .append(true)
            .open(&part_path)
            .await
            .map_err(|e| format!("Failed opening partial runtime archive: {}", e))?
    } else {
        tokio::fs::File::create(&part_path)
            .await
            .map_err(|e| format!("Failed creating partial runtime archive: {}", e))?
    };

    let resp_len = resp.content_length().unwrap_or(asset.size_bytes);
    let asset_total = if resumed {
        existing.saturating_add(resp_len)
    } else {
        resp_len
    };
    let effective_total = combined_total.max(bytes_offset.saturating_add(asset_total));
    let mut downloaded_this = existing;
    let mut stream = resp.bytes_stream();
    let mut last_emit = std::time::Instant::now()
        .checked_sub(std::time::Duration::from_secs(1))
        .unwrap_or_else(std::time::Instant::now);

    loop {
        tokio::select! {
            _ = &mut *cancel_rx => {
                let _ = file.flush().await;
                on_progress(DownloadProgressEvent {
                    id: RUNTIME_DOWNLOAD_ID.to_string(),
                    filename: safe_name,
                    downloaded_bytes: bytes_offset.saturating_add(downloaded_this),
                    total_bytes: effective_total,
                    percent: 0.0,
                    phase: "cancelled".to_string(),
                    saved_path: None,
                    sha256: None,
                    error: None,
                });
                return Err("Runtime installation cancelled by user.".to_string());
            }
            next = stream.next() => {
                match next {
                    Some(Ok(chunk)) => {
                        file.write_all(&chunk)
                            .await
                            .map_err(|e| format!("Failed writing runtime archive: {}", e))?;
                        downloaded_this = downloaded_this.saturating_add(chunk.len() as u64);
                        if last_emit.elapsed() >= std::time::Duration::from_millis(120) {
                            last_emit = std::time::Instant::now();
                            let agg = bytes_offset.saturating_add(downloaded_this);
                            on_progress(DownloadProgressEvent {
                                id: RUNTIME_DOWNLOAD_ID.to_string(),
                                filename: safe_name.clone(),
                                downloaded_bytes: agg,
                                total_bytes: effective_total,
                                percent: if effective_total > 0 {
                                    ((agg as f64 / effective_total as f64) * 100.0).min(100.0)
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
                        return Err(format!("Runtime download stream interrupted: {}", err));
                    }
                    None => break,
                }
            }
        }
    }

    file.flush()
        .await
        .map_err(|e| format!("Failed flushing runtime archive: {}", e))?;
    drop(file);

    on_progress(DownloadProgressEvent {
        id: RUNTIME_DOWNLOAD_ID.to_string(),
        filename: safe_name.clone(),
        downloaded_bytes: bytes_offset.saturating_add(downloaded_this),
        total_bytes: effective_total,
        percent: 100.0,
        phase: "verifying".to_string(),
        saved_path: None,
        sha256: None,
        error: None,
    });

    let Some(expected) = asset
        .sha256
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        let _ = tokio::fs::remove_file(&part_path).await;
        return Err(format!(
            "[SECURITY_BLOCKED] Missing SHA-256 digest metadata for {}; refusing unverified runtime archive.",
            safe_name
        ));
    };
    let actual_sha = compute_sha256(&part_path).await?;
    if !actual_sha.eq_ignore_ascii_case(expected) {
        let _ = tokio::fs::remove_file(&part_path).await;
        return Err(format!(
            "SHA-256 mismatch on {}: expected {}, got {}",
            safe_name, expected, actual_sha
        ));
    }

    if final_path.exists() {
        let _ = tokio::fs::remove_file(&final_path).await;
    }
    tokio::fs::rename(&part_path, &final_path)
        .await
        .map_err(|e| format!("Failed finalizing runtime archive: {}", e))?;

    Ok((final_path, actual_sha, downloaded_this))
}

/// 公式 `llama.cpp` Windows ランタイムを取得・検証・安全展開し、`llama-server.exe` の絶対パスを返す
pub async fn install_llama_runtime_from_api<F>(
    api_url: &str,
    backend_raw: &str,
    runtime_root: &Path,
    mut cancel_rx: oneshot::Receiver<()>,
    mut on_progress: F,
) -> Result<RuntimeInstallResult, String>
where
    F: FnMut(DownloadProgressEvent),
{
    let backend = normalize_runtime_backend(backend_raw)?;
    validate_hub_dest_dir(runtime_root)?;

    on_progress(DownloadProgressEvent {
        id: RUNTIME_DOWNLOAD_ID.to_string(),
        filename: format!("llama.cpp ({})", backend),
        downloaded_bytes: 0,
        total_bytes: 0,
        percent: 0.0,
        phase: "fetching".to_string(),
        saved_path: None,
        sha256: None,
        error: None,
    });

    let release = fetch_latest_llama_cpp_release(api_url, backend).await?;
    let client = build_hub_http_client();
    let cache_dir = runtime_root.join(".cache");
    let combined_total = release
        .primary_asset
        .size_bytes
        .saturating_add(release.cudart_asset.as_ref().map(|a| a.size_bytes).unwrap_or(0));

    let (primary_zip, primary_sha, primary_bytes) = download_zip_asset(
        &client,
        &release.primary_asset,
        &cache_dir,
        0,
        combined_total,
        &mut cancel_rx,
        &mut on_progress,
    )
    .await?;

    let cudart_zip = if let Some(ref cudart) = release.cudart_asset {
        let (path, _sha, _bytes) = download_zip_asset(
            &client,
            cudart,
            &cache_dir,
            primary_bytes,
            combined_total,
            &mut cancel_rx,
            &mut on_progress,
        )
        .await?;
        Some(path)
    } else {
        None
    };

    on_progress(DownloadProgressEvent {
        id: RUNTIME_DOWNLOAD_ID.to_string(),
        filename: release.primary_asset.name.clone(),
        downloaded_bytes: combined_total.max(primary_bytes),
        total_bytes: combined_total.max(primary_bytes),
        percent: 100.0,
        phase: "extracting".to_string(),
        saved_path: None,
        sha256: Some(primary_sha.clone()),
        error: None,
    });

    let folder_name = format!("{}-{}", release.tag, backend);
    let final_dir = runtime_root.join(&folder_name);
    let staging_dir = runtime_root.join(format!("{}.staging", folder_name));

    if staging_dir.exists() {
        let _ = tokio::fs::remove_dir_all(&staging_dir).await;
    }

    let p_zip = primary_zip.clone();
    let c_zip = cudart_zip.clone();
    let s_dir = staging_dir.clone();
    let extracted_files = tokio::task::spawn_blocking(move || -> Result<Vec<String>, String> {
        let mut files = extract_runtime_zip_secure(&p_zip, &s_dir)?;
        if let Some(cz) = c_zip {
            let extra = extract_runtime_zip_secure(&cz, &s_dir)?;
            files.extend(extra);
        }
        files.sort();
        files.dedup();
        Ok(files)
    })
    .await
    .map_err(|e| format!("Runtime extraction task failed: {}", e))??;

    // llama-server.exe の存在と非空サイズを必須検証
    let staged_binary = staging_dir.join("llama-server.exe");
    let bin_meta = tokio::fs::metadata(&staged_binary).await.map_err(|_| {
        "Extracted archive did not contain llama-server.exe — aborting installation.".to_string()
    })?;
    if bin_meta.len() == 0 {
        let _ = tokio::fs::remove_dir_all(&staging_dir).await;
        return Err("Extracted llama-server.exe is empty — aborting installation.".to_string());
    }

    if final_dir.exists() {
        let _ = tokio::fs::remove_dir_all(&final_dir).await;
    }
    tokio::fs::rename(&staging_dir, &final_dir)
        .await
        .map_err(|e| format!("Failed activating extracted runtime directory: {}", e))?;

    // 展開完了後に一時 ZIP を自動掃除
    let _ = tokio::fs::remove_file(&primary_zip).await;
    if let Some(cz) = cudart_zip {
        let _ = tokio::fs::remove_file(&cz).await;
    }

    let final_binary = final_dir.join("llama-server.exe");
    let final_binary_str = final_binary.to_string_lossy().to_string();

    on_progress(DownloadProgressEvent {
        id: RUNTIME_DOWNLOAD_ID.to_string(),
        filename: release.primary_asset.name,
        downloaded_bytes: combined_total.max(primary_bytes),
        total_bytes: combined_total.max(primary_bytes),
        percent: 100.0,
        phase: "done".to_string(),
        saved_path: Some(final_binary_str.clone()),
        sha256: Some(primary_sha.clone()),
        error: None,
    });

    Ok(RuntimeInstallResult {
        tag: release.tag,
        backend: backend.to_string(),
        install_dir: final_dir.to_string_lossy().to_string(),
        binary_path: final_binary_str,
        extracted_files,
        sha256: primary_sha,
    })
}

/// インストール済み `runtime/llama-cpp/<tag>-<backend>/llama-server.exe` を最新順で探索
pub fn find_installed_managed_runtime(runtime_root: &Path) -> Option<PathBuf> {
    let entries = std::fs::read_dir(runtime_root).ok()?;
    let mut candidates: Vec<(std::time::SystemTime, PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if name_str.starts_with('.') || name_str.ends_with(".staging") {
            continue;
        }
        let bin = path.join("llama-server.exe");
        if bin.is_file() {
            let mtime = std::fs::metadata(&bin)
                .and_then(|m| m.modified())
                .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
            candidates.push((mtime, bin));
        }
    }
    candidates.sort_by_key(|a| std::cmp::Reverse(a.0));
    candidates.into_iter().next().map(|(_, p)| p)
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::write::DeflateEncoder;
    use flate2::Compression;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    /// テスト用ミニマル ZIP ビルダー（Stored / Deflate / 任意外部属性・任意エントリ名対応）
    fn build_test_zip(entries: &[(&str, &[u8], u16, u32)]) -> Vec<u8> {
        let mut out: Vec<u8> = Vec::new();
        let mut cd: Vec<u8> = Vec::new();

        for &(name, data, method, ext_attrs) in entries {
            let payload: Vec<u8> = if method == 8 {
                let mut enc = DeflateEncoder::new(Vec::new(), Compression::default());
                enc.write_all(data).unwrap();
                enc.finish().unwrap()
            } else {
                data.to_vec()
            };
            let local_off = out.len() as u32;
            let name_bytes = name.as_bytes();

            // Local File Header
            out.extend_from_slice(b"PK\x03\x04");
            out.extend_from_slice(&20u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&method.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u32.to_le_bytes()); // crc32 ignored by extractor
            out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(name_bytes);
            out.extend_from_slice(&payload);

            // Central Directory Header
            cd.extend_from_slice(b"PK\x01\x02");
            cd.extend_from_slice(&0x0314u16.to_le_bytes()); // version made by Unix
            cd.extend_from_slice(&20u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&method.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u32.to_le_bytes());
            cd.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            cd.extend_from_slice(&(data.len() as u32).to_le_bytes());
            cd.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&ext_attrs.to_le_bytes());
            cd.extend_from_slice(&local_off.to_le_bytes());
            cd.extend_from_slice(name_bytes);
        }

        let cd_offset = out.len() as u32;
        out.extend_from_slice(&cd);

        // EOCD
        out.extend_from_slice(b"PK\x05\x06");
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&(cd.len() as u32).to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    #[test]
    fn selects_windows_x64_cuda_with_cudart_vulkan_and_cpu_assets() {
        let gh_assets = vec![
            GhAssetPayload {
                name: "llama-b5500-bin-win-cuda-11.7-x64.zip".into(),
                browser_download_url: "https://github.com/ggml-org/llama.cpp/releases/download/b5500/llama-b5500-bin-win-cuda-11.7-x64.zip".into(),
                size: 100,
                digest: None,
            },
            GhAssetPayload {
                name: "llama-b5500-bin-win-cuda-12.4-x64.zip".into(),
                browser_download_url: "https://github.com/ggml-org/llama.cpp/releases/download/b5500/llama-b5500-bin-win-cuda-12.4-x64.zip".into(),
                size: 200,
                digest: Some(format!("sha256:{}", "a".repeat(64))),
            },
            GhAssetPayload {
                name: "cudart-llama-bin-win-cuda-12.4-x64.zip".into(),
                browser_download_url: "https://github.com/ggml-org/llama.cpp/releases/download/b5500/cudart-llama-bin-win-cuda-12.4-x64.zip".into(),
                size: 50,
                digest: None,
            },
            GhAssetPayload {
                name: "llama-b5500-bin-win-vulkan-x64.zip".into(),
                browser_download_url: "https://github.com/ggml-org/llama.cpp/releases/download/b5500/llama-b5500-bin-win-vulkan-x64.zip".into(),
                size: 150,
                digest: None,
            },
            GhAssetPayload {
                name: "llama-b5500-bin-win-cpu-x64.zip".into(),
                browser_download_url: "https://github.com/ggml-org/llama.cpp/releases/download/b5500/llama-b5500-bin-win-cpu-x64.zip".into(),
                size: 80,
                digest: None,
            },
            GhAssetPayload {
                name: "llama-b5500-bin-win-cpu-arm64.zip".into(),
                browser_download_url: "https://github.com/ggml-org/llama.cpp/releases/download/b5500/llama-b5500-bin-win-cpu-arm64.zip".into(),
                size: 70,
                digest: None,
            },
        ];

        let (cuda_bin, cudart) = select_windows_runtime_assets(&gh_assets, "cuda").unwrap();
        assert_eq!(cuda_bin.name, "llama-b5500-bin-win-cuda-12.4-x64.zip");
        assert_eq!(cuda_bin.sha256.as_deref(), Some("a".repeat(64).as_str()));
        assert_eq!(
            cudart.unwrap().name,
            "cudart-llama-bin-win-cuda-12.4-x64.zip"
        );

        let (vk_bin, vk_extra) = select_windows_runtime_assets(&gh_assets, "vulkan").unwrap();
        assert_eq!(vk_bin.name, "llama-b5500-bin-win-vulkan-x64.zip");
        assert!(vk_extra.is_none());

        let (cpu_bin, _) = select_windows_runtime_assets(&gh_assets, "cpu").unwrap();
        assert_eq!(cpu_bin.name, "llama-b5500-bin-win-cpu-x64.zip");
    }

    #[test]
    fn zip_extractor_blocks_zip_slip_symlinks_scripts_and_zip_bombs() {
        let tmp = std::env::temp_dir().join(format!("noahs_ark_zipsec_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).unwrap();

        // 1. Zip Slip
        let slip_zip = tmp.join("slip.zip");
        std::fs::write(&slip_zip, build_test_zip(&[("../evil.exe", b"MZ", 0, 0)])).unwrap();
        let err = extract_runtime_zip_secure(&slip_zip, &tmp.join("out1")).unwrap_err();
        assert!(err.contains("SECURITY_BLOCKED"), "got: {}", err);

        // 2. Unix Symlink
        let sym_zip = tmp.join("sym.zip");
        std::fs::write(
            &sym_zip,
            build_test_zip(&[("llama-server.exe", b"/etc/passwd", 0, 0o120777 << 16)]),
        )
        .unwrap();
        let err = extract_runtime_zip_secure(&sym_zip, &tmp.join("out2")).unwrap_err();
        assert!(err.contains("SECURITY_BLOCKED"), "got: {}", err);

        // 3. Prohibited script payload
        let bat_zip = tmp.join("bat.zip");
        std::fs::write(&bat_zip, build_test_zip(&[("install.bat", b"calc.exe", 0, 0)])).unwrap();
        let err = extract_runtime_zip_secure(&bat_zip, &tmp.join("out3")).unwrap_err();
        assert!(err.contains("SECURITY_BLOCKED"), "got: {}", err);

        // 4. Zip Bomb (Deflate expands beyond tight test limit)
        let big = vec![b'A'; 32 * 1024];
        let bomb_zip = tmp.join("bomb.zip");
        std::fs::write(
            &bomb_zip,
            build_test_zip(&[("llama-server.exe", &big, 8, 0)]),
        )
        .unwrap();
        let err =
            extract_runtime_zip_secure_with_limits(&bomb_zip, &tmp.join("out4"), 16, 4096, 8192)
                .unwrap_err();
        assert!(err.contains("SECURITY_BLOCKED"), "got: {}", err);

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn e2e_install_llama_runtime_cuda_with_cudart_and_sha256_over_real_http() {
        let primary_zip = build_test_zip(&[
            ("build/llama-server.exe", b"MZ_FAKE_LLAMA_SERVER_BINARY", 8, 0),
            ("build/ggml.dll", b"MZ_FAKE_GGML_DLL", 0, 0),
            ("build/LICENSE", b"MIT License", 8, 0),
        ]);
        let cudart_zip = build_test_zip(&[("cudart64_12.dll", b"MZ_FAKE_CUDART_DLL", 8, 0)]);

        let primary_sha: String = Sha256::digest(&primary_zip)
            .iter()
            .map(|b| format!("{:02x}", b))
            .collect();
        let cudart_sha: String = Sha256::digest(&cudart_zip)
            .iter()
            .map(|b| format!("{:02x}", b))
            .collect();

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let release_json = serde_json::json!({
            "tag_name": "b9999",
            "published_at": "2026-12-08T00:00:00Z",
            "html_url": "https://github.com/ggml-org/llama.cpp/releases/tag/b9999",
            "assets": [
                {
                    "name": "llama-b9999-bin-win-cuda-12.4-x64.zip",
                    "browser_download_url": format!("http://127.0.0.1:{}/primary.zip", port),
                    "size": primary_zip.len(),
                    "digest": format!("sha256:{}", primary_sha)
                },
                {
                    "name": "cudart-llama-bin-win-cuda-12.4-x64.zip",
                    "browser_download_url": format!("http://127.0.0.1:{}/cudart.zip", port),
                    "size": cudart_zip.len(),
                    "digest": format!("sha256:{}", cudart_sha)
                }
            ]
        })
        .to_string();

        let p_clone = primary_zip.clone();
        let c_clone = cudart_zip.clone();
        let r_clone = release_json.clone();

        let srv = tokio::spawn(async move {
            for _ in 0..3 {
                let (mut sock, _) = listener.accept().await.unwrap();
                let mut buf = [0u8; 2048];
                let n = sock.read(&mut buf).await.unwrap();
                let req = String::from_utf8_lossy(&buf[..n]);
                let path = req.lines().next().unwrap_or("").split_whitespace().nth(1).unwrap_or("/");
                let (ctype, body): (&str, &[u8]) = match path {
                    "/latest" => ("application/json", r_clone.as_bytes()),
                    "/primary.zip" => ("application/zip", &p_clone),
                    "/cudart.zip" => ("application/zip", &c_clone),
                    _ => ("text/plain", b"not found"),
                };
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    ctype,
                    body.len()
                );
                sock.write_all(header.as_bytes()).await.unwrap();
                sock.write_all(body).await.unwrap();
            }
        });

        let tmp = std::env::temp_dir().join(format!("noahs_ark_rt_e2e_{}", uuid::Uuid::new_v4()));
        let (_tx, rx) = oneshot::channel();
        let mut phases = Vec::new();
        let res = install_llama_runtime_from_api(
            &format!("http://127.0.0.1:{}/latest", port),
            "cuda",
            &tmp,
            rx,
            |ev| phases.push(ev.phase),
        )
        .await
        .unwrap();

        srv.await.unwrap();
        assert_eq!(res.tag, "b9999");
        assert_eq!(res.backend, "cuda");
        assert_eq!(res.sha256, primary_sha);
        assert!(Path::new(&res.binary_path).is_file());
        assert!(Path::new(&res.install_dir).join("ggml.dll").is_file());
        assert!(Path::new(&res.install_dir).join("cudart64_12.dll").is_file());
        assert!(phases.contains(&"fetching".to_string()));
        assert!(phases.contains(&"extracting".to_string()));
        assert!(phases.contains(&"done".to_string()));
        assert_eq!(
            find_installed_managed_runtime(&tmp).unwrap(),
            PathBuf::from(&res.binary_path)
        );
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn runtime_install_rejects_missing_sha256_digest() {
        let primary_zip = build_test_zip(&[
            ("build/llama-server.exe", b"MZ_FAKE_LLAMA_SERVER_BINARY", 8, 0),
            ("build/ggml.dll", b"MZ_FAKE_GGML_DLL", 0, 0),
        ]);

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        // Omit `digest` completely to simulate missing hash metadata
        let release_json = serde_json::json!({
            "tag_name": "b9999",
            "published_at": "2026-12-08T00:00:00Z",
            "html_url": "https://github.com/ggml-org/llama.cpp/releases/tag/b9999",
            "assets": [
                {
                    "name": "llama-b9999-bin-win-cpu-x64.zip",
                    "browser_download_url": format!("http://127.0.0.1:{}/primary.zip", port),
                    "size": primary_zip.len()
                }
            ]
        })
        .to_string();

        let p_clone = primary_zip.clone();
        let r_clone = release_json.clone();
        let srv = tokio::spawn(async move {
            for _ in 0..2 {
                let (mut sock, _) = listener.accept().await.unwrap();
                let mut buf = [0u8; 2048];
                let n = sock.read(&mut buf).await.unwrap();
                let req = String::from_utf8_lossy(&buf[..n]);
                let path = req
                    .lines()
                    .next()
                    .unwrap_or("")
                    .split_whitespace()
                    .nth(1)
                    .unwrap_or("/");
                let (ctype, body): (&str, &[u8]) = match path {
                    "/latest" => ("application/json", r_clone.as_bytes()),
                    "/primary.zip" => ("application/zip", &p_clone),
                    _ => ("text/plain", b"not found"),
                };
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    ctype,
                    body.len()
                );
                sock.write_all(header.as_bytes()).await.unwrap();
                sock.write_all(body).await.unwrap();
            }
        });

        let tmp =
            std::env::temp_dir().join(format!("noahs_ark_rt_nodigest_{}", uuid::Uuid::new_v4()));
        let (_tx, rx) = oneshot::channel();
        let err = install_llama_runtime_from_api(
            &format!("http://127.0.0.1:{}/latest", port),
            "cpu",
            &tmp,
            rx,
            |_| {},
        )
        .await
        .expect_err("Missing SHA-256 digest MUST fail closed");

        srv.await.unwrap();
        assert!(err.contains("[SECURITY_BLOCKED]"), "unexpected err: {}", err);
        assert!(find_installed_managed_runtime(&tmp).is_none());
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
