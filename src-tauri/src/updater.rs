//! 公式 GitHub Releases (`YUMEMl/Noahs-Ark`) 向けアプリ自己更新エンジン
//!
//! 外部クレートを追加せず既存の `reqwest` / `sha2` / `flate2` のみで以下を完結させる:
//! - GitHub Releases API (`YUMEMl/Noahs-Ark` 固定許可) で最新安定版と厳格 SemVer 比較
//! - 実行形態（NSIS インストール版 vs Portable 単体実行版）を自動判定
//! - `SHA256SUMS.txt` および GitHub Asset Digest による必須 SHA-256 整合性検証（不一致・欠損時は即中断）
//! - 更新適用前に管理 `llama-server` 停止 → SQLite WAL フラッシュ＋自動バックアップ → DB ハンドル完全解放
//! - NSIS 版は `/P /UPDATE /R`（AppData 保持・自動再起動）、Portable 版は PE 検証＋アトミック置換（ロールバック付き）

use crate::hub::{build_hub_http_client, validate_hub_download_url};
use flate2::read::DeflateDecoder;
use futures::StreamExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use tokio::io::AsyncWriteExt;

pub const APP_UPDATE_PROGRESS_EVENT_NAME: &str = "llm:app-update-progress";
pub const APP_UPDATE_DOWNLOAD_ID: &str = "app-self-update";
pub const APP_LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/YUMEMl/Noahs-Ark/releases/latest";
pub const CURRENT_APP_VERSION: &str = env!("CARGO_PKG_VERSION");

const MAX_RELEASE_METADATA_BYTES: usize = 2 * 1024 * 1024;
const MAX_SHA256SUMS_BYTES: usize = 256 * 1024;
const MAX_UPDATE_ARCHIVE_BYTES: u64 = 256 * 1024 * 1024; // 256 MiB
const MAX_PORTABLE_EXE_BYTES: u64 = 128 * 1024 * 1024; // 128 MiB
const MAX_ZIP_ENTRIES: usize = 128;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppUpdateInfo {
    pub current_version: String,
    pub latest_version: String,
    pub latest_tag: String,
    pub update_available: bool,
    pub install_mode: String, // "nsis" | "portable"
    pub published_at: String,
    pub release_url: String,
    pub release_notes: String,
    pub asset_name: Option<String>,
    pub asset_url: Option<String>,
    pub asset_size_bytes: u64,
    pub asset_sha256: Option<String>,
    #[serde(default)]
    pub signature_verified: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppUpdateProgressEvent {
    pub phase: String, // "checking" | "downloading" | "verifying" | "backing_up" | "installing" | "restarting" | "done" | "error"
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub percent: f64,
    pub message: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppUpdateInstallResult {
    pub installed_version: String,
    pub install_mode: String,
    pub backup_path: Option<String>,
    pub sha256: String,
    pub restarting: bool,
}

#[derive(Debug, Deserialize)]
struct GhReleasePayload {
    tag_name: String,
    #[serde(default)]
    published_at: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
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

/// 厳格 SemVer (`vMAJOR.MINOR.PATCH`) パーサー（プレリリースは安定版対象外として拒否）
pub fn parse_stable_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let trimmed = raw.trim();
    let stripped = trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .unwrap_or(trimmed);
    let no_build = stripped.split('+').next()?.trim();
    if no_build.contains('-') {
        return None;
    }
    let mut parts = no_build.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next()?.parse::<u64>().ok()?;
    let patch = parts.next()?.parse::<u64>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

pub fn is_newer_version(current: &str, candidate: &str) -> bool {
    match (parse_stable_semver(current), parse_stable_semver(candidate)) {
        (Some(cur), Some(cand)) => cand > cur,
        _ => false,
    }
}

/// 実行形態の自動判定: `uninstall.exe` が同一フォルダにあれば NSIS インストール版、それ以外は Portable 版
pub fn detect_install_mode(current_exe: &Path) -> &'static str {
    let is_nsis = current_exe
        .parent()
        .map(|dir| dir.join("uninstall.exe").is_file())
        .unwrap_or(false);
    if is_nsis {
        "nsis"
    } else {
        "portable"
    }
}

/// 起動時に前回の Portable 更新で退避した `*.exe.old` を静かに掃除する
pub fn cleanup_stale_portable_backup(current_exe: &Path) {
    let Some(dir) = current_exe.parent() else {
        return;
    };
    let Some(base_name) = current_exe.file_name().and_then(|s| s.to_str()) else {
        return;
    };
    let old_prefix = format!("{}.old", base_name);
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if let Some(name) = path.file_name().and_then(|s| s.to_str()) {
            if (name == old_prefix || name.starts_with(&format!("{}.", old_prefix)))
                && path.is_file()
            {
                let _ = std::fs::remove_file(&path);
            }
        }
    }
}

/// 公式 `YUMEMl/Noahs-Ark` リリース API URL 検証（テスト時のみ localhost HTTP を許可）
pub fn validate_app_release_api_url(raw: &str) -> Result<reqwest::Url, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(|c| c.is_control()) {
        return Err("[SECURITY_BLOCKED] Release API URL is empty or invalid.".to_string());
    }
    let parsed =
        reqwest::Url::parse(trimmed).map_err(|e| format!("Invalid release API URL: {}", e))?;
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
            "[SECURITY_BLOCKED] App update metadata must come from https://api.github.com (got '{}').",
            host
        ));
    }
    let path_lower = parsed.path().to_ascii_lowercase();
    if !path_lower.starts_with("/repos/yumeml/noahs-ark/releases") {
        return Err(format!(
            "[SECURITY_BLOCKED] App update metadata restricted to YUMEMl/Noahs-Ark (got '{}').",
            parsed.path()
        ));
    }
    Ok(parsed)
}

fn parse_github_sha256_digest(digest: Option<&str>) -> Option<String> {
    let raw = digest?.trim();
    let hex = raw.strip_prefix("sha256:")?.trim();
    if hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(hex.to_ascii_lowercase())
    } else {
        None
    }
}

fn normalize_asset_key(name: &str) -> String {
    name.trim().to_ascii_lowercase().replace(' ', ".")
}

/// `SHA256SUMS.txt`（UTF-8 BOM / `*filename` / スペース→ドット置換対応）をパースする
pub fn parse_sha256sums(text: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for raw_line in text.lines() {
        let line = raw_line.trim_start_matches('\u{feff}').trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.splitn(2, char::is_whitespace);
        let Some(hash) = parts.next() else {
            continue;
        };
        let Some(rest) = parts.next() else {
            continue;
        };
        let hash = hash.trim();
        if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            continue;
        }
        let fname = rest.trim().trim_start_matches('*').trim();
        if fname.is_empty() {
            continue;
        }
        let hash_lower = hash.to_ascii_lowercase();
        map.insert(fname.to_ascii_lowercase(), hash_lower.clone());
        map.insert(normalize_asset_key(fname), hash_lower);
    }
    map
}

fn sanitize_update_filename(raw: &str, expected_ext: &str) -> Result<String, String> {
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
        || !name.to_ascii_lowercase().ends_with(expected_ext)
    {
        return Err(format!(
            "[SECURITY_BLOCKED] Unsafe release asset filename: '{}'",
            name
        ));
    }
    Ok(name.to_string())
}

fn truncate_release_notes(raw: &str, max_chars: usize) -> String {
    let trimmed = raw.trim();
    if trimmed.chars().count() <= max_chars {
        return trimmed.to_string();
    }
    let truncated: String = trimmed.chars().take(max_chars).collect();
    format!("{}...", truncated.trim_end())
}

fn build_metadata_http_client() -> reqwest::Client {
    let mut builder = reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(12))
        .timeout(std::time::Duration::from_secs(20))
        .redirect(reqwest::redirect::Policy::limited(5))
        .no_proxy();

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

fn select_update_asset<'a>(
    assets: &'a [GhAssetPayload],
    install_mode: &str,
) -> Option<&'a GhAssetPayload> {
    if install_mode == "nsis" {
        assets.iter().find(|a| {
            let lower = a.name.to_ascii_lowercase();
            lower.ends_with("-setup.exe") && lower.contains("x64")
        })
    } else {
        assets.iter().find(|a| {
            let lower = a.name.to_ascii_lowercase();
            lower.ends_with(".zip")
                && lower.contains("portable")
                && lower.contains("windows")
                && !lower.contains("companion")
        })
    }
}

/// コンパイル時に埋め込まれた Ed25519 リリース署名公開鍵（64 桁 hex = 32 bytes）
pub fn compiled_release_ed25519_pubkey() -> Option<&'static str> {
    option_env!("NOAHS_ARK_UPDATE_PUBKEY")
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// 署名必須モード（段階移行用のオプトイン）。ビルド時に `NOAHS_ARK_REQUIRE_UPDATE_SIGNATURE=1`
/// を指定した場合のみ、Ed25519 で検証できないリリースへの更新を一切拒否する。
/// 未指定（既定）では従来どおり、署名が無いリリースも SHA-256 照合のみで許可する。
pub fn update_signature_required() -> bool {
    parse_bool_flag(option_env!("NOAHS_ARK_REQUIRE_UPDATE_SIGNATURE"))
}

fn parse_bool_flag(raw: Option<&str>) -> bool {
    matches!(
        raw.map(|s| s.trim().to_ascii_lowercase()).as_deref(),
        Some("1" | "true" | "yes")
    )
}

/// `SHA256SUMS.txt` 内のリリースバージョン宣言行のプレフィックス（例: `# version: 3.2.5`）。
/// `#` 行は `parse_sha256sums` と旧クライアントの双方で無視されるため後方互換。
/// 署名対象ファイルの中に置くことで「この署名はどのバージョンのものか」を暗号的に束縛する。
pub const SHA256SUMS_VERSION_PREFIX: &str = "# version:";

/// `SHA256SUMS.txt` からリリースバージョン宣言（`# version: X.Y.Z`）を取り出す。
/// 宣言が複数ある・空である場合は改ざんの疑いとして `Err` を返す。
pub fn parse_sha256sums_declared_version(text: &str) -> Result<Option<String>, String> {
    let mut found: Option<String> = None;
    for raw_line in text.lines() {
        let line = raw_line.trim_start_matches('\u{feff}').trim();
        let Some(rest) = line.strip_prefix(SHA256SUMS_VERSION_PREFIX) else {
            continue;
        };
        let value = rest.trim();
        if value.is_empty() || found.is_some() {
            return Err(
                "[SECURITY_BLOCKED] SHA256SUMS.txt has an empty or duplicated '# version:' declaration."
                    .to_string(),
            );
        }
        found = Some(value.to_string());
    }
    Ok(found)
}

/// リリースマニフェスト（SHA256SUMS.txt）の信頼ポリシーを検証する。
///
/// - 宣言バージョンがある場合: タグのバージョンと完全一致が必須（古い署名済みマニフェストを
///   新しいタグで再公開するダウングレード／リプレイ攻撃を遮断）。
/// - 署名検証済みなのに宣言が無い場合: どのバージョン向けの署名か分からないため拒否。
/// - 未署名かつ宣言なし: 段階移行のため従来どおり許可（`require_signature` 時を除く）。
pub fn enforce_release_manifest_policy(
    tag_version: &str,
    declared_version: Option<&str>,
    signature_verified: bool,
    require_signature: bool,
) -> Result<(), String> {
    if require_signature && !signature_verified {
        return Err(
            "[SECURITY_BLOCKED] This build only accepts Ed25519-signed releases, but the release manifest could not be verified (unsigned release or no public key embedded at build time)."
                .to_string(),
        );
    }
    match declared_version {
        Some(declared) => {
            let (Some(declared_v), Some(tag_v)) =
                (parse_stable_semver(declared), parse_stable_semver(tag_version))
            else {
                return Err(format!(
                    "[SECURITY_BLOCKED] Release manifest version '{}' or tag '{}' is not a stable SemVer.",
                    declared, tag_version
                ));
            };
            if declared_v != tag_v {
                return Err(format!(
                    "[SECURITY_BLOCKED] Release tag v{} does not match the version declared in SHA256SUMS.txt ({}); possible replay of an older release.",
                    tag_version.trim_start_matches(['v', 'V']),
                    declared
                ));
            }
            Ok(())
        }
        None if signature_verified => Err(
            "[SECURITY_BLOCKED] Signed SHA256SUMS.txt does not declare its release version ('# version: X.Y.Z'); refusing a manifest that could be replayed under another tag."
                .to_string(),
        ),
        None => Ok(()),
    }
}

/// 取得・検証済みリリースマニフェスト
struct ReleaseManifest {
    sums: HashMap<String, String>,
    signature_verified: bool,
    declared_version: Option<String>,
}

impl ReleaseManifest {
    fn empty() -> Self {
        Self {
            sums: HashMap::new(),
            signature_verified: false,
            declared_version: None,
        }
    }
}

fn decode_fixed_hex(raw: &str, expected_bytes: usize, label: &str) -> Result<Vec<u8>, String> {
    let cleaned = raw.trim();
    if cleaned.len() != expected_bytes * 2 || !cleaned.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!(
            "[SECURITY_BLOCKED] Invalid Ed25519 {} format (expected {} hex chars).",
            label,
            expected_bytes * 2
        ));
    }
    let mut out = Vec::with_capacity(expected_bytes);
    let bytes = cleaned.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let pair = std::str::from_utf8(&bytes[i..i + 2]).map_err(|_| "Non-ASCII hex.")?;
        let val = u8::from_str_radix(pair, 16).map_err(|_| "Invalid hex digit.")?;
        out.push(val);
        i += 2;
    }
    Ok(out)
}

/// `SHA256SUMS.txt` 生バイト列に対する分離 Ed25519 署名（`SHA256SUMS.txt.sig`・128 桁 hex）を厳格検証する
pub fn verify_ed25519_sha256sums_signature(
    pubkey_hex: &str,
    sha256sums_bytes: &[u8],
    sig_hex: &str,
) -> Result<(), String> {
    let pubkey = decode_fixed_hex(pubkey_hex, 32, "public key")?;
    let sig = decode_fixed_hex(sig_hex, 64, "signature")?;
    let peer_key = ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, &pubkey);
    peer_key.verify(sha256sums_bytes, &sig).map_err(|_| {
        "[SECURITY_BLOCKED] Ed25519 cryptographic signature verification failed on SHA256SUMS.txt."
            .to_string()
    })
}

async fn fetch_release_manifest(
    client: &reqwest::Client,
    assets: &[GhAssetPayload],
    pinned_pubkey_hex: Option<&str>,
) -> Result<ReleaseManifest, String> {
    let Some(sums_asset) = assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case("SHA256SUMS.txt"))
    else {
        if pinned_pubkey_hex.is_some() {
            return Err(
                "[SECURITY_BLOCKED] Signed release requires SHA256SUMS.txt, which is missing."
                    .to_string(),
            );
        }
        return Ok(ReleaseManifest::empty());
    };
    if let Err(err) = validate_hub_download_url(&sums_asset.browser_download_url) {
        if pinned_pubkey_hex.is_some() {
            return Err(err);
        }
        return Ok(ReleaseManifest::empty());
    }
    let resp = match client
        .get(&sums_asset.browser_download_url)
        .header(reqwest::header::USER_AGENT, "Noahs-Ark-Updater/3.2")
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => {
            if pinned_pubkey_hex.is_some() {
                return Err(format!("Failed fetching SHA256SUMS.txt: {}", e));
            }
            return Ok(ReleaseManifest::empty());
        }
    };
    if !resp.status().is_success() {
        if pinned_pubkey_hex.is_some() {
            return Err(format!("SHA256SUMS.txt returned HTTP {}", resp.status()));
        }
        return Ok(ReleaseManifest::empty());
    }
    let bytes = match resp.bytes().await {
        Ok(b) => b,
        Err(e) => {
            if pinned_pubkey_hex.is_some() {
                return Err(format!("Failed reading SHA256SUMS.txt: {}", e));
            }
            return Ok(ReleaseManifest::empty());
        }
    };
    if bytes.len() > MAX_SHA256SUMS_BYTES {
        return Err("[SECURITY_BLOCKED] SHA256SUMS.txt exceeded 256 KB limit.".to_string());
    }

    let mut sig_verified = false;
    if let Some(pk_hex) = pinned_pubkey_hex {
        let sig_asset = assets
            .iter()
            .find(|a| a.name.eq_ignore_ascii_case("SHA256SUMS.txt.sig"))
            .ok_or_else(|| {
                "[SECURITY_BLOCKED] Ed25519 signature asset SHA256SUMS.txt.sig is missing from release."
                    .to_string()
            })?;
        validate_hub_download_url(&sig_asset.browser_download_url)?;
        let sig_resp = client
            .get(&sig_asset.browser_download_url)
            .header(reqwest::header::USER_AGENT, "Noahs-Ark-Updater/3.2")
            .send()
            .await
            .map_err(|e| format!("Failed fetching SHA256SUMS.txt.sig: {}", e))?;
        if !sig_resp.status().is_success() {
            return Err(format!(
                "SHA256SUMS.txt.sig returned HTTP {}",
                sig_resp.status()
            ));
        }
        let sig_bytes = sig_resp
            .bytes()
            .await
            .map_err(|e| format!("Failed reading SHA256SUMS.txt.sig: {}", e))?;
        if sig_bytes.len() > 4096 {
            return Err("[SECURITY_BLOCKED] SHA256SUMS.txt.sig exceeded 4 KB limit.".to_string());
        }
        let sig_text = String::from_utf8_lossy(&sig_bytes);
        verify_ed25519_sha256sums_signature(pk_hex, &bytes, sig_text.trim())?;
        sig_verified = true;
    }

    let text = String::from_utf8_lossy(&bytes);
    Ok(ReleaseManifest {
        sums: parse_sha256sums(&text),
        signature_verified: sig_verified,
        declared_version: parse_sha256sums_declared_version(&text)?,
    })
}

/// 最新リリース情報を取得し、現在バージョンとの比較と検証用 SHA-256（＋任意 Ed25519 署名）を解決する
pub async fn check_latest_app_release(
    api_url: &str,
    current_version: &str,
    install_mode: &str,
) -> Result<AppUpdateInfo, String> {
    check_latest_app_release_with_policy(
        api_url,
        current_version,
        install_mode,
        compiled_release_ed25519_pubkey(),
        update_signature_required(),
    )
    .await
}

/// 公開鍵と署名必須フラグを明示指定する版（テストではビルド環境に依存しないようこちらを使う）
pub async fn check_latest_app_release_with_policy(
    api_url: &str,
    current_version: &str,
    install_mode: &str,
    pinned_pubkey_hex: Option<&str>,
    require_signature: bool,
) -> Result<AppUpdateInfo, String> {
    validate_app_release_api_url(api_url)?;

    let client = build_metadata_http_client();
    let resp = client
        .get(api_url)
        .header(reqwest::header::USER_AGENT, "Noahs-Ark-Updater/3.2")
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("Failed to check for updates: {}", e))?;

    if !resp.status().is_success() {
        return Err(format!(
            "GitHub Releases API returned HTTP {}",
            resp.status()
        ));
    }

    let body = resp
        .bytes()
        .await
        .map_err(|e| format!("Failed reading update metadata: {}", e))?;
    if body.len() > MAX_RELEASE_METADATA_BYTES {
        return Err("[SECURITY_BLOCKED] Update metadata exceeded 2 MB limit.".to_string());
    }

    let payload: GhReleasePayload = serde_json::from_slice(&body)
        .map_err(|e| format!("Failed parsing release metadata: {}", e))?;

    if payload.draft || payload.prerelease {
        return Err("Latest release is marked as draft or prerelease.".to_string());
    }

    let latest_version = payload
        .tag_name
        .trim()
        .strip_prefix('v')
        .or_else(|| payload.tag_name.trim().strip_prefix('V'))
        .unwrap_or(payload.tag_name.trim())
        .to_string();
    let update_available = is_newer_version(current_version, &latest_version);

    let selected = select_update_asset(&payload.assets, install_mode);
    let expected_ext = if install_mode == "nsis" {
        ".exe"
    } else {
        ".zip"
    };

    let (asset_name, asset_url, asset_size_bytes, asset_sha256, signature_verified) =
        if let Some(asset) = selected {
            validate_hub_download_url(&asset.browser_download_url)?;
            let safe_name = sanitize_update_filename(&asset.name, expected_ext)?;
            let api_digest = parse_github_sha256_digest(asset.digest.as_deref());
            let manifest =
                fetch_release_manifest(&client, &payload.assets, pinned_pubkey_hex).await?;
            let sig_verified = manifest.signature_verified;
            // 更新候補のときだけポリシーを適用する（最新版利用中の「更新確認」はエラーにしない）。
            // タグと署名済みマニフェストのバージョンを束縛することで、未署名の tag_name だけを
            // 書き換えた古いリリースの再公開（ダウングレード）を update_available 判定前に遮断する。
            if update_available {
                enforce_release_manifest_policy(
                    &latest_version,
                    manifest.declared_version.as_deref(),
                    sig_verified,
                    require_signature,
                )?;
            }
            let sums = manifest.sums;
            let sums_digest = sums
                .get(&safe_name.to_ascii_lowercase())
                .or_else(|| sums.get(&normalize_asset_key(&safe_name)))
                .cloned();

            if pinned_pubkey_hex.is_some() && sums_digest.is_none() {
                return Err(format!(
                    "[SECURITY_BLOCKED] Signed SHA256SUMS.txt does not list asset '{}'.",
                    safe_name
                ));
            }

            let resolved_sha256 = match (api_digest, sums_digest) {
                (Some(a), Some(b)) => {
                    if a != b {
                        return Err(
                            "[SECURITY_BLOCKED] SHA-256 mismatch between GitHub API digest and SHA256SUMS.txt."
                                .to_string(),
                        );
                    }
                    Some(a)
                }
                (Some(a), None) => Some(a),
                (None, Some(b)) => Some(b),
                (None, None) => None,
            };

            (
                Some(safe_name),
                Some(asset.browser_download_url.clone()),
                asset.size,
                resolved_sha256,
                sig_verified,
            )
        } else {
            (None, None, 0, None, false)
        };

    Ok(AppUpdateInfo {
        current_version: current_version.to_string(),
        latest_version,
        latest_tag: payload.tag_name,
        update_available,
        install_mode: install_mode.to_string(),
        published_at: payload.published_at,
        release_url: payload.html_url,
        release_notes: truncate_release_notes(&payload.body, 1200),
        asset_name,
        asset_url,
        asset_size_bytes,
        asset_sha256,
        signature_verified,
    })
}

fn bytes_to_lower_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{:02x}", b);
    }
    out
}

/// ダウンロード＋必須 SHA-256 検証＋アトミック配置
pub async fn download_and_verify_update_asset<F>(
    url: &str,
    dest_dir: &Path,
    filename: &str,
    expected_sha256: &str,
    expected_size: u64,
    on_progress: F,
) -> Result<(PathBuf, String), String>
where
    F: Fn(AppUpdateProgressEvent) + Send + Sync + 'static,
{
    validate_hub_download_url(url)?;
    if expected_sha256.len() != 64 || !expected_sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("[SECURITY_BLOCKED] Valid SHA-256 checksum is required before updating.".to_string());
    }
    if crate::tools::is_symlink_or_junction(dest_dir) {
        return Err("[SECURITY_BLOCKED] Update staging directory cannot be a symlink or junction.".to_string());
    }
    std::fs::create_dir_all(dest_dir)
        .map_err(|e| format!("Failed to create update directory: {}", e))?;

    let final_path = dest_dir.join(filename);
    let part_path = dest_dir.join(format!("{}.part", filename));
    if crate::tools::is_symlink_or_junction(&final_path)
        || crate::tools::is_symlink_or_junction(&part_path)
    {
        return Err("[SECURITY_BLOCKED] Update target path cannot be a symlink or junction.".to_string());
    }

    let client = build_hub_http_client();
    let resp = client
        .get(url)
        .header(reqwest::header::USER_AGENT, "Noahs-Ark-Updater/3.2")
        .send()
        .await
        .map_err(|e| format!("Failed to download update: {}", e))?;

    if !resp.status().is_success() {
        return Err(format!("Update download returned HTTP {}", resp.status()));
    }

    let total_bytes = resp.content_length().unwrap_or(expected_size);
    if total_bytes > MAX_UPDATE_ARCHIVE_BYTES {
        return Err("[SECURITY_BLOCKED] Update file exceeds maximum allowed size (256 MiB).".to_string());
    }

    on_progress(AppUpdateProgressEvent {
        phase: "downloading".to_string(),
        downloaded_bytes: 0,
        total_bytes,
        percent: 0.0,
        message: filename.to_string(),
        error: None,
    });

    let mut file = tokio::fs::File::create(&part_path)
        .await
        .map_err(|e| format!("Failed to create staging file: {}", e))?;
    let mut hasher = Sha256::new();
    let mut downloaded: u64 = 0;
    let mut last_emit = std::time::Instant::now();
    let mut stream = resp.bytes_stream();

    while let Some(chunk_res) = stream.next().await {
        let chunk = match chunk_res {
            Ok(c) => c,
            Err(e) => {
                drop(file);
                let _ = tokio::fs::remove_file(&part_path).await;
                return Err(format!("Update download stream error: {}", e));
            }
        };
        downloaded = downloaded.saturating_add(chunk.len() as u64);
        if downloaded > MAX_UPDATE_ARCHIVE_BYTES {
            drop(file);
            let _ = tokio::fs::remove_file(&part_path).await;
            return Err("[SECURITY_BLOCKED] Update download exceeded 256 MiB cap.".to_string());
        }
        hasher.update(&chunk);
        if let Err(e) = file.write_all(&chunk).await {
            drop(file);
            let _ = tokio::fs::remove_file(&part_path).await;
            return Err(format!("Failed writing update file: {}", e));
        }
        if last_emit.elapsed() >= std::time::Duration::from_millis(120) {
            let percent = if total_bytes > 0 {
                (downloaded as f64 / total_bytes as f64 * 100.0).min(100.0)
            } else {
                0.0
            };
            on_progress(AppUpdateProgressEvent {
                phase: "downloading".to_string(),
                downloaded_bytes: downloaded,
                total_bytes,
                percent,
                message: filename.to_string(),
                error: None,
            });
            last_emit = std::time::Instant::now();
        }
    }

    file.flush()
        .await
        .map_err(|e| format!("Failed flushing update file: {}", e))?;
    drop(file);

    on_progress(AppUpdateProgressEvent {
        phase: "verifying".to_string(),
        downloaded_bytes: downloaded,
        total_bytes: total_bytes.max(downloaded),
        percent: 100.0,
        message: "SHA-256".to_string(),
        error: None,
    });

    let actual_sha256 = bytes_to_lower_hex(&hasher.finalize());
    if actual_sha256 != expected_sha256.to_ascii_lowercase() {
        let _ = std::fs::remove_file(&part_path);
        return Err(format!(
            "[SECURITY_BLOCKED] SHA-256 verification failed (expected {}, got {}). Update aborted.",
            expected_sha256, actual_sha256
        ));
    }

    if std::fs::rename(&part_path, &final_path).is_err() {
        let _ = std::fs::remove_file(&final_path);
        std::fs::rename(&part_path, &final_path)
            .map_err(|e| format!("Failed finalizing update file: {}", e))?;
    }

    Ok((final_path, actual_sha256))
}

fn verify_pe_magic(path: &Path) -> Result<(), String> {
    let mut f = File::open(path).map_err(|e| format!("Failed to open executable: {}", e))?;
    let mut magic = [0u8; 2];
    f.read_exact(&mut magic)
        .map_err(|e| format!("Executable too small: {}", e))?;
    if &magic != b"MZ" {
        return Err("[SECURITY_BLOCKED] Downloaded binary does not have a valid Windows PE header.".to_string());
    }
    Ok(())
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

/// Portable ZIP から厳格検証しつつメイン実行バイナリ（`Noahs.exe` 優先、旧 `llm-desktop.exe` 互換）単体のみを安全に展開する
pub fn extract_portable_exe_from_zip(
    zip_path: &Path,
    allowed_exe_names: &[&str],
    dest_exe_path: &Path,
) -> Result<(), String> {
    let mut file = File::open(zip_path).map_err(|e| format!("Failed to open update ZIP: {}", e))?;
    let file_len = file
        .metadata()
        .map_err(|e| format!("Failed to stat update ZIP: {}", e))?
        .len();
    if !(22..=MAX_UPDATE_ARCHIVE_BYTES).contains(&file_len) {
        return Err("[SECURITY_BLOCKED] Invalid Portable ZIP size.".to_string());
    }

    // End of Central Directory (EOCD) を末尾 65 KiB から探索
    let tail_size = file_len.min(65_557) as usize;
    file.seek(SeekFrom::End(-(tail_size as i64)))
        .map_err(|e| format!("ZIP seek error: {}", e))?;
    let mut tail = vec![0u8; tail_size];
    file.read_exact(&mut tail)
        .map_err(|e| format!("ZIP tail read error: {}", e))?;

    let eocd_pos = (0..=tail_size.saturating_sub(22))
        .rev()
        .find(|&i| tail[i..i + 4] == [0x50, 0x4b, 0x05, 0x06])
        .ok_or_else(|| "Invalid ZIP: missing End of Central Directory.".to_string())?;

    let entry_count = read_u16_le(&tail, eocd_pos + 10)? as usize;
    let cd_size = read_u32_le(&tail, eocd_pos + 12)? as u64;
    let cd_offset = read_u32_le(&tail, eocd_pos + 16)? as u64;
    if entry_count > MAX_ZIP_ENTRIES {
        return Err("[SECURITY_BLOCKED] Portable ZIP entry count exceeds limit.".to_string());
    }
    if cd_offset.saturating_add(cd_size) > file_len {
        return Err("[SECURITY_BLOCKED] Corrupt ZIP central directory bounds.".to_string());
    }

    file.seek(SeekFrom::Start(cd_offset))
        .map_err(|e| format!("ZIP central directory seek error: {}", e))?;
    let mut cd = vec![0u8; cd_size as usize];
    file.read_exact(&mut cd)
        .map_err(|e| format!("ZIP central directory read error: {}", e))?;

    let mut cursor = 0usize;
    let mut target_meta: Option<(usize, u16, u64, u64, u64)> = None;

    for _ in 0..entry_count {
        if cursor + 46 > cd.len() || cd[cursor..cursor + 4] != [0x50, 0x4b, 0x01, 0x02] {
            return Err("Corrupt ZIP central directory entry.".to_string());
        }
        let version_made_by = read_u16_le(&cd, cursor + 4)?;
        let method = read_u16_le(&cd, cursor + 10)?;
        let comp_size = read_u32_le(&cd, cursor + 20)? as u64;
        let uncomp_size = read_u32_le(&cd, cursor + 24)? as u64;
        let name_len = read_u16_le(&cd, cursor + 28)? as usize;
        let extra_len = read_u16_le(&cd, cursor + 30)? as usize;
        let comment_len = read_u16_le(&cd, cursor + 32)? as usize;
        let ext_attrs = read_u32_le(&cd, cursor + 38)?;
        let local_offset = read_u32_le(&cd, cursor + 42)? as u64;

        let name_start = cursor + 46;
        let name_end = name_start + name_len;
        if name_end + extra_len + comment_len > cd.len() {
            return Err("Truncated ZIP entry metadata.".to_string());
        }
        let raw_name = std::str::from_utf8(&cd[name_start..name_end])
            .map_err(|_| "Non-UTF8 ZIP entry name.".to_string())?;

        // Zip Slip & Unix Symlink 拒否
        if raw_name.contains("..") || raw_name.starts_with('/') || raw_name.contains('\\') {
            return Err(format!(
                "[SECURITY_BLOCKED] Unsafe ZIP entry path rejected: '{}'",
                raw_name
            ));
        }
        if (version_made_by >> 8) == 3 && ((ext_attrs >> 16) & 0o170000) == 0o120000 {
            return Err(format!(
                "[SECURITY_BLOCKED] Symlink entry inside ZIP rejected: '{}'",
                raw_name
            ));
        }

        let base = raw_name.rsplit('/').next().unwrap_or_default();
        if let Some(matched_idx) = allowed_exe_names
            .iter()
            .position(|candidate| base.eq_ignore_ascii_case(candidate))
        {
            if uncomp_size == 0 || uncomp_size > MAX_PORTABLE_EXE_BYTES {
                return Err("[SECURITY_BLOCKED] Portable executable size out of allowed bounds.".to_string());
            }
            // allowed_exe_names の先頭（Noahs.exe）をより優先する
            let should_replace = target_meta
                .map(|(prev_idx, _, _, _, _)| matched_idx < prev_idx)
                .unwrap_or(true);
            if should_replace {
                target_meta = Some((matched_idx, method, comp_size, uncomp_size, local_offset));
            }
        }

        cursor = name_end + extra_len + comment_len;
    }

    let Some((_, method, comp_size, uncomp_size, local_offset)) = target_meta else {
        return Err(format!(
            "Portable ZIP does not contain expected executable ({}).",
            allowed_exe_names.join(" / ")
        ));
    };

    file.seek(SeekFrom::Start(local_offset))
        .map_err(|e| format!("ZIP local header seek error: {}", e))?;
    let mut lfh = [0u8; 30];
    file.read_exact(&mut lfh)
        .map_err(|e| format!("ZIP local header read error: {}", e))?;
    if lfh[0..4] != [0x50, 0x4b, 0x03, 0x04] {
        return Err("Corrupt ZIP local file header.".to_string());
    }
    let lfh_name_len = read_u16_le(&lfh, 26)? as u64;
    let lfh_extra_len = read_u16_le(&lfh, 28)? as u64;
    file.seek(SeekFrom::Current((lfh_name_len + lfh_extra_len) as i64))
        .map_err(|e| format!("ZIP data seek error: {}", e))?;

    let mut out = File::create(dest_exe_path)
        .map_err(|e| format!("Failed creating extracted executable: {}", e))?;

    let written: u64 = match method {
        0 => {
            let mut limited = file.take(comp_size);
            std::io::copy(&mut limited, &mut out)
                .map_err(|e| format!("ZIP store extract error: {}", e))?
        }
        8 => {
            let limited = file.take(comp_size);
            let mut decoder = DeflateDecoder::new(limited).take(MAX_PORTABLE_EXE_BYTES + 1);
            std::io::copy(&mut decoder, &mut out)
                .map_err(|e| format!("ZIP deflate extract error: {}", e))?
        }
        other => {
            drop(out);
            let _ = std::fs::remove_file(dest_exe_path);
            return Err(format!("Unsupported ZIP compression method: {}", other));
        }
    };
    out.flush()
        .map_err(|e| format!("Failed flushing extracted executable: {}", e))?;
    drop(out);

    if written != uncomp_size || written > MAX_PORTABLE_EXE_BYTES {
        let _ = std::fs::remove_file(dest_exe_path);
        return Err("[SECURITY_BLOCKED] Extracted executable size mismatch (possible ZIP bomb).".to_string());
    }

    verify_pe_magic(dest_exe_path)?;
    Ok(())
}

/// NSIS インストーラーを `/P /UPDATE /R`（AppData 保護・無人の進行バー・自動再起動）で起動する
pub fn launch_nsis_updater(installer_path: &Path) -> Result<(), String> {
    verify_pe_magic(installer_path)?;
    let mut cmd = std::process::Command::new(installer_path);
    cmd.args(["/P", "/UPDATE", "/R"]);
    cmd.spawn()
        .map_err(|e| format!("Failed to launch NSIS updater: {}", e))?;
    Ok(())
}

/// Portable 実行バイナリをアトミックに置換し、退避した旧バイナリのパスを返す（失敗時は元バイナリへ即座にロールバック）
pub fn swap_portable_executable_atomically(
    current_exe: &Path,
    staged_new_exe: &Path,
) -> Result<PathBuf, String> {
    verify_pe_magic(staged_new_exe)?;
    let exe_dir = current_exe
        .parent()
        .ok_or_else(|| "Current executable missing parent directory.".to_string())?;
    let exe_name = current_exe
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| "Invalid current executable filename.".to_string())?;

    let mut backup_exe = exe_dir.join(format!("{}.old", exe_name));
    if backup_exe.exists() && std::fs::remove_file(&backup_exe).is_err() {
        backup_exe = exe_dir.join(format!("{}.old.{}", exe_name, std::process::id()));
    }

    // Windows NTFS 上では実行中の EXE でも同一ボリューム内のリネームが可能
    std::fs::rename(current_exe, &backup_exe)
        .map_err(|e| format!("Failed to move current executable aside: {}", e))?;

    if let Err(err) = std::fs::rename(staged_new_exe, current_exe) {
        // 失敗時は即座に元の実行ファイルを戻す
        let _ = std::fs::rename(&backup_exe, current_exe);
        return Err(format!("Failed to install new executable: {}", err));
    }

    Ok(backup_exe)
}

/// Portable 更新後の新バイナリ再起動が OS / Defender 等に拒否された場合、退避した旧バイナリを元のパスへ復元する
pub fn rollback_portable_executable(current_exe: &Path, backup_exe: &Path) -> Result<(), String> {
    if !backup_exe.is_file() {
        return Err(format!(
            "Backup executable not found for rollback: {}",
            backup_exe.display()
        ));
    }
    if current_exe.exists() {
        if let Err(rm_err) = std::fs::remove_file(current_exe) {
            let failed_aside = current_exe.with_extension("exe.failed");
            let _ = std::fs::remove_file(&failed_aside);
            std::fs::rename(current_exe, &failed_aside).map_err(|ren_err| {
                format!(
                    "Failed to remove ({}) or move aside ({}) blocked new executable",
                    rm_err, ren_err
                )
            })?;
        }
    }
    std::fs::rename(backup_exe, current_exe)
        .map_err(|e| format!("Failed to restore previous executable: {}", e))
}

pub fn relaunch_executable(exe_path: &Path) -> Result<(), String> {
    std::process::Command::new(exe_path)
        .spawn()
        .map_err(|e| format!("Failed to relaunch updated application: {}", e))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_and_sha256sums_parser_work_accurately() {
        assert_eq!(parse_stable_semver("v3.2.2"), Some((3, 2, 2)));
        assert_eq!(parse_stable_semver("3.10.0"), Some((3, 10, 0)));
        assert_eq!(parse_stable_semver("v3.3.0-rc.1"), None);

        assert!(is_newer_version("3.2.2", "3.2.3"));
        assert!(is_newer_version("3.2.2", "v3.10.0"));
        assert!(is_newer_version("3.2.2", "4.0.0"));
        assert!(!is_newer_version("3.2.2", "3.2.2"));
        assert!(!is_newer_version("3.2.2", "3.2.1"));
        assert!(!is_newer_version("3.2.2", "3.3.0-beta.1"));

        // UTF-8 BOM + スペース含む NSIS ファイル名と GitHub のドット置換名の双方にマッチする
        let sums_txt = "\u{feff}aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa  Noahs Ark_3.2.3_x64-setup.exe\n\
                        bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb *Noahs-Ark-v3.2.3-windows-x64-portable.zip\n";
        let map = parse_sha256sums(sums_txt);
        assert_eq!(
            map.get(&normalize_asset_key("Noahs.Ark_3.2.3_x64-setup.exe"))
                .map(String::as_str),
            Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")
        );
        assert_eq!(
            map.get("noahs-ark-v3.2.3-windows-x64-portable.zip")
                .map(String::as_str),
            Some("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb")
        );
    }

    #[test]
    fn release_api_validator_blocks_untrusted_repos_and_http() {
        assert!(validate_app_release_api_url(APP_LATEST_RELEASE_API).is_ok());
        assert!(validate_app_release_api_url(
            "https://api.github.com/repos/evil/Noahs-Ark/releases/latest"
        )
        .is_err());
        assert!(validate_app_release_api_url(
            "https://evil.example.com/repos/YUMEMl/Noahs-Ark/releases/latest"
        )
        .is_err());
    }

    fn build_stored_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut cd = Vec::new();
        for &(name, data) in entries {
            let offset = out.len() as u32;
            let name_bytes = name.as_bytes();
            let crc = 0u32;
            let len = data.len() as u32;

            // Local file header
            out.extend_from_slice(&[0x50, 0x4b, 0x03, 0x04]);
            out.extend_from_slice(&20u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes()); // store
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&crc.to_le_bytes());
            out.extend_from_slice(&len.to_le_bytes());
            out.extend_from_slice(&len.to_le_bytes());
            out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(name_bytes);
            out.extend_from_slice(data);

            // Central directory header
            cd.extend_from_slice(&[0x50, 0x4b, 0x01, 0x02]);
            cd.extend_from_slice(&20u16.to_le_bytes());
            cd.extend_from_slice(&20u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&crc.to_le_bytes());
            cd.extend_from_slice(&len.to_le_bytes());
            cd.extend_from_slice(&len.to_le_bytes());
            cd.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u32.to_le_bytes());
            cd.extend_from_slice(&offset.to_le_bytes());
            cd.extend_from_slice(name_bytes);
        }
        let cd_offset = out.len() as u32;
        let cd_size = cd.len() as u32;
        out.extend_from_slice(&cd);

        // EOCD
        out.extend_from_slice(&[0x50, 0x4b, 0x05, 0x06]);
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    #[test]
    fn portable_zip_extractor_extracts_valid_pe_and_rejects_zip_slip() {
        let dir = std::env::temp_dir().join(format!("noahs_ark_upd_zip_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();

        let fake_exe = b"MZ\x90\x00NOAH_ARK_TEST_BINARY";
        let good_zip = build_stored_zip(&[
            ("README.md", b"# Noahs Ark"),
            ("start-3tier.ps1", b"Write-Host ok"),
            ("Noahs.exe", fake_exe),
        ]);
        let good_zip_path = dir.join("good.zip");
        std::fs::write(&good_zip_path, &good_zip).unwrap();

        let out_exe = dir.join("extracted.exe");
        extract_portable_exe_from_zip(
            &good_zip_path,
            &["Noahs.exe", "llm-desktop.exe"],
            &out_exe,
        )
        .expect("valid portable zip extraction");
        assert_eq!(std::fs::read(&out_exe).unwrap(), fake_exe);

        // 旧名 llm-desktop.exe のみの ZIP からも後方互換展開できる
        let legacy_zip = build_stored_zip(&[("llm-desktop.exe", fake_exe)]);
        let legacy_zip_path = dir.join("legacy.zip");
        std::fs::write(&legacy_zip_path, &legacy_zip).unwrap();
        extract_portable_exe_from_zip(
            &legacy_zip_path,
            &["Noahs.exe", "llm-desktop.exe"],
            &out_exe,
        )
        .expect("legacy portable zip extraction");

        // Zip Slip rejection
        let evil_zip = build_stored_zip(&[("../evil.exe", fake_exe), ("Noahs.exe", fake_exe)]);
        let evil_zip_path = dir.join("evil.zip");
        std::fs::write(&evil_zip_path, &evil_zip).unwrap();
        let err = extract_portable_exe_from_zip(
            &evil_zip_path,
            &["Noahs.exe", "llm-desktop.exe"],
            &out_exe,
        )
        .unwrap_err();
        assert!(err.contains("SECURITY_BLOCKED"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn e2e_update_check_and_sha256_verification_over_real_http() {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

        let payload_bytes = b"MZ\x90\x00FAKE_NSIS_INSTALLER_PAYLOAD_V323".to_vec();
        let expected_sha = bytes_to_lower_hex(&Sha256::digest(&payload_bytes));

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let base_url = format!("http://{}", addr);

        let sums_body = format!(
            "# version: 3.2.3\n{}  Noahs Ark_3.2.3_x64-setup.exe\n",
            expected_sha
        );
        let release_json = serde_json::json!({
            "tag_name": "v3.2.3",
            "published_at": "2026-12-16T03:00:00Z",
            "html_url": "https://github.com/YUMEMl/Noahs-Ark/releases/tag/v3.2.3",
            "body": "Bug fixes and self-updater.",
            "draft": false,
            "prerelease": false,
            "assets": [
                {
                    "name": "Noahs.Ark_3.2.3_x64-setup.exe",
                    "browser_download_url": format!("{}/download/setup.exe", base_url),
                    "size": payload_bytes.len(),
                    "digest": format!("sha256:{}", expected_sha)
                },
                {
                    "name": "SHA256SUMS.txt",
                    "browser_download_url": format!("{}/download/SHA256SUMS.txt", base_url),
                    "size": sums_body.len()
                }
            ]
        })
        .to_string();

        let server = tokio::spawn(async move {
            for _ in 0..4 {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let mut buf = [0u8; 2048];
                let n = socket.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let first_line = req.lines().next().unwrap_or("");
                if first_line.contains("/releases/latest") {
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        release_json.len(),
                        release_json
                    );
                    let _ = socket.write_all(resp.as_bytes()).await;
                } else if first_line.contains("/download/SHA256SUMS.txt") {
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        sums_body.len(),
                        sums_body
                    );
                    let _ = socket.write_all(resp.as_bytes()).await;
                } else if first_line.contains("/download/setup.exe") {
                    let header = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        payload_bytes.len()
                    );
                    let _ = socket.write_all(header.as_bytes()).await;
                    let _ = socket.write_all(&payload_bytes).await;
                }
            }
        });

        // ビルド環境の NOAHS_ARK_UPDATE_PUBKEY 等に左右されないよう、ポリシーを明示指定する
        let info = check_latest_app_release_with_policy(
            &format!("{}/releases/latest", base_url),
            "3.2.2",
            "nsis",
            None,
            false,
        )
        .await
        .expect("update check succeeds");

        assert!(info.update_available);
        assert_eq!(info.latest_version, "3.2.3");
        assert_eq!(info.asset_sha256.as_deref(), Some(expected_sha.as_str()));

        let staging =
            std::env::temp_dir().join(format!("noahs_ark_upd_dl_{}", uuid::Uuid::new_v4()));
        let (saved, sha) = download_and_verify_update_asset(
            info.asset_url.as_deref().unwrap(),
            &staging,
            info.asset_name.as_deref().unwrap(),
            info.asset_sha256.as_deref().unwrap(),
            info.asset_size_bytes,
            |_| {},
        )
        .await
        .expect("verified update download succeeds");
        assert_eq!(sha, expected_sha);
        assert!(saved.is_file());

        // 改ざんハッシュ時は即座に SECURITY_BLOCKED で中断しファイルも削除する
        let bad_sha = "0".repeat(64);
        let mismatch = download_and_verify_update_asset(
            info.asset_url.as_deref().unwrap(),
            &staging,
            "tampered-setup.exe",
            &bad_sha,
            info.asset_size_bytes,
            |_| {},
        )
        .await
        .unwrap_err();
        assert!(mismatch.contains("SECURITY_BLOCKED"));
        assert!(!staging.join("tampered-setup.exe").exists());

        server.abort();
        let _ = std::fs::remove_dir_all(&staging);
    }

    #[test]
    fn portable_atomic_swap_replaces_binary_and_rolls_back_on_error() {
        let dir =
            std::env::temp_dir().join(format!("noahs_ark_upd_swap_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();

        let cur = dir.join("Noahs.exe");
        let staged = dir.join("Noahs.exe.update.new");
        let mut f = File::create(&cur).unwrap();
        f.write_all(b"MZOLD_BINARY").unwrap();
        let mut f2 = File::create(&staged).unwrap();
        f2.write_all(b"MZNEW_BINARY").unwrap();

        let backup_path =
            swap_portable_executable_atomically(&cur, &staged).expect("atomic swap succeeds");
        assert_eq!(std::fs::read(&cur).unwrap(), b"MZNEW_BINARY");
        assert_eq!(std::fs::read(&backup_path).unwrap(), b"MZOLD_BINARY");

        // 再起動失敗時のロールバックで旧バイナリが完全に復元されることを検証
        rollback_portable_executable(&cur, &backup_path).expect("rollback succeeds");
        assert_eq!(std::fs::read(&cur).unwrap(), b"MZOLD_BINARY");
        assert!(!backup_path.exists());

        // 再度スワップして起動時クリーンアップを検証
        let mut f3 = File::create(&staged).unwrap();
        f3.write_all(b"MZNEW_BINARY_2").unwrap();
        swap_portable_executable_atomically(&cur, &staged).expect("second swap succeeds");
        cleanup_stale_portable_backup(&cur);
        assert!(!dir.join("Noahs.exe.old").exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ed25519_signature_verification_accepts_valid_and_blocks_tampered_sums() {
        use ring::signature::KeyPair as _;

        let rng = ring::rand::SystemRandom::new();
        let pkcs8 = ring::signature::Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
        let kp = ring::signature::Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
        let pubkey_hex = bytes_to_lower_hex(kp.public_key().as_ref());

        let sums = b"2b36608c652823b014b1369a5ff7a9fdc8f2893d37bd5839049a9ec302750f6f  Noahs Ark_3.2.3_x64-setup.exe\n";
        let sig_hex = bytes_to_lower_hex(kp.sign(sums).as_ref());

        verify_ed25519_sha256sums_signature(&pubkey_hex, sums, &sig_hex)
            .expect("valid Ed25519 signature passes");

        // Tampered SHA256SUMS.txt fails closed
        let tampered = b"ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff  Noahs Ark_3.2.3_x64-setup.exe\n";
        let err = verify_ed25519_sha256sums_signature(&pubkey_hex, tampered, &sig_hex).unwrap_err();
        assert!(err.contains("SECURITY_BLOCKED"));

        // Wrong public key fails closed
        let other_pkcs8 = ring::signature::Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
        let other_kp = ring::signature::Ed25519KeyPair::from_pkcs8(other_pkcs8.as_ref()).unwrap();
        let other_pub = bytes_to_lower_hex(other_kp.public_key().as_ref());
        let err2 = verify_ed25519_sha256sums_signature(&other_pub, sums, &sig_hex).unwrap_err();
        assert!(err2.contains("SECURITY_BLOCKED"));
    }

    #[test]
    fn sha256sums_version_declaration_is_parsed_and_ignored_by_hash_parser() {
        let txt = "\u{feff}# version: 3.2.5\n\
                   aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa  Noahs.Ark_3.2.5_x64-setup.exe\n";
        assert_eq!(
            parse_sha256sums_declared_version(txt).unwrap().as_deref(),
            Some("3.2.5")
        );
        // 旧クライアント互換: `#` 行はハッシュ表に混入しない
        let map = parse_sha256sums(txt);
        assert!(map.keys().all(|k| !k.contains("version")));
        assert!(map.contains_key("noahs.ark_3.2.5_x64-setup.exe"));

        // 宣言なし（旧リリース）
        assert_eq!(
            parse_sha256sums_declared_version("aaaa  file.zip\n").unwrap(),
            None
        );
        // 重複・空宣言は改ざんの疑いとして拒否
        assert!(parse_sha256sums_declared_version("# version: 3.2.5\n# version: 3.2.6\n").is_err());
        assert!(parse_sha256sums_declared_version("# version:   \n").is_err());
    }

    #[test]
    fn manifest_policy_blocks_replayed_old_release_and_honors_opt_in_signature_requirement() {
        // 正常: タグと宣言が一致（署名あり・なしの両方）
        assert!(enforce_release_manifest_policy("3.2.5", Some("3.2.5"), true, false).is_ok());
        assert!(enforce_release_manifest_policy("3.2.5", Some("v3.2.5"), false, false).is_ok());

        // ダウングレード／リプレイ: 古い署名済みマニフェスト(3.2.4)を新タグ v9.9.9 で再公開
        let replay = enforce_release_manifest_policy("9.9.9", Some("3.2.4"), true, false).unwrap_err();
        assert!(replay.contains("SECURITY_BLOCKED"));

        // 署名済みなのにバージョン宣言なし → どのバージョンの署名か不明なので拒否
        assert!(enforce_release_manifest_policy("3.2.5", None, true, false)
            .unwrap_err()
            .contains("SECURITY_BLOCKED"));

        // 段階移行: 未署名かつ宣言なしの旧リリースは既定では許可
        assert!(enforce_release_manifest_policy("3.2.5", None, false, false).is_ok());

        // 署名必須モード（オプトイン）では未署名を一切拒否
        assert!(enforce_release_manifest_policy("3.2.5", Some("3.2.5"), false, true).is_err());
        assert!(enforce_release_manifest_policy("3.2.5", Some("3.2.5"), true, true).is_ok());

        // 非 SemVer の宣言は拒否
        assert!(enforce_release_manifest_policy("3.2.5", Some("dev"), false, false).is_err());
    }

    #[test]
    fn signed_manifest_binds_version_so_editing_the_declaration_breaks_the_signature() {
        use ring::signature::KeyPair as _;

        let rng = ring::rand::SystemRandom::new();
        let pkcs8 = ring::signature::Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
        let kp = ring::signature::Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
        let pubkey_hex = bytes_to_lower_hex(kp.public_key().as_ref());

        let signed = b"# version: 3.2.4\nbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb  Noahs-Ark-v3.2.4-windows-x64-portable.zip\n";
        let sig_hex = bytes_to_lower_hex(kp.sign(signed).as_ref());
        verify_ed25519_sha256sums_signature(&pubkey_hex, signed, &sig_hex).unwrap();

        // 攻撃者が宣言だけ v9.9.9 に書き換えると署名が壊れる
        let forged = b"# version: 9.9.9\nbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb  Noahs-Ark-v3.2.4-windows-x64-portable.zip\n";
        assert!(verify_ed25519_sha256sums_signature(&pubkey_hex, forged, &sig_hex).is_err());

        // 書き換えずにタグだけ v9.9.9 にすると、ポリシーで遮断される
        let declared = parse_sha256sums_declared_version(std::str::from_utf8(signed).unwrap())
            .unwrap();
        assert!(enforce_release_manifest_policy("9.9.9", declared.as_deref(), true, false).is_err());
    }

    #[test]
    fn signature_requirement_flag_parsing() {
        assert!(parse_bool_flag(Some("1")));
        assert!(parse_bool_flag(Some(" TRUE ")));
        assert!(!parse_bool_flag(Some("")));
        assert!(!parse_bool_flag(Some("0")));
        assert!(!parse_bool_flag(None));
    }
}
