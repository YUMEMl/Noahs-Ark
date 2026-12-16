//! noahs-ark-voice — 本体 16 MB 軽量性を壊さないオプトイン完全オフライン音声サイドカー
//!
//! 機能:
//! - `GET  /health` : 接続済みの Whisper / VOICEVOX / OpenAI 互換 TTS 状態を返却
//! - `POST /tts`    : `{"text":"こんにちは","speaker":3}` → VOICEVOX (:50021) 経由で WAV バイナリを返却
//! - `POST /stt`    : `{"wavPath":"..."}` → ローカル `whisper-cli` を安全呼び出しして日本語/英語文字起こし JSON を返却

use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::process::Command;

const MAX_VOICE_BODY_BYTES: usize = 1024 * 1024; // 1 MB
const MAX_TTS_CHARS: usize = 2000;
const MAX_VOICE_CONNS: usize = 16;

#[derive(Debug, Clone)]
pub struct VoiceConfig {
    pub bind_addr: String,
    pub voicevox_url: String,
    pub whisper_bin: Option<String>,
    pub whisper_model: Option<String>,
    pub allowed_audio_dir: PathBuf,
    pub auth_token: Option<String>,
}

impl Default for VoiceConfig {
    fn default() -> Self {
        Self {
            bind_addr: "127.0.0.1:1242".to_string(),
            voicevox_url: "http://127.0.0.1:50021".to_string(),
            whisper_bin: std::env::var("NOAHS_ARK_WHISPER_BIN").ok(),
            whisper_model: std::env::var("NOAHS_ARK_WHISPER_MODEL").ok(),
            allowed_audio_dir: std::env::var("NOAHS_ARK_AUDIO_DIR")
                .map(PathBuf::from)
                .unwrap_or_else(|_| std::env::temp_dir()),
            auth_token: std::env::var("NOAHS_ARK_VOICE_TOKEN").ok(),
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
    matches!(
        host.trim().to_ascii_lowercase().as_str(),
        "localhost" | "127.0.0.1" | "::1"
    )
}

/// DNS Rebinding 防止: ループバック待受時の `Host` ヘッダーが `127.0.0.1` / `localhost` / `[::1]` であるか検証する
pub fn is_loopback_host_header(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return false;
    }
    let host = if let Some(rest) = trimmed.strip_prefix('[') {
        let Some((h, tail)) = rest.split_once(']') else {
            return false;
        };
        if !tail.is_empty() && !tail.starts_with(':') {
            return false;
        }
        h
    } else {
        trimmed.split(':').next().unwrap_or("")
    };
    matches!(
        host.to_ascii_lowercase().as_str(),
        "127.0.0.1" | "localhost" | "::1"
    )
}

/// ブラウザからの Cross-Origin 要求防止: Tauri WebView およびループバック開発オリジンのみ許可する
pub fn is_allowed_voice_origin(origin: &str) -> bool {
    let trimmed = origin.trim();
    if trimmed.is_empty() || trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return false;
    }
    if matches!(
        trimmed.to_ascii_lowercase().as_str(),
        "tauri://localhost" | "http://tauri.localhost" | "https://tauri.localhost"
    ) {
        return true;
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

fn has_json_content_type(headers: &[(String, String)]) -> bool {
    headers
        .iter()
        .find(|(k, _)| k == "content-type")
        .map(|(_, v)| {
            let media = v.split(';').next().unwrap_or("").trim();
            media.eq_ignore_ascii_case("application/json")
        })
        .unwrap_or(false)
}

pub fn validate_voice_config(cfg: &VoiceConfig) -> Result<(), String> {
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
    Ok(())
}

fn is_symlink_or_reparse(path: &Path) -> bool {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return false;
    };
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
            return true;
        }
    }
    false
}

/// `/stt` の入力 WAV パスを許可ディレクトリ配下の通常 `.wav` ファイルへ厳格制限する
pub fn validate_stt_wav_path(raw: &str, allowed_dir: &Path) -> Result<PathBuf, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.starts_with('-')
        || trimmed.starts_with("\\\\")
        || trimmed.starts_with("//")
        || trimmed.chars().any(|c| c.is_control() || c == '\0')
    {
        return Err("[SECURITY_BLOCKED] Invalid wavPath format.".to_string());
    }
    if !trimmed.to_ascii_lowercase().ends_with(".wav") {
        return Err("[SECURITY_BLOCKED] Only .wav audio files are permitted for STT.".to_string());
    }
    let path = Path::new(trimmed);
    if is_symlink_or_reparse(path) {
        return Err("[SECURITY_BLOCKED] Symlink or junction wavPath is prohibited.".to_string());
    }
    let canon_dir = std::fs::canonicalize(allowed_dir)
        .map_err(|e| format!("Allowed audio directory unavailable: {}", e))?;
    let canon_file = std::fs::canonicalize(path)
        .map_err(|e| format!("WAV file not found or unreadable: {}", e))?;
    if !canon_file.starts_with(&canon_dir) {
        return Err(
            "[SECURITY_BLOCKED] wavPath must reside inside the configured allowed audio directory."
                .to_string(),
        );
    }
    if !canon_file.is_file() {
        return Err("wavPath must point to a regular file.".to_string());
    }
    Ok(canon_file)
}

/// VOICEVOX ローカル API (`audio_query` → `synthesis`) で完全オフライン日本語 WAV 音声を合成
pub async fn synthesize_voicevox_wav(
    client: &reqwest::Client,
    voicevox_url: &str,
    text: &str,
    speaker: u32,
) -> Result<Vec<u8>, String> {
    let clean = text.trim();
    if clean.is_empty() {
        return Err("TTS text must not be empty.".to_string());
    }
    if clean.chars().count() > MAX_TTS_CHARS {
        return Err(format!(
            "[SECURITY_BLOCKED] TTS text exceeds {} character limit.",
            MAX_TTS_CHARS
        ));
    }
    let base = voicevox_url.trim_end_matches('/');
    let query_resp = client
        .post(format!("{}/audio_query", base))
        .query(&[("text", clean), ("speaker", &speaker.to_string())])
        .timeout(std::time::Duration::from_secs(15))
        .send()
        .await
        .map_err(|e| format!("VOICEVOX audio_query failed: {}", e))?;
    if !query_resp.status().is_success() {
        return Err(format!("VOICEVOX audio_query HTTP {}", query_resp.status()));
    }
    let query_json = query_resp.text().await.map_err(|e| e.to_string())?;

    let synth_resp = client
        .post(format!("{}/synthesis", base))
        .query(&[("speaker", &speaker.to_string())])
        .header("Content-Type", "application/json")
        .body(query_json)
        .timeout(std::time::Duration::from_secs(30))
        .send()
        .await
        .map_err(|e| format!("VOICEVOX synthesis failed: {}", e))?;
    if !synth_resp.status().is_success() {
        return Err(format!("VOICEVOX synthesis HTTP {}", synth_resp.status()));
    }
    synth_resp
        .bytes()
        .await
        .map(|b| b.to_vec())
        .map_err(|e| e.to_string())
}

/// ローカル `whisper-cli` を引数配列で安全起動し、WAV ファイルをオフライン文字起こし
pub async fn transcribe_with_whisper_cli(
    whisper_bin: &str,
    whisper_model: &str,
    wav_path: &str,
    allowed_dir: &Path,
    language: &str,
) -> Result<String, String> {
    let safe_wav = validate_stt_wav_path(wav_path, allowed_dir)?;
    let safe_wav_str = safe_wav.to_string_lossy().to_string();
    let lang = if matches!(language, "ja" | "en" | "auto") {
        language
    } else {
        "auto"
    };
    let out = Command::new(whisper_bin)
        .args(["-m", whisper_model, "-f", &safe_wav_str, "-l", lang, "-nt"])
        .output()
        .await
        .map_err(|e| format!("Failed spawning whisper-cli: {}", e))?;
    if !out.status.success() {
        return Err(format!(
            "whisper-cli failed: {}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

async fn handle_conn(mut stream: TcpStream, client: reqwest::Client, cfg: Arc<VoiceConfig>) {
    let write_reply = |status: u16, reason: &str, ctype: &str, data: &[u8]| {
        let mut out = format!(
            "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            status,
            reason,
            ctype,
            data.len()
        )
        .into_bytes();
        out.extend_from_slice(data);
        out
    };

    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    let mut hend = None;
    let mut clen = 0usize;
    loop {
        let Ok(Ok(n)) = tokio::time::timeout(
            std::time::Duration::from_secs(10),
            stream.read(&mut tmp),
        )
        .await
        else {
            return;
        };
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&tmp[..n]);
        if buf.len() > MAX_VOICE_BODY_BYTES + 16_384 {
            let _ = stream
                .write_all(&write_reply(
                    413,
                    "Payload Too Large",
                    "application/json",
                    br#"{"error":"Payload exceeds 1 MB limit"}"#,
                ))
                .await;
            return;
        }
        if hend.is_none() {
            if let Some(p) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                hend = Some(p + 4);
                for line in String::from_utf8_lossy(&buf[..p]).lines() {
                    if let Some((k, v)) = line.split_once(':') {
                        if k.trim().eq_ignore_ascii_case("content-length") {
                            clen = v.trim().parse().unwrap_or(0);
                        }
                    }
                }
                if clen > MAX_VOICE_BODY_BYTES {
                    let _ = stream
                        .write_all(&write_reply(
                            413,
                            "Payload Too Large",
                            "application/json",
                            br#"{"error":"Content-Length exceeds 1 MB limit"}"#,
                        ))
                        .await;
                    return;
                }
            }
        }
        if let Some(h) = hend {
            if buf.len() >= h + clen {
                break;
            }
        }
    }
    let Some(h) = hend else { return };
    let head = String::from_utf8_lossy(&buf[..h - 4]);
    let mut lines = head.lines();
    let mut parts = lines.next().unwrap_or("").split_whitespace();
    let method = parts.next().unwrap_or("GET");
    let path = parts.next().unwrap_or("/");
    let headers: Vec<(String, String)> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
        .collect();
    let body = &buf[h..buf.len().min(h + clen)];

    if is_loopback_bind(&cfg.bind_addr) {
        let host_ok = headers
            .iter()
            .find(|(k, _)| k == "host")
            .map(|(_, v)| is_loopback_host_header(v))
            .unwrap_or(false);
        if !host_ok {
            let _ = stream
                .write_all(&write_reply(
                    403,
                    "Forbidden",
                    "application/json",
                    br#"{"error":"Forbidden Host header on loopback voice sidecar"}"#,
                ))
                .await;
            return;
        }
    }

    let validated_origin = if let Some((_, origin_val)) = headers.iter().find(|(k, _)| k == "origin")
    {
        if !is_allowed_voice_origin(origin_val) {
            let _ = stream
                .write_all(&write_reply(
                    403,
                    "Forbidden",
                    "application/json",
                    br#"{"error":"Forbidden Origin header"}"#,
                ))
                .await;
            return;
        }
        Some(origin_val.clone())
    } else {
        None
    };

    let write_reply = |status: u16, reason: &str, ctype: &str, data: &[u8]| {
        let cors = validated_origin
            .as_deref()
            .map(|o| format!("Access-Control-Allow-Origin: {}\r\nVary: Origin\r\n", o))
            .unwrap_or_default();
        let mut out = format!(
            "HTTP/1.1 {} {}\r\n{}Content-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            status,
            reason,
            cors,
            ctype,
            data.len()
        )
        .into_bytes();
        out.extend_from_slice(data);
        out
    };

    if method == "OPTIONS" {
        let cors_header = validated_origin
            .as_deref()
            .map(|o| {
                format!(
                    "Access-Control-Allow-Origin: {}\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\nAccess-Control-Allow-Headers: Content-Type, Authorization, X-Api-Key\r\nVary: Origin\r\n",
                    o
                )
            })
            .unwrap_or_default();
        let reply = format!(
            "HTTP/1.1 204 No Content\r\n{}Content-Length: 0\r\nConnection: close\r\n\r\n",
            cors_header
        );
        let _ = stream.write_all(reply.as_bytes()).await;
        return;
    }

    if let Some(ref expected) = cfg.auth_token {
        let provided = headers
            .iter()
            .find(|(k, _)| k == "authorization" || k == "x-api-key")
            .map(|(_, v)| v.trim_start_matches("Bearer ").trim())
            .unwrap_or("");
        if !constant_time_eq(provided.as_bytes(), expected.trim().as_bytes()) {
            let _ = stream
                .write_all(&write_reply(
                    401,
                    "Unauthorized",
                    "application/json",
                    br#"{"error":"Unauthorized voice sidecar token"}"#,
                ))
                .await;
            return;
        }
    }

    if method == "GET" && path == "/health" {
        let payload = json!({
            "status": "ok",
            "service": "noahs-ark-voice",
            "voicevoxUrl": cfg.voicevox_url,
            "whisperConfigured": cfg.whisper_bin.is_some() && cfg.whisper_model.is_some(),
        })
        .to_string();
        let _ = stream
            .write_all(&write_reply(200, "OK", "application/json", payload.as_bytes()))
            .await;
        return;
    }

    if method == "POST" && path == "/tts" {
        if !has_json_content_type(&headers) {
            let _ = stream
                .write_all(&write_reply(
                    415,
                    "Unsupported Media Type",
                    "application/json",
                    br#"{"error":"Content-Type must be application/json"}"#,
                ))
                .await;
            return;
        }
        let Ok(v) = serde_json::from_slice::<Value>(body) else {
            let _ = stream
                .write_all(&write_reply(
                    400,
                    "Bad Request",
                    "application/json",
                    br#"{"error":"invalid json"}"#,
                ))
                .await;
            return;
        };
        let text = v.get("text").and_then(|x| x.as_str()).unwrap_or("");
        let speaker = v.get("speaker").and_then(|x| x.as_u64()).unwrap_or(3) as u32;
        match synthesize_voicevox_wav(&client, &cfg.voicevox_url, text, speaker).await {
            Ok(wav) => {
                let _ = stream
                    .write_all(&write_reply(200, "OK", "audio/wav", &wav))
                    .await;
            }
            Err(err) => {
                let status = if err.contains("[SECURITY_BLOCKED]") { 400 } else { 502 };
                let reason = if status == 400 { "Bad Request" } else { "Bad Gateway" };
                let msg = json!({"error": err}).to_string();
                let _ = stream
                    .write_all(&write_reply(status, reason, "application/json", msg.as_bytes()))
                    .await;
            }
        }
        return;
    }

    if method == "POST" && path == "/stt" {
        if !has_json_content_type(&headers) {
            let _ = stream
                .write_all(&write_reply(
                    415,
                    "Unsupported Media Type",
                    "application/json",
                    br#"{"error":"Content-Type must be application/json"}"#,
                ))
                .await;
            return;
        }
        let (Some(ref bin), Some(ref model)) = (&cfg.whisper_bin, &cfg.whisper_model) else {
            let _ = stream
                .write_all(&write_reply(
                    503,
                    "Service Unavailable",
                    "application/json",
                    br#"{"error":"Configure NOAHS_ARK_WHISPER_BIN and NOAHS_ARK_WHISPER_MODEL"}"#,
                ))
                .await;
            return;
        };
        let Ok(v) = serde_json::from_slice::<Value>(body) else {
            let _ = stream
                .write_all(&write_reply(
                    400,
                    "Bad Request",
                    "application/json",
                    br#"{"error":"invalid json"}"#,
                ))
                .await;
            return;
        };
        let wav_path = v.get("wavPath").and_then(|x| x.as_str()).unwrap_or("");
        let lang = v.get("language").and_then(|x| x.as_str()).unwrap_or("ja");
        match transcribe_with_whisper_cli(bin, model, wav_path, &cfg.allowed_audio_dir, lang).await {
            Ok(text) => {
                let msg = json!({"text": text}).to_string();
                let _ = stream
                    .write_all(&write_reply(200, "OK", "application/json", msg.as_bytes()))
                    .await;
            }
            Err(err) => {
                let status = if err.contains("[SECURITY_BLOCKED]") { 403 } else { 500 };
                let reason = if status == 403 { "Forbidden" } else { "Internal Server Error" };
                let msg = json!({"error": err}).to_string();
                let _ = stream
                    .write_all(&write_reply(status, reason, "application/json", msg.as_bytes()))
                    .await;
            }
        }
        return;
    }

    let _ = stream
        .write_all(&write_reply(
            404,
            "Not Found",
            "application/json",
            br#"{"error":"Routes: GET /health, POST /tts, POST /stt"}"#,
        ))
        .await;
}

#[tokio::main]
async fn main() {
    let mut cfg = VoiceConfig::default();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--bind" if i + 1 < args.len() => {
                cfg.bind_addr = args[i + 1].clone();
                i += 2;
            }
            "--voicevox-url" if i + 1 < args.len() => {
                cfg.voicevox_url = args[i + 1].clone();
                i += 2;
            }
            "--whisper-bin" if i + 1 < args.len() => {
                cfg.whisper_bin = Some(args[i + 1].clone());
                i += 2;
            }
            "--whisper-model" if i + 1 < args.len() => {
                cfg.whisper_model = Some(args[i + 1].clone());
                i += 2;
            }
            "--audio-dir" if i + 1 < args.len() => {
                cfg.allowed_audio_dir = PathBuf::from(&args[i + 1]);
                i += 2;
            }
            "--auth-token" if i + 1 < args.len() => {
                cfg.auth_token = Some(args[i + 1].clone());
                i += 2;
            }
            _ => i += 1,
        }
    }

    if let Err(err) = validate_voice_config(&cfg) {
        eprintln!("[noahs-ark-voice] config error: {}", err);
        std::process::exit(1);
    }

    let listener = TcpListener::bind(&cfg.bind_addr)
        .await
        .expect("bind noahs-ark-voice");
    let client = reqwest::Client::builder()
        .no_proxy()
        .build()
        .unwrap_or_else(|err| {
            eprintln!("[noahs-ark-voice] failed to initialize HTTP client: {}", err);
            std::process::exit(1);
        });
    let shared = Arc::new(cfg);
    let sem = Arc::new(tokio::sync::Semaphore::new(MAX_VOICE_CONNS));
    println!(
        "[noahs-ark-voice] listening on http://{} (voicevox={}, audio_dir={})",
        shared.bind_addr,
        shared.voicevox_url,
        shared.allowed_audio_dir.display()
    );
    loop {
        if let Ok((sock, _)) = listener.accept().await {
            let Ok(permit) = Arc::clone(&sem).acquire_owned().await else {
                break;
            };
            let c = client.clone();
            let g = Arc::clone(&shared);
            tokio::spawn(async move {
                let _permit = permit;
                handle_conn(sock, c, g).await;
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn e2e_voicevox_two_step_synthesis_returns_wav_bytes() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            // 1: audio_query
            let (mut s1, _) = listener.accept().await.unwrap();
            let mut b1 = [0u8; 2048];
            let _ = s1.read(&mut b1).await;
            let q = r#"{"accent_phrases":[],"speedScale":1.0}"#;
            let r1 = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                q.len(),
                q
            );
            let _ = s1.write_all(r1.as_bytes()).await;

            // 2: synthesis
            let (mut s2, _) = listener.accept().await.unwrap();
            let mut b2 = [0u8; 2048];
            let _ = s2.read(&mut b2).await;
            let wav = b"RIFF_MOCK_WAV_DATA";
            let h2 = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                wav.len()
            );
            let _ = s2.write_all(h2.as_bytes()).await;
            let _ = s2.write_all(wav).await;
        });

        let client = reqwest::Client::builder()
            .no_proxy()
            .build()
            .expect("test HTTP client");
        let wav = synthesize_voicevox_wav(
            &client,
            &format!("http://127.0.0.1:{}", port),
            "こんにちは、ノアの箱舟です",
            3,
        )
        .await
        .unwrap();
        assert_eq!(wav, b"RIFF_MOCK_WAV_DATA");
    }

    #[tokio::test]
    async fn v301_security_voice_blocks_stt_traversal_oversized_tts_and_unauth() {
        // 1) Non-loopback bind without auth token MUST fail
        let bad_cfg = VoiceConfig {
            bind_addr: "0.0.0.0:1242".to_string(),
            auth_token: None,
            ..VoiceConfig::default()
        };
        assert!(validate_voice_config(&bad_cfg).is_err());

        // 2) STT wavPath confinement
        let base = std::env::temp_dir().join(format!("noahs_ark_voice_sec_{}", std::process::id()));
        let allowed_dir = base.join("audio");
        let outside_dir = base.join("outside");
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&allowed_dir).unwrap();
        std::fs::create_dir_all(&outside_dir).unwrap();

        let good_wav = allowed_dir.join("clip.wav");
        let bad_ext = allowed_dir.join("secret.txt");
        let outside_wav = outside_dir.join("leak.wav");
        std::fs::write(&good_wav, b"RIFF").unwrap();
        std::fs::write(&bad_ext, b"secret").unwrap();
        std::fs::write(&outside_wav, b"RIFF").unwrap();

        assert!(validate_stt_wav_path(good_wav.to_str().unwrap(), &allowed_dir).is_ok());
        assert!(validate_stt_wav_path(bad_ext.to_str().unwrap(), &allowed_dir).is_err());
        assert!(validate_stt_wav_path(outside_wav.to_str().unwrap(), &allowed_dir).is_err());
        assert!(validate_stt_wav_path("-evil.wav", &allowed_dir).is_err());
        assert!(validate_stt_wav_path(r"\\attacker\share\a.wav", &allowed_dir).is_err());
        let traversal = allowed_dir.join("..").join("outside").join("leak.wav");
        assert!(validate_stt_wav_path(traversal.to_str().unwrap(), &allowed_dir).is_err());

        let _ = std::fs::remove_dir_all(&base);

        // 3) TTS char cap
        let client = reqwest::Client::builder()
            .no_proxy()
            .build()
            .expect("test HTTP client");
        let huge = "あ".repeat(MAX_TTS_CHARS + 1);
        let tts_err = synthesize_voicevox_wav(&client, "http://127.0.0.1:50021", &huge, 3)
            .await
            .unwrap_err();
        assert!(tts_err.contains("[SECURITY_BLOCKED]"));

        // 4) Auth token check on live TCP
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let cfg = Arc::new(VoiceConfig {
            bind_addr: format!("127.0.0.1:{}", port),
            auth_token: Some("voice-secret-token".to_string()),
            ..VoiceConfig::default()
        });
        let client_srv = client.clone();
        let cfg_srv = Arc::clone(&cfg);
        tokio::spawn(async move {
            for _ in 0..2 {
                let (sock, _) = listener.accept().await.unwrap();
                handle_conn(sock, client_srv.clone(), Arc::clone(&cfg_srv)).await;
            }
        });

        let unauth = client
            .get(format!("http://127.0.0.1:{}/health", port))
            .send()
            .await
            .unwrap();
        assert_eq!(unauth.status(), reqwest::StatusCode::UNAUTHORIZED);

        let authed = client
            .get(format!("http://127.0.0.1:{}/health", port))
            .bearer_auth("voice-secret-token")
            .send()
            .await
            .unwrap();
        assert_eq!(authed.status(), reqwest::StatusCode::OK);
    }

    #[tokio::test]
    async fn v328_voice_blocks_cross_origin_csrf_dns_rebinding_and_non_json_mime() {
        let client = reqwest::Client::builder()
            .no_proxy()
            .build()
            .expect("test HTTP client");
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let cfg = Arc::new(VoiceConfig {
            bind_addr: format!("127.0.0.1:{}", port),
            auth_token: None,
            ..VoiceConfig::default()
        });
        let client_srv = client.clone();
        let cfg_srv = Arc::clone(&cfg);
        tokio::spawn(async move {
            for _ in 0..5 {
                let (sock, _) = listener.accept().await.unwrap();
                handle_conn(sock, client_srv.clone(), Arc::clone(&cfg_srv)).await;
            }
        });

        // 1) Arbitrary web Origin MUST be rejected with 403
        let evil_origin = client
            .post(format!("http://127.0.0.1:{}/tts", port))
            .header("Origin", "https://evil.example")
            .header("Content-Type", "application/json")
            .body(r#"{"text":"hi"}"#)
            .send()
            .await
            .unwrap();
        assert_eq!(evil_origin.status(), reqwest::StatusCode::FORBIDDEN);

        // 2) Sandboxed iframe `Origin: null` MUST be rejected with 403
        let null_origin = client
            .post(format!("http://127.0.0.1:{}/tts", port))
            .header("Origin", "null")
            .header("Content-Type", "application/json")
            .body(r#"{"text":"hi"}"#)
            .send()
            .await
            .unwrap();
        assert_eq!(null_origin.status(), reqwest::StatusCode::FORBIDDEN);

        // 3) DNS Rebinding non-loopback Host header MUST be rejected with 403
        let rebind = client
            .get(format!("http://127.0.0.1:{}/health", port))
            .header("Host", "rebind.attacker.example:1242")
            .send()
            .await
            .unwrap();
        assert_eq!(rebind.status(), reqwest::StatusCode::FORBIDDEN);

        // 4) Simple-request CSRF `Content-Type: text/plain` on POST /tts MUST be rejected with 415
        let text_plain = client
            .post(format!("http://127.0.0.1:{}/tts", port))
            .header("Content-Type", "text/plain")
            .body(r#"{"text":"hi"}"#)
            .send()
            .await
            .unwrap();
        assert_eq!(
            text_plain.status(),
            reqwest::StatusCode::UNSUPPORTED_MEDIA_TYPE
        );

        // 5) Legitimate Tauri WebView Origin succeeds
        let tauri_ok = client
            .get(format!("http://127.0.0.1:{}/health", port))
            .header("Origin", "http://tauri.localhost")
            .send()
            .await
            .unwrap();
        assert_eq!(tauri_ok.status(), reqwest::StatusCode::OK);
    }
}
